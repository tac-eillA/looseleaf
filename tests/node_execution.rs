//! Start the actual headless worker without inheriting a display, user profile
//! or model configuration. It must answer once, then exit without launching GPUI.
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn evaluate(expr: &str, x: Value) -> Value {
    let tmp = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_looseleaf"))
        .env_clear()
        .arg("--looseleaf-lua-worker")
        .current_dir(tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = json!([{
        "inputs":["x"],"outputs":["y"],
        "code":format!("return function(input) return {{y = {expr}}} end")
    },{"x":x}]);
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&request).unwrap())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn worker_passes_typed_values_returns_errors_and_exits() {
    let first = evaluate("{ result = input.x * 3, enabled = true }", json!(7));
    assert_eq!(first, json!({"Ok":{"y":{"result":21,"enabled":true}}}));
    let next = evaluate(
        "input.x.enabled and (input.x.result + 1)",
        first["Ok"]["y"].clone(),
    );
    assert_eq!(next, json!({"Ok":{"y":22}}));
    assert!(evaluate("io.open('file')", json!(0))["Err"].is_string());
    assert!(
        evaluate("(function() while true do end end)()", json!(0))["Err"]
            .as_str()
            .unwrap()
            .contains("instruction")
    );
}
