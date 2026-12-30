use super::*;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

fn model(source: Source, id: &str) -> Model {
    Model {
        source,
        id: id.into(),
        label: id.into(),
    }
}

fn server_config() -> LocalConfig {
    LocalConfig {
        base_url: "http://127.0.0.1:8080/v1".into(),
        key_env: "LOOSELEAF_TEST_KEY".into(),
    }
}

#[test]
fn old_settings_follow_the_picker_until_individual_roles_are_pinned() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_at(dir.path()).unwrap();
    let old = Routes::load(&store).unwrap();
    assert!(!dir.path().join(FILE).exists());
    let local = server_config();
    let default = model(Source::Pi, "default");
    for role in Role::ALL {
        assert_eq!(
            old.resolve(role, &default, &local),
            (default.clone(), local.clone())
        );
    }
    let mut routes = old.clone();
    let build = model(Source::Local, "fixture:latest");
    let chat = model(Source::Codex, "fixture");
    routes
        .pins
        .insert(Role::Build, Target::new(&build, &local).unwrap());
    routes
        .pins
        .insert(Role::Chat, Target::new(&chat, &local).unwrap());
    routes.save(&store, &old).unwrap();
    let loaded = Routes::load(&Store::open_at(dir.path()).unwrap()).unwrap();
    assert_eq!(routes, loaded);
    let other = LocalConfig {
        base_url: "http://127.0.0.1:8989/v1".into(),
        key_env: "OTHER_KEY".into(),
    };
    assert_eq!(
        loaded.resolve(Role::Build, &default, &other),
        (build, local)
    );
    let (actual, unused) = loaded.resolve(Role::Chat, &default, &other);
    assert_eq!(actual, chat);
    assert!(unused.key_env.is_empty() && unused.base_url.is_empty());
    assert_eq!(
        loaded.resolve(Role::Generation, &default, &other),
        (default.clone(), other.clone())
    );
    assert_eq!(
        loaded.resolve(Role::Proposal, &default, &other),
        (default, other)
    );
    assert!(old.save(&store, &old).is_err(), "stale edits must fail");
    assert_eq!(Routes::load(&store).unwrap(), loaded);
    old.save(&store, &loaded).unwrap();
    assert_eq!(Routes::load(&store).unwrap(), old);
}

#[test]
fn corrupt_or_newer_routes_are_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_at(dir.path()).unwrap();
    let path = dir.path().join(FILE);
    let invalid = vec![b' '; MAX_FILE as usize + 1];
    for bytes in [
        invalid.as_slice(),
        br#"{"version":2,"pins":{}}"#,
        br#"{"version":1,"pins":{"new_role":{"source":"pi","id":"default"}}}"#,
        br#"{"version":1,"pins":{"chat":{"source":"local","id":"test"}}}"#,
        br#"{"version":1,"pins":{"chat":{"source":"pi","id":"test","api_key":"bad"}}}"#,
        br#"{"version":1,"pins":{"chat":{"source":"pi","id":"-option"}}}"#,
        br#"{"version":1,"pins":{"chat":{"source":"local","id":"m","endpoint":{"base_url":"http://u:p@localhost","key_env":""}}}}"#,
        br#"{"version":1,"pins":{"chat":{"source":"local","id":"m","endpoint":{"base_url":"http://localhost","key_env":"sk-no-secret"}}}}"#,
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(Routes::load(&store).is_err());
        assert!(Routes::default().save(&store, &Routes::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn only_literal_loopback_and_uncredentialed_standard_paths_are_probeable() {
    for raw in [
        "http://example.invalid/v1",
        "http://localhost.invalid",
        "http://10.0.0.1/v1",
        "http://[::2]/",
        "http://u:p@127.0.0.1",
        "http://127.0.0.1/v1?token=test",
        "http://127.0.0.1/foo/v1",
        "ftp://127.0.0.1",
        "http://localhost:0",
    ] {
        assert!(probe_base(raw).is_none(), "{raw}");
    }
    assert_eq!(
        probe_base("http://localhost:4567/").as_deref(),
        Some("http://127.0.0.1:4567/v1")
    );
    assert_eq!(
        probe_base("http://[::1]:4567/v1/").as_deref(),
        Some("http://[::1]:4567/v1")
    );
    assert_eq!(probe_bases(&server_config()).len(), 4);
    let mut remote = server_config();
    remote.base_url = "https://example.invalid/v1".into();
    assert!(
        probe_bases(&remote)
            .iter()
            .all(|base| base.starts_with("http://127.0.0.1:"))
    );
    assert!(
        test_inference(&Target::new(&model(Source::Local, "test"), &remote).unwrap()).is_none()
    );
}

#[test]
fn discovery_bounds_and_deduplicates_untrusted_model_ids() {
    let mut data = vec![
        json!({"id":"-option"}),
        json!({"id":"two words"}),
        json!({"id":"id0"}),
        json!({"id":"s".repeat(513)}),
    ];
    data.extend((0..100).map(|n| json!({"id":format!("id{n}")})));
    let models = parse_models(&server_config().base_url, &json!({"data": data}));
    assert_eq!(models.len(), MAX_PER_ENDPOINT);
    assert_eq!(models[0].id, "id0");
    assert_eq!(models[1].id, "id1");
    assert_eq!(models[MAX_PER_ENDPOINT - 1].id, "id63");
}

fn fixture(
    bodies: Vec<(&'static str, String)>,
) -> (String, thread::JoinHandle<Vec<(String, String)>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let mut requests = vec![];
        for (status, body) in bodies {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            let length = headers
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or_default();
            let mut content = vec![0; length];
            reader.read_exact(&mut content).unwrap();
            requests.push((headers, String::from_utf8(content).unwrap()));
            let _ = write!(
                socket,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
        requests
    });
    (base, server)
}

#[test]
fn local_discovery_and_real_completion_request_are_separate_and_credential_free() {
    let (base, server) = fixture(vec![
        ("200 OK", json!({"data":[{"id":"fixture"}]}).to_string()),
        (
            "200 OK",
            json!({"choices":[{"message":{"role":"assistant","content":"OK"}}]}).to_string(),
        ),
    ]);
    let models = discover(&[base]);
    assert_eq!(models.len(), 1);
    assert!(models[0].selection().1.key_env.is_empty());
    assert!(test_inference(&models[0]).is_some());
    let requests = server.join().unwrap();
    assert!(requests[0].0.starts_with("GET /v1/models "));
    assert!(requests[0].1.is_empty());
    assert!(requests[1].0.starts_with("POST /v1/chat/completions "));
    for (headers, _) in &requests {
        let headers = headers.to_ascii_lowercase();
        assert!(!headers.contains("authorization:"));
        assert!(!headers.contains("cookie:"));
    }
    assert_eq!(
        serde_json::from_str::<Value>(&requests[1].1).unwrap(),
        json!({"model":"fixture","messages":[{"role":"user","content":"Reply with OK."}],"max_tokens":16,"stream":false})
    );
}

#[test]
fn reject_redirects_oversized_output_errors_and_empty_inference() {
    for (status, body) in [
        ("302 Found\r\nLocation: /ignored", "{}".into()),
        ("200 OK", " ".repeat(MAX_RESPONSE as usize + 1)),
        ("200 OK", json!({"choices":[{"message":{"role":"assistant","content":"  "}}]}).to_string()),
        ("200 OK", json!({"error":"server error","choices":[{"message":{"role":"assistant","content":"OK"}}]}).to_string()),
        ("200 OK", json!({"choices":[{"message":{"role":"assistant","content":"OK","tool_calls":[{}]}}]}).to_string()),
    ] {
        let (base, server) = fixture(vec![(status,body)]);
        let target = parse_models(&base, &json!({"data":[{"id":"fixture"}]})).remove(0);
        assert!(test_inference(&target).is_none());
        assert_eq!(server.join().unwrap().len(), 1);
    }
}
