//! Claude Code's non-interactive, newline-delimited JSON transport.
//!
//! The model catalog is obtained with an SDK initialize control message. It
//! never includes a user message or starts a model turn. Prompts and image
//! bytes only travel over stdin.

use std::{
    io::{Seek, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::{
    CancellationHandle, Event, Model, PROPOSAL_SYSTEM_PROMPT, Request, RunContext, RunMode, Source,
    capture_probe, capture_with_cancel, host, validate_model,
};
use crate::private_temp::private_tempdir;

const TIMEOUT: Duration = Duration::from_secs(12);
const CLI_ENV: &str = "LOOSELEAF_CLAUDE_CLI";

fn program() -> Result<PathBuf> {
    host::resolve_cli(CLI_ENV, "claude").context(
        "Install Claude Code or point LOOSELEAF_CLAUDE_CLI at its absolute executable path",
    )
}

fn command(program: &Path, args: &[String], cwd: &Path) -> Result<Command> {
    let mut command = host::command_with_args(program, args)?;
    // Unit tests supply their own standalone CLI fixture. No inherited
    // credentials, shell configuration, or user profile should reach it.
    #[cfg(test)]
    command.env_clear();
    command.current_dir(cwd);
    // Prevent nesting/session hints from attaching this detached turn to a
    // parent Claude session. Preserve authentication and managed policy.
    command
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env("DISABLE_AUTOUPDATER", "1");
    Ok(command)
}

fn arguments(mode: RunMode, model: &str) -> Result<Vec<String>> {
    validate_model(&Model {
        source: Source::ClaudeCode,
        id: model.into(),
        label: String::new(),
    })?;
    let mut args = vec![
        "--print",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--no-session-persistence",
        "--safe-mode",
        "--restricted",
        "--disable-slash-commands",
        "--strict-mcp-config",
        "--disallowedTools",
        "mcp__*",
        "--permission-mode",
        "dontAsk",
        "--tools",
    ];
    match mode {
        RunMode::Proposal => args.extend([
            "",
            "--max-turns",
            "1",
            "--system-prompt",
            PROPOSAL_SYSTEM_PROMPT,
        ]),
        RunMode::Access(access) => {
            let tools = match access {
                super::Access::Ask => "Read,Glob,Grep",
                super::Access::Build => "Read,Glob,Grep,Edit,Write,Bash",
            };
            args.extend([tools, "--allowedTools", tools]);
        }
    }
    if model != "default" {
        args.extend(["--model", model]);
    }
    Ok(args.into_iter().map(String::from).collect())
}

pub(super) fn discover(cancel: Option<&CancellationHandle>) -> Result<Vec<Model>> {
    discover_with(&program()?, cancel)
}

fn discover_with(program: &Path, cancel: Option<&CancellationHandle>) -> Result<Vec<Model>> {
    let cwd = private_tempdir("looseleaf-claude-")?;
    let auth = command(
        program,
        &[
            "--safe-mode".into(),
            "--restricted".into(),
            "auth".into(),
            "status".into(),
        ],
        cwd.path(),
    )?;
    let status = capture_with_cancel(auth, TIMEOUT, cancel)
        .context("Check Claude Code with `claude auth login` and update it if --safe-mode or --restricted is unavailable")?;
    let status: Value =
        serde_json::from_str(&status).context("Invalid Claude Code login status")?;
    ensure!(
        status["loggedIn"] == true,
        "Sign in with `claude auth login`, then refresh."
    );

    // SDK initialization returns the aliases available to this installation.
    // Treat it as an optional catalog only. The authenticated CLI can always
    // choose its default, even when a future release changes this envelope.
    let mut input = tempfile::tempfile()?;
    writeln!(
        input,
        "{}",
        json!({"type": "control_request", "request_id": "catalog", "request": {"subtype":"initialize"}})
    )?;
    input.rewind()?;
    let probe = command(
        program,
        &arguments(RunMode::Proposal, "default")?,
        cwd.path(),
    )?;
    let catalog = capture_probe(
        probe,
        TIMEOUT,
        cancel.map(|c| Arc::clone(&c.control)),
        Some(input),
    );
    if cancel.is_some_and(CancellationHandle::is_cancelled) {
        return Err(super::cancelled_error());
    }
    Ok(parse_catalog(&catalog.unwrap_or_default()))
}

fn parse_catalog(output: &str) -> Vec<Model> {
    let mut models = vec![Model {
        source: Source::ClaudeCode,
        id: "default".into(),
        label: "Claude Code default".into(),
    }];
    for line in output.lines() {
        let Ok(envelope) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let response = &envelope["response"];
        if envelope["type"] != "control_response"
            || response["request_id"] != "catalog"
            || response["subtype"] != "success"
        {
            continue;
        }
        let Some(list) = response["response"]["models"].as_array() else {
            continue;
        };
        for entry in list.iter().take(256) {
            let Some(id) = entry["value"].as_str() else {
                continue;
            };
            let label = entry["displayName"]
                .as_str()
                .filter(|s| {
                    s.len() <= 256 && !s.trim().is_empty() && !s.chars().any(char::is_control)
                })
                .unwrap_or(id);
            let model = Model {
                source: Source::ClaudeCode,
                id: id.to_owned(),
                label: label.to_owned(),
            };
            if validate_model(&model).is_ok() && !models.iter().any(|m| m.id == id) {
                models.push(model);
            }
        }
        break;
    }
    models
}

pub(super) fn validate_proposal(request: &Request) -> Result<()> {
    ensure!(
        request.model.source == Source::ClaudeCode,
        "Expected a Claude Code model"
    );
    arguments(RunMode::Proposal, &request.model.id)?;
    Ok(())
}

/// Emit one user message with the original binary attachments, in order.
/// Use a single output buffer so large images need no duplicate JSON tree.
fn user_message(request: &Request) -> Result<Vec<u8>> {
    let mut out = br#"{"type":"user","message":{"role":"user","content":["#.to_vec();
    for image in &request.images {
        out.extend_from_slice(br#"{"type":"image","source":{"type":"base64","media_type":"#);
        serde_json::to_writer(&mut out, &image.mime)?;
        out.extend_from_slice(br#","data":""#);
        let mut encoder = base64::write::EncoderWriter::new(&mut out, &STANDARD);
        encoder.write_all(&image.bytes)?;
        encoder.finish()?;
        drop(encoder);
        out.extend_from_slice(br#""}},"#);
    }
    out.extend_from_slice(br#"{"type":"text","text":"#);
    serde_json::to_writer(&mut out, &request.prompt)?;
    out.extend_from_slice(b"}]}}\n");
    Ok(out)
}

pub(super) fn run(request: &Request, ctx: &RunContext, mode: RunMode) -> Result<()> {
    run_with(&program()?, request, ctx, mode)
}

fn run_with(program: &Path, request: &Request, ctx: &RunContext, mode: RunMode) -> Result<()> {
    if ctx.cancelled() {
        return Err(super::cancelled_error());
    }
    let empty = mode
        .is_proposal()
        .then(|| private_tempdir("looseleaf-claude-"))
        .transpose()?;
    let cwd = empty
        .as_ref()
        .map_or(request.workspace.as_path(), |dir| dir.path());
    let cmd = command(program, &arguments(mode, &request.model.id)?, cwd)?;
    let mut stream = Stream::default();
    ctx.stream(cmd, Some(user_message(request)?), |line| {
        stream.accept(line, mode, |event| ctx.emit(event))
    }).context("Claude Code failed. Use a current CLI with --restricted and --safe-mode, and check `claude auth status`")?;
    ensure!(
        stream.complete,
        "Claude Code ended without a successful result"
    );
    Ok(())
}

#[derive(Default)]
struct Stream {
    /// Only the current block is retained. A full assistant block follows
    /// its text deltas, and the result repeats the final assistant text.
    partial: String,
    sent_text: bool,
    complete: bool,
}

fn check_tool(mode: RunMode, tool: &Value) -> Result<()> {
    let name = tool.as_str().context("Malformed Claude Code tool name")?;
    ensure!(
        match mode {
            RunMode::Proposal => false,
            RunMode::Access(access) =>
                matches!(name, "Read" | "Glob" | "Grep" | "EndConversation")
                    || (access == super::Access::Build && matches!(name, "Write" | "Edit" | "Bash")),
        },
        "Claude Code exposed a tool outside the selected access mode"
    );
    Ok(())
}

impl Stream {
    fn accept(&mut self, line: &str, mode: RunMode, mut emit: impl FnMut(Event)) -> Result<()> {
        if line.trim().is_empty() {
            return Ok(());
        }
        let v: Value = serde_json::from_str(line).context("Invalid Claude Code JSON event")?;
        let kind = v["type"]
            .as_str()
            .context("Missing Claude Code event type")?;
        if self.complete && kind != "system" {
            bail!("Unexpected Claude Code event after the result");
        }
        match kind {
            "system" if v["subtype"] == "init" => {
                for tool in v["tools"]
                    .as_array()
                    .context("Missing Claude Code tool inventory")?
                {
                    check_tool(mode, tool)?;
                }
                ensure!(
                    v["mcp_servers"].as_array().is_none_or(Vec::is_empty),
                    "Unexpected Claude Code MCP server"
                );
            }
            "system"
                if mode.is_proposal()
                    && matches!(
                        v["subtype"].as_str(),
                        Some("hook_started" | "hook_response" | "hook_progress" | "task_started")
                    ) =>
            {
                bail!("Unexpected Claude Code activity in a tool-free proposal")
            }
            "system" | "rate_limit_event" | "auth_status" => {}
            "stream_event" => {
                let event = &v["event"];
                match event["type"].as_str() {
                    Some("content_block_start") => {
                        self.partial.clear();
                        let block = &event["content_block"];
                        match block["type"].as_str() {
                            Some("text" | "thinking" | "redacted_thinking") => {}
                            Some("tool_use") => check_tool(mode, &block["name"])?,
                            _ => bail!("Unsupported Claude Code content block"),
                        }
                    }
                    Some("content_block_delta") => {
                        let delta = &event["delta"];
                        match delta["type"].as_str() {
                            Some("text_delta") => {
                                let text =
                                    delta["text"].as_str().context("Missing Claude Code text")?;
                                ensure!(
                                    self.partial.len() + text.len() <= super::MAX_CHAT_EVENT_BYTES,
                                    "Claude Code text block exceeded the response limit"
                                );
                                self.partial.push_str(text);
                                if !text.is_empty() {
                                    self.sent_text = true;
                                    emit(Event::Text(text.into()));
                                }
                            }
                            Some("thinking_delta" | "signature_delta") => {}
                            Some("input_json_delta") if !mode.is_proposal() => {}
                            _ => bail!("Unexpected Claude Code stream delta"),
                        }
                    }
                    Some(
                        "message_start" | "message_delta" | "message_stop" | "content_block_stop"
                        | "ping",
                    ) => {}
                    _ => bail!("Unsupported Claude Code stream event"),
                }
            }
            "assistant" => {
                ensure!(
                    v["error"].is_null(),
                    "Claude Code reported a model or authentication error"
                );
                let blocks = v["message"]["content"]
                    .as_array()
                    .context("Missing Claude Code reply")?;
                for block in blocks {
                    match block["type"].as_str() {
                        Some("text") => {
                            let text =
                                block["text"].as_str().context("Missing Claude Code text")?;
                            let tail = text
                                .strip_prefix(&self.partial)
                                .context("Inconsistent Claude Code text stream")?;
                            if !tail.is_empty() {
                                self.sent_text = true;
                                emit(Event::Text(tail.to_owned()));
                            }
                            self.partial.clear();
                        }
                        Some("tool_use") => {
                            check_tool(mode, &block["name"])?;
                            emit(Event::Tool(
                                block["name"].as_str().unwrap_or_default().into(),
                            ));
                        }
                        Some("thinking" | "redacted_thinking") => {}
                        _ => bail!("Unsupported Claude Code reply block"),
                    }
                }
            }
            "tool_progress" => check_tool(mode, &v["tool_name"])?,
            "user" | "tool_use_summary" if !mode.is_proposal() => {}
            "error" => bail!("Claude Code reported an error"),
            "result" => {
                if mode.is_proposal() {
                    ensure!(
                        v["permission_denials"].as_array().is_none_or(Vec::is_empty),
                        "Claude Code attempted to use a tool in a tool-free proposal"
                    );
                }
                if v["subtype"] != "success" || v["is_error"] == true {
                    let reason = v["result"]
                        .as_str()
                        .or_else(|| v["errors"][0].as_str())
                        .unwrap_or("Model request failed");
                    bail!(
                        "Claude Code returned an error: {}",
                        reason.chars().take(1024).collect::<String>()
                    );
                }
                if !self.sent_text {
                    let result = v["result"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .context("Claude Code returned no text")?;
                    emit(Event::Text(result.to_owned()));
                }
                self.complete = true;
            }
            _ if mode.is_proposal() => {
                bail!("Unexpected Claude Code event in a tool-free proposal")
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{Access, Attachment, LocalConfig};

    fn request(cwd: &Path) -> Request {
        Request {
            model: Model {
                source: Source::ClaudeCode,
                id: "sonnet".into(),
                label: "Claude".into(),
            },
            prompt: "A private prompt\nwith \"quotes\" and Ω".into(),
            images: vec![Attachment {
                name: "graph.png".into(),
                mime: "image/png".into(),
                bytes: vec![0, 1, 2, 255],
            }],
            workspace: cwd.to_owned(),
            access: Access::Build,
            local: LocalConfig {
                base_url: String::new(),
                key_env: String::new(),
            },
        }
    }

    #[test]
    #[ignore = "requires the installed Claude Code CLI and LOOSELEAF_CLAUDE_E2E=1"]
    fn installed_claude_accepts_each_command_plan_offline() {
        assert_eq!(std::env::var("LOOSELEAF_CLAUDE_E2E").as_deref(), Ok("1"));
        let root = tempfile::tempdir().unwrap();
        let cli = program().unwrap();
        let run = |args: &[String]| {
            crate::agent::isolated_cli(command(&cli, args, root.path()).unwrap(), root.path())
        };
        let help = run(&["--help".into()]).unwrap();
        assert!(help.contains("--permission-mode") && help.contains("--tools"));
        for mode in [
            RunMode::Access(Access::Ask),
            RunMode::Access(Access::Build),
            RunMode::Proposal,
        ] {
            // Empty stream-json stdin ends startup without a user turn.
            let mut args = arguments(mode, "sonnet").unwrap();
            run(&args).expect("valid Claude plan should accept EOF");
            args.push("--looseleaf-invalid-option".into());
            let error = run(&args).unwrap_err().to_string();
            assert!(error.contains("looseleaf-invalid-option"), "{error}");
        }
    }

    #[test]
    fn catalog_discards_invalid_ids_and_duplicates_and_keeps_default() {
        let list = json!({"type":"control_response", "response":{"subtype":"success","request_id":"catalog","response":{"models":[
            {"value":"--invalid"}, {"value":"bad id"}, {"value":"default"},
            {"value":"sonnet","displayName":"Sonnet"}, {"value":"sonnet"}, {"value":"opus"}
        ]}}});
        let models = parse_catalog(&format!("noise\n{list}\n"));
        assert_eq!(
            models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["default", "sonnet", "opus"]
        );
        assert_eq!(models[1].label, "Sonnet");
        assert_eq!(models[2].label, "opus");
        assert_eq!(parse_catalog("{}").len(), 1);
        assert_eq!(Source::from_key(" Claude-Code "), Some(Source::ClaudeCode));
        assert_eq!(Source::ClaudeCode.title(), "Claude Code");
    }

    #[test]
    fn one_stdin_message_preserves_text_and_ordered_images_without_temporary_files() {
        let mut req = request(Path::new("."));
        req.images.push(Attachment {
            name: "second.webp".into(),
            mime: "image/webp".into(),
            bytes: vec![1],
        });
        let bytes = user_message(&req).unwrap();
        assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), 1);
        let input: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(input["type"], "user");
        assert_eq!(input["message"]["role"], "user");
        assert_eq!(
            input["message"]["content"],
            json!([
                {"type":"image", "source":{"type":"base64","media_type":"image/png","data":"AAEC/w=="}},
                {"type":"image", "source":{"type":"base64","media_type":"image/webp","data":"AQ=="}},
                {"type":"text","text":req.prompt}
            ])
        );
        req.images.clear();
        let input: Value = serde_json::from_slice(&user_message(&req).unwrap()).unwrap();
        assert_eq!(input["message"]["content"][0]["text"], req.prompt);
    }

    #[test]
    fn access_is_explicit_and_invalid_model_ids_cannot_add_cli_arguments() {
        let ask = arguments(RunMode::Access(Access::Ask), "default").unwrap();
        let build = arguments(RunMode::Access(Access::Build), "sonnet").unwrap();
        let proposal = arguments(RunMode::Proposal, "opus").unwrap();
        for args in [&ask, &build, &proposal] {
            for flag in [
                "--safe-mode",
                "--restricted",
                "--strict-mcp-config",
                "--disable-slash-commands",
                "--no-session-persistence",
            ] {
                assert!(args.iter().any(|a| a == flag));
            }
            assert!(
                args.windows(2)
                    .any(|a| a == ["--permission-mode", "dontAsk"])
            );
            assert!(
                !args
                    .iter()
                    .any(|s| s.contains("bypassPermissions") || s.contains("skip-permissions"))
            );
        }
        assert!(ask.windows(2).any(|a| a == ["--tools", "Read,Glob,Grep"]));
        assert!(!ask.iter().any(|s| s == "--model"));
        assert!(
            build
                .windows(2)
                .any(|a| a == ["--allowedTools", "Read,Glob,Grep,Edit,Write,Bash"])
        );
        assert!(build.windows(2).any(|a| a == ["--model", "sonnet"]));
        assert!(proposal.windows(2).any(|a| a == ["--tools", ""]));
        assert!(!proposal.iter().any(|s| s == "--allowedTools"));
        assert!(
            proposal
                .windows(2)
                .any(|a| a == ["--system-prompt", PROPOSAL_SYSTEM_PROMPT])
        );
        assert!(arguments(RunMode::Proposal, "--dangerously-skip-permissions").is_err());
        assert!(arguments(RunMode::Proposal, "a b").is_err());
    }

    #[test]
    fn streamed_text_and_final_snapshots_are_emitted_once_and_reasoning_stays_private() {
        let mut stream = Stream::default();
        let mut events = Vec::new();
        for v in [
            json!({"type":"system","subtype":"init","tools":["Read"],"mcp_servers":[]}),
            json!({"type":"assistant","message":{"content":[{"type":"thinking","thinking":"private"}]}}),
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"private"}}]}}),
            json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}}),
            json!({"type":"assistant","message":{"content":[{"type":"text","text":"Hi!"}]}}),
            json!({"type":"result","subtype":"success","result":"Hi!","is_error":false}),
        ] {
            stream
                .accept(&v.to_string(), RunMode::Access(Access::Ask), |e| {
                    events.push(e)
                })
                .unwrap();
        }
        assert!(stream.complete);
        assert_eq!(
            events,
            [
                Event::Tool("Read".into()),
                Event::Text("Hi".into()),
                Event::Text("!".into())
            ]
        );
    }

    #[test]
    fn malformed_or_unexpected_tool_events_never_complete_a_proposal() {
        for v in [
            json!({"type":"system","subtype":"init","tools":["Read"]}),
            json!({"type":"system","subtype":"init","tools":[],"mcp_servers":[{}]}),
            json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"Read"}}}),
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read"}]}}),
            json!({"type":"user","message":{"content":[{"type":"tool_result"}]}}),
            json!({"type":"tool_progress","tool_name":"Read"}),
            json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"input_json_delta"}}}),
            json!({"type":"result","subtype":"success","permission_denials":[{}],"result":"ignore"}),
            json!({"type":"result","subtype":"error_max_turns","is_error":true}),
            json!({"type":"result","subtype":"success","is_error":true}),
            json!({"type":"result","subtype":"success","result":"  "}),
            json!({"type":"unknown"}),
        ] {
            assert!(
                Stream::default()
                    .accept(&v.to_string(), RunMode::Proposal, |_| panic!(
                        "unexpected output"
                    ))
                    .is_err(),
                "{v}"
            );
        }
        let tool =
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash"}]}}"#;
        assert!(
            Stream::default()
                .accept(tool, RunMode::Access(Access::Ask), |_| {})
                .is_err()
        );
        assert!(
            Stream::default()
                .accept(tool, RunMode::Access(Access::Build), |_| {})
                .is_ok()
        );
        assert!(
            Stream::default()
                .accept("invalid", RunMode::Proposal, |_| {})
                .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn fake_cli_discovers_only_on_init_and_receives_proposals_outside_workspace() {
        use crate::agent::Shared;
        use std::{fs, os::unix::fs::PermissionsExt, sync::mpsc};
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("claude fixture");
        fs::write(&cli, r#"#!/bin/sh
set -eu
case "$*" in
  *"auth status") printf '%s\n' '{"loggedIn":true}'; exit 0;;
  *"private prompt"*|*"AAEC/w=="*) exit 11;;
esac
IFS= read -r input
case "$input" in
  *control_request*initialize*|*initialize*control_request*)
    printf '%s\n' '{"type":"control_response","response":{"subtype":"success","request_id":"catalog","response":{"models":[{"value":"opus","displayName":"Opus"}]}}}'
    exit 0;;
  *AAEC/w==*"private prompt"*) ;;
  *) exit 12;;
esac
case "$*" in
  *"--system-prompt"*) test ! -e workspace-marker; printf '%s\n' '{"type":"system","subtype":"init","tools":[]}' ;;
  *) test -e workspace-marker; printf '%s\n' '{"type":"system","subtype":"init","tools":["Read"]}' ;;
esac
printf '%s\n' '{"type":"result","subtype":"success","result":"fixture response"}'
"#).unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.path().join("workspace-marker"), "").unwrap();
        let models = discover_with(&cli, None).unwrap();
        assert_eq!(models[1].id, "opus");
        for mode in [
            RunMode::Proposal,
            RunMode::Access(Access::Ask),
            RunMode::Access(Access::Build),
        ] {
            let (tx, rx) = mpsc::channel();
            let ctx = RunContext {
                shared: Arc::new(Shared::new(tx, vec![])),
            };
            run_with(&cli, &request(dir.path()), &ctx, mode).unwrap();
            assert_eq!(
                rx.try_recv().unwrap(),
                Event::Text("fixture response".into())
            );
            assert!(rx.try_recv().is_err());
        }
        let cancel = CancellationHandle::new();
        cancel.cancel();
        assert!(discover_with(&cli, Some(&cancel)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_a_stream_stops_the_cli_and_closes_its_pipes() {
        use crate::agent::Shared;
        use std::{fs, os::unix::fs::PermissionsExt, sync::mpsc, thread, time::Instant};
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("claude-stall");
        fs::write(
            &cli,
            r#"#!/bin/sh
IFS= read -r input
printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"text","text":"ready"}]}}'
sleep 20
"#,
        )
        .unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        let (tx, rx) = mpsc::channel();
        let ctx = RunContext {
            shared: Arc::new(Shared::new(tx, vec![])),
        };
        let cancel = Arc::clone(&ctx.shared);
        let req = request(dir.path());
        let worker =
            thread::spawn(move || run_with(&cli, &req, &ctx, RunMode::Access(Access::Ask)));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            Event::Text("ready".into())
        );
        let start = Instant::now();
        cancel.cancel();
        assert!(worker.join().unwrap().is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(!cancel.control.has_active_process());
    }
}
