//! One fresh, short-lived process per node. The child receives only the source,
//! pin names and resolved input values on stdin. No project or model context.
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::{Blueprint, Values, lua};

pub(crate) const WORKER_ARG: &str = "--looseleaf-lua-worker";
const MAX_REQUEST: usize = 512 * 1024;
const MAX_REPLY: usize = 72 * 1024;
const NODE_TIMEOUT: Duration = Duration::from_secs(3);

fn evaluate_request() -> Result<Values, String> {
    let mut data = Vec::new();
    std::io::stdin()
        .lock()
        .take((MAX_REQUEST + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > MAX_REQUEST {
        return Err("Node inputs are too large.".into());
    }
    let (definition, inputs): (Blueprint, Values) =
        serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    lua::evaluate(&definition, &inputs)
}

pub(crate) fn worker_main() -> i32 {
    // The parent also enforces a deadline. This independent watchdog covers
    // a parent crash while Lua is in a long-running native string operation.
    if thread::Builder::new()
        .name("lua-watchdog".into())
        .spawn(|| {
            thread::sleep(NODE_TIMEOUT + Duration::from_secs(1));
            std::process::exit(2);
        })
        .is_err()
    {
        return 1;
    }
    let reply =
        evaluate_request().map_err(|message| message.chars().take(1024).collect::<String>());
    let mut stdout = std::io::stdout().lock();
    if serde_json::to_writer(&mut stdout, &reply).is_err() || stdout.flush().is_err() {
        return 1;
    }
    0
}

pub(super) fn invoke(
    binary: &Path,
    dir: &Path,
    definition: &Blueprint,
    inputs: &Values,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<Values, String> {
    let input = serde_json::to_vec(&(definition, inputs)).map_err(|e| e.to_string())?;
    if input.len() > MAX_REQUEST {
        return Err("Combined inputs are too large for one node.".into());
    }
    let mut command = Command::new(binary);
    command
        .arg(WORKER_ARG)
        .env_clear()
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let bytes = exchange(
        command,
        input,
        MAX_REPLY,
        cancel,
        deadline.min(Instant::now() + NODE_TIMEOUT),
    )?;
    serde_json::from_slice(&bytes).map_err(|_| "Invalid LuaJIT worker response.".to_string())?
}

/// Only piped stdin and stdout carry payloads. Always reap on timeout or
/// cancellation, including when a pipe would block on a large payload.
pub(crate) fn exchange(
    mut command: Command,
    input: Vec<u8>,
    max_reply: usize,
    cancel: &AtomicBool,
    until: Instant,
) -> Result<Vec<u8>, String> {
    if cancel.load(Ordering::Acquire) || Instant::now() >= until {
        return Err("Run cancelled or expired.".into());
    }
    let input = zeroize::Zeroizing::new(input);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("Couldn’t start worker: {e}"))?;
    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    // Drain output concurrently. Either pipe can exceed the OS pipe buffer.
    let io = thread::Builder::new()
        .name("looseleaf-worker-pipes".into())
        .spawn(move || -> std::io::Result<_> {
            stdin.write_all(&input)?;
            drop(stdin);
            let mut bytes = Vec::new();
            stdout
                .take((max_reply + 1) as u64)
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        });
    let io = match io {
        Ok(io) => io,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e.to_string());
        }
    };
    let status = loop {
        if cancel.load(Ordering::Acquire) {
            break Err("Run cancelled.".into());
        }
        if Instant::now() >= until {
            break Err("Worker timed out. Check loops and large operations.".into());
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break Ok(()),
            Ok(Some(_)) => {
                break Err(
                    "Isolated worker stopped unexpectedly. Check the function and input size."
                        .into(),
                );
            }
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(e) => break Err(e.to_string()),
        }
    };
    if status.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let bytes = io.join();
    status?;
    let bytes = bytes
        .map_err(|_| "Worker communication failed.")?
        .map_err(|e| e.to_string())?;
    if bytes.len() > max_reply {
        return Err("Worker returned too much data.".into());
    }
    Ok(bytes)
}
