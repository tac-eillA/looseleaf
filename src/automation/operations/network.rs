//! Fixed HTTPS targets. Filter the resolver result passed directly to the
//! transport so that validation never causes a second DNS lookup.

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use ureq::{
    Agent, Error,
    config::Config,
    http::{HeaderValue, Request, Uri},
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};
use url::Url;
use zeroize::Zeroizing;

use super::{MAX_BYTES, formats};

pub(super) fn valid_domain(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|part| {
            (1..=63).contains(&part.len())
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && !matches!(
            host.rsplit('.').next(),
            Some("local" | "localhost" | "internal" | "home" | "lan")
        )
}

pub(super) fn validate_url(url: &str) -> Result<()> {
    ensure!(url.len() <= 512 && url.is_ascii(), "Use a short HTTPS URL.");
    let parsed = Url::parse(url).ok().context("Invalid HTTPS URL.")?;
    // Require canonical text even for paths (no dot-segment normalization,
    // escapes, userinfo, query tokens, fragment or nonstandard port).
    let domain = parsed.domain().context("Use a DNS hostname.")?;
    ensure!(
        parsed.scheme() == "https"
            && valid_domain(domain)
            && parsed
                .path()
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~/".contains(&b))
            && (url == format!("https://{domain}{}", parsed.path())
                || url == format!("https://{domain}")),
        "Use a fixed HTTPS domain and plain path without credentials, query or fragment."
    );
    Ok(())
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            a != 0
                && a < 224
                && !v4.is_private()
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_documentation()
                && !matches!(
                    (a, b, c),
                    (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
                )
        }
        IpAddr::V6(v6) => {
            let [first, second, ..] = v6.segments();
            // Global unicast only, excluding special use, 6to4 and documentation ranges.
            (0x2000..=0x3fff).contains(&first)
                && !matches!(
                    (first, second),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0x0fff)
                )
        }
    }
}

#[derive(Debug)]
struct PublicResolver;

impl Resolver for PublicResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, Error> {
        let addresses = DefaultResolver::default().resolve(uri, config, timeout)?;
        if addresses
            .iter()
            .all(|addr| public_ip(addr.ip()) && addr.port() == 443)
        {
            Ok(addresses)
        } else {
            Err(Error::HostNotFound)
        }
    }
}

fn client() -> Agent {
    let config = Agent::config_builder()
        .proxy(None)
        .https_only(true)
        .max_redirects(0)
        .max_response_header_size(32 * 1024)
        .timeout_global(Some(Duration::from_secs(8)))
        .timeout_connect(Some(Duration::from_secs(3)))
        .timeout_resolve(Some(Duration::from_secs(3)))
        .user_agent(concat!("Looseleaf/", env!("CARGO_PKG_VERSION")))
        .build();
    Agent::with_parts(config, DefaultConnector::default(), PublicResolver)
}

fn request(
    url: &str,
    post: Option<&Value>,
    token: Option<&str>,
) -> Result<ureq::http::Response<ureq::Body>> {
    let mut builder = if post.is_some() {
        Request::post(url)
    } else {
        Request::get(url)
    };
    if let Some(secret) = token {
        let authorization = Zeroizing::new(format!("Bearer {secret}"));
        let mut value = HeaderValue::from_str(&authorization)?;
        value.set_sensitive(true);
        builder = builder.header("Authorization", value);
    }
    let agent = client();
    let response = if let Some(data) = post {
        agent.run(
            builder
                .header("Content-Type", "application/json")
                .body(serde_json::to_vec(data)?)?,
        )?
    } else {
        agent.run(builder.body(())?)?
    };
    ensure!(response.status().is_success(), "Request failed.");
    Ok(response)
}

pub(super) fn http(url: &str, post: Option<&Value>, token: Option<&str>) -> Result<Value> {
    http_result(request(url, post, token)?, token.is_some())
}

fn http_result(
    mut response: ureq::http::Response<ureq::Body>,
    authenticated: bool,
) -> Result<Value> {
    let status = response.status().as_u16();
    // Never expose an arbitrary authenticated server's headers or body. Both
    // could reflect Authorization in a form a literal redactor would miss.
    if authenticated {
        return Ok(json!({"status": status}));
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_BYTES as u64)
        .read_to_vec()?;
    Ok(json!({"status": status, "body": String::from_utf8(body)?}))
}

pub(super) fn rss(url: &str) -> Result<Value> {
    let bytes = request(url, None, None)?
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_vec()?;
    formats::feed(std::str::from_utf8(&bytes)?)
}

pub(super) fn github(owner: &str, repo: &str, token: Option<&str>) -> Result<Value> {
    let url = format!("https://api.github.com/repos/{owner}/{repo}/issues?state=open&per_page=20");
    let bytes = request(&url, None, token)?
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_vec()?;
    issues(&bytes, token)
}

fn issues(bytes: &[u8], token: Option<&str>) -> Result<Value> {
    let mut out = Vec::new();
    for issue in serde_json::from_slice::<Vec<Value>>(bytes)?.iter().take(20) {
        if issue.get("pull_request").is_none() {
            let number = issue["number"].as_u64().context("Missing issue number.")?;
            let title = issue["title"].as_str().context("Missing issue title.")?;
            ensure!(
                !token.is_some_and(|s| title.contains(s)),
                "Unexpected response."
            );
            out.push(json!({"number": number, "title": title}));
        }
    }
    Ok(Value::Array(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticated_responses_never_expose_echoes_and_public_bodies_are_capped() {
        let fixture = |body: Vec<u8>| {
            ureq::http::Response::builder()
                .status(201)
                .header("X-Fixture", "private")
                .body(ureq::Body::builder().data(body))
                .unwrap()
        };
        let echo = fixture(b"Bearer fixture".to_vec());
        assert_eq!(http_result(echo, true).unwrap(), json!({"status":201}));
        assert_eq!(
            http_result(fixture(b"hello".to_vec()), false).unwrap(),
            json!({"status":201,"body":"hello"})
        );
        assert!(http_result(fixture(vec![b'a'; MAX_BYTES + 1]), false).is_err());
    }

    #[test]
    fn blocks_private_dns_answers_and_disables_redirects_and_proxies() {
        for addr in [
            "127.0.0.1",
            "10.10.2.3",
            "0.1.2.3",
            "169.254.169.254",
            "100.64.1.1",
            "172.31.255.1",
            "192.0.2.1",
            "192.168.3.4",
            "224.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "2002:7f00:1::",
            "fd00::1",
            "fe80::33",
        ] {
            assert!(!public_ip(addr.parse().unwrap()), "{addr}");
        }
        assert!(public_ip("1.1.1.1".parse().unwrap()));
        assert!(public_ip("2606:4700:4700::1111".parse().unwrap()));
        let agent = client();
        assert_eq!(agent.config().max_redirects(), 0);
        assert!(agent.config().https_only());
        assert!(agent.config().proxy().is_none());
    }

    #[test]
    fn github_returns_issues_only_and_fails_closed_on_decoded_token_echo() {
        let bytes = br#"[{"number":1,"title":"first","unexpected":"secret"},{"number":2,"title":"pr","pull_request":{}}]"#;
        assert_eq!(
            issues(bytes, Some("secret")).unwrap(),
            json!([{"number":1,"title":"first"}])
        );
        let echo = br#"[{"number":3,"title":"secr\u0065t"}]"#;
        assert!(issues(echo, Some("secret")).is_err());
    }
}
