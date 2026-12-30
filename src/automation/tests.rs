use super::*;
use serde_json::{Value, json};

fn parse(value: Value) -> Result<(Recipe, Review)> {
    Recipe::parse(&value.to_string(), &Graph::new(), DATA_FOLDER)
}

#[test]
fn review_pins_the_workspace_data_folder_and_labels_every_file_access() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let workspace = disk::canonicalize(temp.path())?;
    let text = json!({
        "trigger":{"kind":"file","path":"input.txt"},
        "steps":[{"call":{"op":"read_file","path":"input.txt"}}]
    })
    .to_string();
    let prepare = || Pending::prepare(text.clone(), &Graph::new(), &workspace);
    let current = workspace.join("Looseleaf Data");
    let legacy = workspace.join("Aero Data");
    assert_eq!(prepare()?.directory, current);
    std::fs::create_dir(&legacy)?;
    std::fs::write(legacy.join("input.txt"), "old")?;
    let before = prepare()?;
    std::fs::create_dir(&current)?;
    std::fs::write(current.join("input.txt"), "new")?;
    let read = operations::Operation::ReadFile {
        path: "input.txt".into(),
    };
    for (pending, folder, content) in [
        (before, "Aero Data", "old"),
        (prepare()?, "Looseleaf Data", "new"),
    ] {
        assert_eq!(pending.directory, workspace.join(folder));
        assert_eq!(
            pending.trigger_label(),
            format!("On change to {folder}/input.txt")
        );
        assert_eq!(pending.review.scopes, [format!("Read {folder}/input.txt")]);
        assert_eq!(
            read.execute(&Value::Null, None, &pending.directory)?,
            content
        );
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn data_folder_selection_never_follows_a_link_or_retries_another_path() -> Result<()> {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir()?;
    let workspace = disk::canonicalize(temp.path())?;
    let legacy = workspace.join(LEGACY_DATA_FOLDER);
    symlink(&workspace, &legacy)?;
    assert_eq!(data_folder(&workspace), DATA_FOLDER);
    std::fs::remove_file(&legacy)?;
    std::fs::create_dir(&legacy)?;
    std::fs::write(legacy.join("input.txt"), "old")?;
    symlink(&legacy, workspace.join(DATA_FOLDER))?;
    let folder = data_folder(&workspace);
    assert_eq!(folder, DATA_FOLDER);
    let read = operations::Operation::ReadFile {
        path: "input.txt".into(),
    };
    assert!(
        read.execute(&Value::Null, None, &workspace.join(folder))
            .is_err()
    );
    Ok(())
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
    journal.save(text, Status::Saved).unwrap();
    drop(journal);
    let (journal, saved) = Journal::open(path.clone()).unwrap();
    let saved = saved.unwrap();
    assert!(saved.status == Status::Saved);
    assert_eq!(saved.text, text);
    let raw: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw.as_object().unwrap().len(), 2);
    assert!(raw.get("text").is_some() && raw.get("status").is_some());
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
    assert_eq!(
        pending.trigger_label(),
        "POST http://127.0.0.1:8042/looseleaf · bearer local"
    );
    let secrets = [("local".into(), Zeroizing::new(token.to_owned()))].into();
    // Cancel before arming. The journal may record a stopped listener but
    // can never hold any typed credential or listener capability.
    let control = Control::default();
    control.stop.store(true, Ordering::Release);
    assert!(pending.serve(&journal, secrets, &control).unwrap() == Status::Stopped);
    assert!(!std::fs::read_to_string(path).unwrap().contains(token));
}

#[test]
fn trigger_credential_must_be_distinct_from_remote_bearer_token() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = disk::canonicalize(dir.path()).unwrap();
    let path = workspace.join("automation.json");
    let (journal, _) = Journal::open(path.clone()).unwrap();
    let recipe = json!({
        "trigger":{"kind":"webhook","port":8025,"credential":"local"},
        "steps":[{"call":{"op":"http_get","url":"https://example.invalid","credential":"remote"}}]
    })
    .to_string();
    let pending = Pending::prepare(recipe, &Graph::new(), &workspace).unwrap();
    let secrets = ["local", "remote"]
        .into_iter()
        .map(|name| {
            (
                name.into(),
                Zeroizing::new("fixture-token-do-not-share".to_owned()),
            )
        })
        .collect();
    assert!(pending.approve(journal, secrets).is_err());
    assert!(!path.exists());
}

#[test]
fn job_persists_running_before_work_and_stop_interrupts_delay() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = disk::canonicalize(dir.path()).unwrap();
    let path = workspace.join("automation.json");
    let (journal, _) = Journal::open(path.clone()).unwrap();
    let recipe = json!({"input":12,"steps":[{"delay_ms":30000}]}).to_string();
    let pending = Pending::prepare(recipe, &Graph::new(), &workspace).unwrap();
    assert_eq!(pending.initial_input().as_deref(), Some("12"));
    let job = pending.approve(journal, Credentials::new()).unwrap();
    let wait = |condition: &dyn Fn() -> bool| {
        let until = Instant::now() + Duration::from_secs(3);
        while !condition() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let status = || {
        std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok())
            .map(|record| record.status)
    };
    wait(&|| status() == Some(Status::Running));
    job.stop();
    job.stop();
    wait(&|| job.finished());
    assert_eq!(job.terminal(), Some(Terminal::Cancelled));
    assert!(status() == Some(Status::Stopped));
    assert!(job.progress().unwrap().output.is_empty());
}
