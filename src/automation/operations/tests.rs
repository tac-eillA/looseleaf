//! All inputs are disposable. Nothing dispatches a desktop app or a network request.
use super::*;
use serde_json::json;
use std::fs;

fn run(op: Operation, input: Value) -> Result<Value> {
    op.execute(&input, None, Path::new(""))
}

#[test]
fn json_and_csv_interoperate_with_named_values_and_utf8() {
    let input =
        json!([{"city":"New York, NY","memo":"café\nsecond line"},{"city":"Oslo","memo":"\"hi\""}]);
    let csv = run(Operation::FormatCsv, input.clone()).unwrap();
    assert_eq!(run(Operation::ParseCsv, csv).unwrap(), input);
    let encoded = run(Operation::FormatJson, input.clone()).unwrap();
    assert_eq!(run(Operation::ParseJson, encoded).unwrap(), input);
    assert!(run(Operation::ParseCsv, json!("key,key\n1,2\n")).is_err());
    assert!(run(Operation::ParseCsv, json!("a,b\n1\n")).is_err());
    assert!(run(Operation::FormatCsv, json!([{"key":" =FORMULA()"}])).is_err());
    assert!(run(Operation::FormatCsv, json!([{"a":"a"},{"b":"b"}])).is_err());
}

#[test]
fn rejects_oversize_and_never_quotes_bad_payloads_in_errors() {
    let payload = "private-fixture".repeat(5000);
    assert!(run(Operation::FormatJson, json!(payload)).is_err());
    let err = run(Operation::ParseJson, json!("private-fixture")).unwrap_err();
    assert!(!format!("{err:#}").contains("fixture"));
    let expands = format!("{}\n{}", "long".repeat(32), "x\n".repeat(512));
    assert!(run(Operation::ParseCsv, json!(expands)).is_err());
}

#[test]
fn rejects_hidden_traversing_device_and_non_data_paths() {
    for path in [
        "",
        "..",
        "dir/../other",
        "./a",
        "/a",
        "a/",
        "a//b",
        "dir/.git/config",
        "NUL.txt",
        "CoM1",
        "dir/file.",
        "C:\\secret",
        "a:ads",
        "a\nb",
        "a\0b",
    ] {
        assert!(validate_path(path).is_err(), "{path}");
    }
    for path in [
        "config",
        "bad.desktop",
        "file.command",
        "out.exe",
        "dir.csv/run.sh",
    ] {
        assert!(
            Operation::CreateFile { path: path.into() }
                .validate()
                .is_err()
        );
    }
}

#[test]
fn creates_once_and_reads_back_through_existing_directory() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    fs::create_dir(root.join("results"))?;
    let path = "results/a b.txt";
    let write = Operation::CreateFile { path: path.into() };
    assert_eq!(
        write.execute(&json!("hello"), None, &root)?,
        json!({"bytes":5})
    );
    assert!(write.execute(&json!("replace"), None, &root).is_err());
    let read = Operation::ReadFile { path: path.into() };
    assert_eq!(read.execute(&Value::Null, None, &root)?, "hello");
    fs::write(root.join(path), vec![0; MAX_BYTES + 1])?;
    assert!(read.execute(&Value::Null, None, &root).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn rejects_hard_links_symlinks_and_special_files_at_every_level() -> Result<()> {
    use std::os::unix::{fs::symlink, net::UnixListener};
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let data = root.join("Looseleaf Data");
    fs::create_dir(&data)?;
    fs::write(root.join("file.txt"), "private")?;
    symlink(&root, data.join("link"))?;
    symlink(root.join("file.txt"), data.join("sym.txt"))?;
    fs::hard_link(root.join("file.txt"), data.join("hard.txt"))?;
    let _socket = UnixListener::bind(data.join("special.txt"))?;
    for path in ["link/file.txt", "sym.txt", "hard.txt", "special.txt"] {
        assert!(files::open_input(&data, path).is_err(), "{path}");
    }
    assert!(files::create(&data, "link/write.txt", b"").is_err());
    assert!(!root.join("write.txt").exists());
    assert!(files::open_input(&data.join("link"), "file.txt").is_err());
    Ok(())
}

#[test]
fn sqlite_returns_only_the_approved_table_from_a_read_only_snapshot() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let path = root.join("inventory.db");
    let db = rusqlite::Connection::open(&path)?;
    db.execute_batch("CREATE TABLE items(name TEXT, quantity INT, note TEXT);
        INSERT INTO items VALUES('Tea', 8, NULL);
        CREATE VIEW alias AS SELECT * FROM items;
        CREATE TABLE large(value INT);
        WITH RECURSIVE c(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM c WHERE x < 150) INSERT INTO large SELECT x FROM c;")?;
    drop(db);
    let original = fs::read(&path)?;
    let query = |table: &str| {
        Operation::SqliteRows {
            path: "inventory.db".into(),
            table: table.into(),
        }
        .execute(&Value::Null, None, &root)
    };
    assert_eq!(
        query("items")?,
        json!([{"name":"Tea","quantity":8,"note":null}])
    );
    assert_eq!(query("large")?.as_array().unwrap().len(), 100);
    for name in [
        "alias",
        "sqlite_master",
        "items; DROP TABLE items",
        "missing",
    ] {
        assert!(query(name).is_err(), "{name}");
    }
    assert_eq!(fs::read(path)?, original);
    Ok(())
}

#[test]
fn parses_offline_rss_and_atom_without_external_entities() -> Result<()> {
    let rss = "<rss><channel><item><title>A &amp; B</title><link>https://news.test</link><pubDate>Today</pubDate></item></channel></rss>";
    let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><title>A &amp; B</title><link href="https://news.test"/><updated>Today</updated></entry></feed>"#;
    let expected = json!([{"title":"A & B", "link":"https://news.test", "date":"Today"}]);
    assert_eq!(formats::feed(rss)?, expected);
    assert_eq!(formats::feed(atom)?, expected);
    assert!(formats::feed("<!DOCTYPE rss [<!ENTITY a 'one'>]><rss><channel/></rss>").is_err());
    Ok(())
}

#[test]
fn fixed_https_targets_do_not_accept_embedded_secrets_or_ambiguous_hosts() {
    for url in [
        "http://example.org/public",
        "https://user:password@example.org",
        "https://a.test/?token=secret",
        "https://a.test/#x",
        "https://127.0.0.1",
        "https://0x7f000001/",
        "https://[::1]/",
        "https://service.local",
        "https://a.test:9999",
        "https://a.test/a/../x",
        "https://a.test/%2e%2e",
        "https://a.test/\n",
    ] {
        let op = Operation::OpenBrowser { url: url.into() };
        assert!(op.validate().is_err(), "{url}");
        assert_eq!(op.scope(crate::automation::DATA_FOLDER), "Invalid action");
    }
    let op = Operation::HttpPost {
        url: "https://service.test/submit".into(),
        credential: Some("test_token".into()),
    };
    assert!(
        op.scope(crate::automation::DATA_FOLDER)
            .contains("POST input to https://service.test/submit (credential test_token)")
    );
    assert!(op.execute(&Value::Null, None, Path::new("")).is_err());
    assert!(
        op.execute(&Value::Null, Some("bad\nheader"), Path::new(""))
            .is_err()
    );
    assert!(
        serde_json::from_value::<Operation>(
            json!({"op":"http_post","url":"https://service.test/","token":"no"})
        )
        .is_err()
    );
    assert!(serde_json::from_value::<Operation>(json!({"op":"command","cmd":"no"})).is_err());
    assert!(
        Operation::GithubIssues {
            owner: "org".into(),
            repo: "..".into(),
            credential: None
        }
        .validate()
        .is_err()
    );
}

#[test]
fn mail_is_a_draft_for_one_fixed_recipient_with_encoded_payload() -> Result<()> {
    let to = "a@example.org";
    Operation::MailDraft { to: to.into() }.validate()?;
    for bad in [
        "a@example.org?bcc=b@example.org",
        "a@example.org,b@example.org",
        "a\nb@example.org",
    ] {
        assert!(Operation::MailDraft { to: bad.into() }.validate().is_err());
    }
    let uri = formats::mailto(to, &json!({"subject":"hi &bcc=test","body":"Hello + ?\n"}))?;
    assert_eq!(
        uri,
        "mailto:a@example.org?subject=hi%20%26bcc%3Dtest&body=Hello%20%2B%20%3F%0A"
    );
    assert!(formats::mailto(to, &json!({"subject":"a\rb","body":"x"})).is_err());
    Ok(())
}

#[test]
fn calendar_uses_utc_folds_utf8_and_prevents_property_injection() -> Result<()> {
    let event = json!({"summary": "A, B; C\r\nATTENDEE:bad","description":"☕".repeat(50), "start":"2026-12-15T10:00:00+01:00", "end":"2026-12-15T11:00:00+01:00"});
    let ics = formats::calendar(&event)?;
    assert!(ics.contains("DTSTART:20261215T090000Z\r\n"));
    assert!(ics.contains(r"SUMMARY:A\, B\; C\nATTENDEE:bad"));
    assert!(ics.split("\r\n").all(|line| line.len() <= 75));
    assert!(ics.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));
    Ok(())
}

#[test]
fn transforms_reject_unexpected_fields_even_on_unit_variants() {
    for op in ["parse_json", "format_json", "parse_csv", "format_csv"] {
        let call = json!({"op":op});
        let parsed: Operation = serde_json::from_value(call.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), call);
        assert!(serde_json::from_value::<Operation>(json!({"op":op,"password":"sample"})).is_err());
    }
}
