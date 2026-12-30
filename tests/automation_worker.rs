//! Exercise the actual worker boundary without networking, launching a desktop
//! application, accessing a user's profile, or involving an agent.
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn invoke(root: &Path, op: Value, value: Value, secret: Option<&str>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_looseleaf"))
        .arg("--looseleaf-operation-worker")
        .env_clear()
        .env("PATH", root)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input = serde_json::to_vec(&(op, value, secret, root)).unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn worker_revalidates_authority_and_silences_private_failures() {
    let temp = tempfile::tempdir().unwrap();
    let inside = temp.path().join("workspace");
    std::fs::create_dir(&inside).unwrap();
    std::fs::write(inside.join("inside.txt"), "allowed").unwrap();
    std::fs::write(temp.path().join("outside.txt"), "private sibling").unwrap();
    let root = looseleaf::disk::canonicalize(&inside).unwrap();
    let read = invoke(
        &root,
        json!({"op":"read_file","path":"inside.txt"}),
        Value::Null,
        None,
    );
    assert!(read.status.success() && read.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&read.stdout).unwrap(),
        "allowed"
    );

    let credential = "fake-private-token-for-test";
    for (op, value, secret) in [
        (
            json!({"op":"read_file","path":"../outside.txt"}),
            Value::Null,
            None,
        ),
        (
            json!({"op":"format_json"}),
            json!("public input"),
            Some(credential),
        ),
        (json!({"op":"parse_json"}), json!(credential), None),
        (json!({"op":"unrecognized"}), json!(credential), None),
    ] {
        let result = invoke(&root, op, value, secret);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty() && result.stderr.is_empty());
    }
    let result = invoke(
        &root,
        json!({"op":"parse_csv"}),
        json!("city,count\nOslo,4\n"),
        None,
    );
    assert!(result.status.success() && result.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&result.stdout).unwrap(),
        json!([{"city":"Oslo","count":"4"}])
    );
}

#[cfg(target_os = "linux")]
#[test]
fn desktop_requests_reach_only_a_disposable_launcher_as_one_argument() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let root = looseleaf::disk::canonicalize(temp.path()).unwrap();
    let helper = root.join("xdg-open");
    std::fs::write(
        &helper,
        "#!/bin/sh\n[ \"$#\" = 1 ] || exit 1\nprintf '%s' \"$1\" > request\n",
    )
    .unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
    for (op, value, expected) in [
        (
            json!({"op":"open_browser","url":"https://example.invalid/help"}),
            Value::Null,
            "https://example.invalid/help",
        ),
        (
            json!({"op":"mail_draft","to":"test@example.invalid"}),
            json!({"body":"A & B","subject":"Review"}),
            "mailto:test@example.invalid?subject=Review&body=A%20%26%20B",
        ),
    ] {
        let result = invoke(&root, op, value, None);
        assert!(result.status.success() && result.stderr.is_empty());
        assert_eq!(
            std::fs::read_to_string(root.join("request")).unwrap(),
            expected
        );
    }
}
