use super::*;
use serde_json::{Value, json};

fn parse(value: Value) -> Result<(Recipe, Review)> {
    Recipe::parse(&value.to_string(), &Graph::new())
}

#[test]
fn conditional_runs_one_path_and_retries_from_original_input() {
    let (recipe, review) = parse(json!({
        "input":{"ok":true,"count":3},
        "steps":[{"branch":{
            "pointer":"/ok","equals":true,
            "then":[{"pick":"/count"},{"repeat":{"times":2,"steps":[
                {"retry":{"attempts":2,"wait_ms":0,"steps":[{"call":{"op":"format_json"}}]}}
            ]}}],
            "otherwise":[{"call":{"op":"parse_csv"}}]
        }}]
    }))
    .unwrap();
    assert_eq!(review.limit, 9);
    assert!(review.scopes.iter().any(|s| s.contains("CSV")));
    let mut calls = 0;
    let result = recipe
        .run(&Graph::new(), &AtomicBool::new(false), |op, v, _| {
            assert_eq!(op, &operations::Operation::FormatJson);
            calls += 1;
            if calls % 2 == 1 {
                anyhow::bail!("Transient");
            }
            Ok(json!(v.as_i64().unwrap() + 1))
        })
        .unwrap();
    assert_eq!((result, calls), (json!(5), 4));
}

#[test]
fn rejects_unknown_fields_unreachable_invalid_actions_and_amplification() {
    for bad in [
        json!({"steps":[{"delay_ms":1}],"approved":true}),
        json!({"steps":[{"call":{"op":"read_file","path":"../hidden"}}]}),
        json!({"steps":[{"branch":{"pointer":"","equals":null,"then":[{"delay_ms":0}],"otherwise":[{"delay_ms":31000}]}}]}),
        json!({"steps":[{"repeat":{"times":16,"steps":[{"repeat":{"times":4,"steps":[{"delay_ms":1}]}}]}}]}),
        json!({"steps":[{"retry":{"attempts":2,"wait_ms":1,"steps":[{"call":{"op":"create_file","path":"new.txt"}}]}}]}),
        json!({"steps":[{"call":{"op":"http_get","url":"https://example.com","secret":"unsafe"}}]}),
        json!({"trigger":{"kind":"webhook","port":8081,"credential":"hook"},"steps":[{"call":{"op":"http_get","url":"https://example.com","credential":"hook"}}]}),
    ] {
        assert!(parse(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn canceled_or_oversized_steps_do_not_reach_a_later_operation() {
    let (recipe, _) =
        parse(json!({"steps":[{"call":{"op":"format_json"}},{"call":{"op":"parse_json"}}]}))
            .unwrap();
    let run = |cancel| {
        let mut count = 0;
        assert!(
            recipe
                .run(&Graph::new(), &AtomicBool::new(cancel), |_, _, _| {
                    count += 1;
                    Ok(Value::String("a".repeat(65537)))
                })
                .is_err()
        );
        count
    };
    assert_eq!(run(true), 0);
    assert_eq!(run(false), 1);
}

#[test]
fn interrupted_records_cannot_resume_or_grant_access_and_writers_are_exclusive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("automation.json");
    let (journal, record) = Journal::open(path.clone()).unwrap();
    assert!(record.is_none());
    assert!(Journal::open(path.clone()).is_err());
    let text = r#"{"steps":[{"delay_ms":123}]}"#;
    journal.save(text, Status::Running).unwrap();
    drop(journal);
    let (journal, record) = Journal::open(path.clone()).unwrap();
    let record = record.unwrap();
    assert!(record.status.recovered().contains("Interrupted"));
    assert_eq!(record.text, text);
    drop(journal);
    std::fs::write(&path, "corrupt").unwrap();
    assert!(Journal::open(path.clone()).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "corrupt");
}

#[test]
fn webhook_secret_is_ephemeral_and_approval_requires_all_references() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("automation.json");
    let (journal, _) = Journal::open(path.clone()).unwrap();
    let workspace = disk::canonicalize(dir.path()).unwrap();
    let text = json!({"trigger":{"kind":"webhook","port":8042,"credential":"local"},"steps":[{"delay_ms":1}]}).to_string();
    let prepare = || Pending::prepare(text.clone(), &Graph::new(), &workspace).unwrap();
    assert!(
        prepare()
            .approve(journal.clone(), Credentials::new())
            .is_err()
    );
    assert!(!path.exists());
    let token = "disposable-fixture-123456";
    let pending = prepare();
    let secrets = [("local".into(), Zeroizing::new(token.to_owned()))].into();
    // Cancel before arming. The journal may record a stopped listener but
    // can never hold any typed credential or listener capability.
    let control = Control::default();
    control.stop.store(true, Ordering::Release);
    assert!(pending.serve(&journal, secrets, &control).unwrap() == Status::Stopped);
    assert!(!std::fs::read_to_string(path).unwrap().contains(token));
}
