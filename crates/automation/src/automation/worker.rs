//! A native worker accepts one previously approved operation, never a flow,
//! grant or host command. No secrets in argv, environment, errors or logs.
use super::operations::Operation;
use anyhow::{Result, ensure};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub const ARG: &str = "--looseleaf-operation-worker";
const MAX_REQUEST: usize = 192 * 1024;
const MAX_REPLY: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(12);

fn once() -> Result<()> {
    let mut data = Zeroizing::new(Vec::new());
    std::io::stdin()
        .lock()
        .take(MAX_REQUEST as u64 + 1)
        .read_to_end(&mut data)?;
    let json = dispatch(&data, Operation::execute)?;
    std::io::stdout().lock().write_all(json.as_bytes())?;
    Ok(())
}

fn dispatch(
    data: &[u8],
    execute: impl FnOnce(&Operation, &Value, Option<&str>, &Path) -> Result<Value>,
) -> Result<String> {
    ensure!(data.len() <= MAX_REQUEST);
    let (op, value, secret, root): (Operation, Value, Option<String>, PathBuf) =
        serde_json::from_slice(data)?;
    let secret = secret.map(Zeroizing::new);
    let secret = secret.as_ref().map(|s| s.as_str());
    op.validate()?;
    ensure!(op.credential().is_some() == secret.is_some());
    let result = execute(&op, &value, secret, &root)?;
    let json = serde_json::to_string(&result)?;
    ensure!(json.len() <= MAX_REPLY && !secret.is_some_and(|s| json.contains(s)));
    Ok(json)
}

#[test]
fn invalid_authority_is_rejected_before_dispatch() {
    use serde_json::json;
    let request = |op: Value, secret: Option<&str>| {
        serde_json::to_vec(&(op, "public input", secret, Path::new("workspace"))).unwrap()
    };
    for data in [
        request(json!({"op":"read_file", "path":"../outside.txt"}), None),
        request(json!({"op":"format_json"}), Some("private-token")),
        request(
            json!({"op":"http_get", "url":"https://example.invalid", "credential":"private"}),
            None,
        ),
    ] {
        assert!(
            dispatch(&data, |_, _, _, _| panic!(
                "unauthorized operation reached execution"
            ))
            .is_err()
        );
    }
    let valid = request(json!({"op":"format_json"}), None);
    assert_eq!(
        dispatch(&valid, |_, input, _, _| Ok(input.clone())).unwrap(),
        r#""public input""#
    );
}

pub fn main() -> i32 {
    if std::thread::Builder::new()
        .spawn(|| {
            std::thread::sleep(TIMEOUT + Duration::from_secs(1));
            std::process::exit(2);
        })
        .is_err()
        || once().is_err()
    {
        1
    } else {
        0
    }
}

pub fn invoke(
    op: &Operation,
    value: &Value,
    secret: Option<&str>,
    root: &Path,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<Value> {
    let dir = looseleaf_domain::private_temp::private_tempdir("looseleaf-operation-")?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg(ARG)
        .current_dir(dir.path())
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if matches!(
        op,
        Operation::OpenBrowser { .. } | Operation::MailDraft { .. }
    ) {
        // Graph input cannot select the handler or its environment. Keep
        // desktop discovery available without inheriting keys or overrides.
        for key in [
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "XAUTHORITY",
            "DBUS_SESSION_BUS_ADDRESS",
            "XDG_RUNTIME_DIR",
            "XDG_CURRENT_DESKTOP",
            "XDG_DATA_DIRS",
            "XDG_CONFIG_HOME",
            "HOME",
            "SystemRoot",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        if let Some(paths) = std::env::var_os("PATH") {
            command.env(
                "PATH",
                std::env::join_paths(std::env::split_paths(&paths).filter(|p| p.is_absolute()))?,
            );
        }
    }
    let data = serde_json::to_vec(&(op, value, secret, root))?;
    ensure!(data.len() <= MAX_REQUEST);
    let result = crate::execution::exchange(
        command,
        data,
        MAX_REPLY,
        cancel,
        deadline.min(Instant::now() + TIMEOUT),
    )
    .map_err(|_| anyhow::anyhow!("Native operation failed or timed out."))?;
    Ok(serde_json::from_slice(&result)?)
}
