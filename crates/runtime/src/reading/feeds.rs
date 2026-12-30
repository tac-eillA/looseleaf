//! Fixed daily feeds and the bounded HTTPS transport shared with topic search.

use std::{
    collections::HashSet,
    sync::{
        Mutex, TryLockError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, NaiveDate, Utc};
use roxmltree::{Document, Node, ParsingOptions};
use serde_json::{Value, json};
use url::Url;

use super::Source;

const RSS: &str = "https://rss.arxiv.org/rss/cs";
const POLL: Duration = Duration::from_millis(50);
const TIMEOUT: Duration = Duration::from_secs(11);
// Leave space for both sources, the plan's other fields and the Lua envelope.
const STORY_BYTES: usize = 20 * 1024;
const PAPER_BYTES: usize = 40 * 1024;

struct Cache {
    last_request: Option<Instant>,
    value: Option<(Instant, Value)>,
}

static STORIES: Mutex<Cache> = Mutex::new(Cache {
    last_request: None,
    value: None,
});
static PAPERS: Mutex<Cache> = Mutex::new(Cache {
    last_request: None,
    value: None,
});

fn check(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Acquire), "Run cancelled.");
    Ok(())
}

pub(super) fn fetch(source: Source, cancel: &AtomicBool) -> Result<Value> {
    let news = matches!(source, Source::HackerNews);
    let cache = if news { &STORIES } else { &PAPERS };
    // Keep at most one request in flight per feed. Other canvases can reuse
    // its result or cancel without waiting for a slow network connection.
    let mut slot = loop {
        check(cancel)?;
        match cache.try_lock() {
            Ok(guard) => break guard,
            Err(TryLockError::Poisoned(error)) => break error.into_inner(),
            Err(TryLockError::WouldBlock) => thread::sleep(POLL),
        }
    };
    let today = Utc::now().date_naive();
    if let Some((until, value)) = &slot.value
        && Instant::now() < *until
        && (!news || value["date"] == today.to_string())
    {
        return Ok(value.clone());
    }

    // arXiv's legacy API rate limit applies to retries and failed calls too.
    if !news
        && slot
            .last_request
            .is_some_and(|when| when.elapsed() < Duration::from_secs(3))
    {
        bail!("Please wait three seconds before requesting arXiv again.");
    }
    slot.last_request = Some(Instant::now());
    let (payload, lifetime) = download(source, today, cancel)?;
    check(cancel)?;
    let mut value = if news {
        stories(&payload, today)?
    } else {
        papers(std::str::from_utf8(&payload).context("Invalid UTF-8 in arXiv feed")?)?
    };
    // No announcements on weekends or some holidays. Keep the actual date
    // on the last successful edition instead of relabeling it as today's.
    if !news
        && value["items"].as_array().is_some_and(Vec::is_empty)
        && let Some((_, previous)) = &slot.value
        && previous["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    {
        value = previous.clone();
    }
    check(cancel)?;
    slot.value = Some((Instant::now() + lifetime, value.clone()));
    Ok(value)
}

fn download(source: Source, day: NaiveDate, cancel: &AtomicBool) -> Result<(Vec<u8>, Duration)> {
    let (url, accept, byte_limit) = match source {
        Source::HackerNews => {
            let start = day.and_time(chrono::NaiveTime::MIN).and_utc().timestamp();
            (
                format!(
                    "https://hn.algolia.com/api/v1/search?tags=story&numericFilters=created_at_i%3E%3D{start}&hitsPerPage=250"
                ),
                "application/json",
                3 * 1024 * 1024,
            )
        }
        Source::Arxiv => (RSS.to_owned(), "application/rss+xml", 12 * 1024 * 1024),
    };
    request(
        url,
        accept,
        byte_limit,
        matches!(source, Source::Arxiv),
        cancel,
    )
}

pub(super) fn request(
    url: String,
    accept: &str,
    byte_limit: u64,
    arxiv: bool,
    cancel: &AtomicBool,
) -> Result<(Vec<u8>, Duration)> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(TIMEOUT))
        .timeout_connect(Some(Duration::from_secs(3)))
        .timeout_resolve(Some(Duration::from_secs(3)))
        .build()
        .into();

    // shutdown interrupts a blocked socket read. DNS/connect are separately
    // time bounded. No detached thread or active request remains on return.
    thread::scope(|scope| {
        let interrupt = agent.clone();
        let (done, finished) = mpsc::channel::<()>();
        scope.spawn(move || {
            while matches!(
                finished.recv_timeout(POLL),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                if cancel.load(Ordering::Acquire) {
                    interrupt.shutdown();
                    break;
                }
            }
        });
        let result = (|| {
            check(cancel)?;
            let mut response = agent
                .get(&url)
                .header(
                    "User-Agent",
                    concat!("Looseleaf/", env!("CARGO_PKG_VERSION"), " reading list"),
                )
                .header("Accept", accept)
                .call()?;
            ensure!(
                response.status().is_success(),
                "Unexpected public feed status {}",
                response.status()
            );
            let lifetime = if arxiv {
                let seconds = |key: &str| response.headers().get(key)?.to_str().ok();
                let max_age: u64 = seconds("cache-control")
                    .and_then(|value| {
                        value
                            .split(',')
                            .find_map(|field| field.trim().strip_prefix("max-age=")?.parse().ok())
                    })
                    .unwrap_or(3600);
                let age = seconds("age").and_then(|n| n.parse().ok()).unwrap_or(0);
                Duration::from_secs(max_age.saturating_sub(age).clamp(3, 86400))
            } else {
                Duration::from_secs(300)
            };
            let bytes = response
                .body_mut()
                .with_config()
                .limit(byte_limit)
                .read_to_vec()?;
            Ok((bytes, lifetime))
        })();
        drop(done);
        check(cancel)?;
        result
    })
}

// Normalize line breaks and controls before the text reaches the node, plan
// and clipboard. Count Unicode characters, then budget actual JSON bytes.
pub(super) fn text(raw: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut gap = false;
    let mut n = 0;
    for c in raw.chars() {
        if c.is_whitespace()
            || c.is_control()
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            gap = !out.is_empty();
            continue;
        }
        if n + usize::from(gap) >= limit {
            if n == limit {
                out.pop();
            }
            out.push('…');
            break;
        }
        if gap {
            out.push(' ');
            n += 1;
            gap = false;
        }
        out.push(c);
        n += 1;
    }
    out
}

fn feed(
    day: NaiveDate,
    items: impl Iterator<Item = Value>,
    limit: usize,
    budget: usize,
) -> Result<Value> {
    let mut result = json!({"date":day.to_string(), "items":[]});
    let mut used = serde_json::to_vec(&result)?.len();
    let rows = result["items"].as_array_mut().unwrap();
    for row in items.take(limit) {
        used += serde_json::to_vec(&row)?.len() + usize::from(!rows.is_empty());
        if used > budget {
            break;
        }
        rows.push(row);
    }
    Ok(result)
}

// HN has no technology category. Use explicit topic words and technical
// publishers, with word boundaries so "AI" doesn't match "rail" or "aid".
fn technology(title: &str, host: &str) -> bool {
    const HOSTS: &str = "github.com github.io gitlab.com arxiv.org acm.org ieee.org kernel.org
        rust-lang.org mozilla.org developer.apple.com openai.com anthropic.com cloudflare.com
        huggingface.co deepmind.google claude.com";
    const TOPICS: &str = "software code coding programming compiler compilers debugger database
        databases postgres postgresql sqlite sql linux unix ai llm llms gpt chatgpt claude openai
        anthropic deepseek inference neural transformer robotics robots gpu gpus nvidia cpu cpus
        hardware electronics semiconductor chip chips risc computer computers computing algorithm
        algorithms javascript typescript python rust golang wasm webassembly git github internet
        http https dns browser browsers firefox chrome privacy cyberattack cybersecurity malware
        vulnerability encryption android iphone macos windows ios docker kubernetes server servers
        api apis startup startups openrouter";
    static WORDS: std::sync::LazyLock<HashSet<&str>> =
        std::sync::LazyLock::new(|| TOPICS.split_ascii_whitespace().collect());
    HOSTS
        .split_ascii_whitespace()
        .any(|h| host == h || host.strip_suffix(h).is_some_and(|p| p.ends_with('.')))
        || title
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|token| WORDS.contains(token))
        || title.contains("machine learning")
        || title.contains("open source")
        || title.contains("open-source")
}

fn stories(bytes: &[u8], day: NaiveDate) -> Result<Value> {
    let data: Value = serde_json::from_slice(bytes).context("Invalid Hacker News response")?;
    let hits = data["hits"]
        .as_array()
        .context("Missing Hacker News stories")?;
    let start = day.and_time(chrono::NaiveTime::MIN).and_utc().timestamp();
    let mut ranked = hits
        .iter()
        .filter_map(|hit| {
            let time = hit["created_at_i"].as_i64()?;
            let id = hit["objectID"].as_str()?;
            let points = u32::try_from(hit["points"].as_u64()?).ok()?;
            if !(start..start + 86400).contains(&time)
                || id.is_empty()
                || id.len() > 20
                || !id.bytes().all(|b| b.is_ascii_digit())
                || hit["_tags"]
                    .as_array()
                    .is_some_and(|tags| tags.iter().any(|tag| tag == "job" || tag == "comment"))
            {
                return None;
            }
            let raw = hit["url"].as_str()?;
            if raw.len() > 768 || raw.chars().any(char::is_control) {
                return None;
            }
            let url = Url::parse(raw).ok()?;
            let host = url.domain()?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.username().is_empty()
                || url.password().is_some()
                || host == "news.ycombinator.com"
                || url.as_str().len() > 768
            {
                return None;
            }
            let title = text(hit["title"].as_str()?, 180);
            let lower = title.to_ascii_lowercase();
            if lower.is_empty()
                || lower.starts_with("ask hn:")
                || lower.contains("is hiring")
                || lower.contains("we're hiring")
                || !technology(&lower, host)
            {
                return None;
            }
            Some((
                points,
                u32::try_from(hit["num_comments"].as_u64().unwrap_or(0)).ok()?,
                id,
                title,
                url,
            ))
        })
        .collect::<Vec<_>>();
    ranked.sort_by_key(|(points, comments, ..)| std::cmp::Reverse((*points, *comments)));
    let mut links = HashSet::new();
    let mut ids = HashSet::new();
    let items = ranked.into_iter().filter_map(|(points, comments, id, title, url)| {
        if !ids.insert(id) || !links.insert(url.clone()) {
            return None;
        }
        Some(json!({
            "title": title, "url": url.as_str(), "points": points, "comments": comments, "id": id,
        }))
    });
    feed(day, items, 25, STORY_BYTES)
}

fn field<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)?
        .text()
        .map(str::trim)
}

fn papers(xml: &str) -> Result<Value> {
    let doc = Document::parse_with_options(
        xml,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 160_000,
            ..Default::default()
        },
    )
    .context("Invalid arXiv RSS feed")?;
    let channel = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("channel"))
        .context("Missing arXiv RSS channel")?;
    let day = DateTime::parse_from_rfc2822(
        field(channel, "pubDate").context("Missing arXiv release date")?,
    )
    .context("Invalid arXiv release date")?
    .date_naive();
    let mut seen = HashSet::new();
    // RSS order is announcement order. Replacements aren't new papers.
    let entries = channel
        .children()
        .filter(|n| n.has_tag_name("item"))
        .filter_map(|item| {
            if !matches!(field(item, "announce_type"), Some("new" | "cross")) {
                return None;
            }
            let id = field(item, "link")?.strip_prefix("https://arxiv.org/abs/")?;
            if id.is_empty()
                || id.len() > 64
                || id.starts_with('.')
                || id.contains("..")
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b == b'.' || b == b'v')
            {
                return None;
            }
            let title = text(field(item, "title")?, 200);
            let authors = text(field(item, "creator")?, 120);
            let category = item
                .children()
                .filter(|n| n.has_tag_name("category"))
                .filter_map(|n| n.text())
                .find(|s| s.starts_with("cs."))?;
            let description = field(item, "description")?;
            let summary = text(
                description
                    .split_once("Abstract:")
                    .map_or(description, |(_, s)| s),
                256,
            );
            if title.is_empty() || summary.is_empty() || authors.is_empty() || !seen.insert(id) {
                return None;
            }
            Some(json!({
                "title": title, "url": format!("https://arxiv.org/abs/{id}"),
                "category": text(category, 24), "authors": authors, "summary": summary,
            }))
        });
    feed(day, entries, 64, PAPER_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()
    }

    fn parse_stories(hits: Vec<Value>) -> Value {
        stories(&serde_json::to_vec(&json!({"hits":hits})).unwrap(), day()).unwrap()
    }

    fn story(id: u32, points: u32, title: &str) -> Value {
        json!({"objectID":id.to_string(),"points":points,"title":title,"url":format!("https://example.org/story/{id}"),
            "created_at_i":day().and_time(chrono::NaiveTime::MIN).and_utc().timestamp(),"_tags":["story"]})
    }

    #[test]
    fn stories_are_external_technology_articles_ranked_within_one_utc_day() {
        let mut hits = vec![
            story(1, 17, "Rust on the desktop"),
            story(2, 301, "Guitar and railway history"),
            story(3, 55, "Database indexing"),
            story(4, 82, "Ask HN: Software?"),
            story(5, 81, "A software company is hiring"),
        ];
        for (i, (field, bad)) in [
            ("url", Value::Null),
            ("url", json!("https://news.ycombinator.com/item?id=2")),
            ("url", json!("javascript:alert('x')")),
            ("url", json!("https://user:password@example.org")),
            ("_tags", json!(["job"])),
            (
                "created_at_i",
                json!(hits[0]["created_at_i"].as_i64().unwrap() - 1),
            ),
            (
                "created_at_i",
                json!(hits[0]["created_at_i"].as_i64().unwrap() + 86400),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mut hit = story(10 + i as u32, 999, "Open source tools");
            hit[field] = bad;
            hits.push(hit);
        }
        hits.push(story(1, 1, "Duplicate Rust link"));
        let output = parse_stories(hits);
        let items = output["items"].as_array().unwrap();
        assert_eq!(output["date"], "2026-12-25");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["id"], "3");
        assert_eq!(items[1]["comments"], 0);
        assert!(stories(b"{}", day()).is_err());
        assert_eq!(parse_stories(vec![])["items"], json!([]));
    }

    fn rss(count: usize, description: &str) -> String {
        let mut xml = String::from(
            r#"<rss xmlns:arxiv="http://arxiv.org/schemas/atom" xmlns:dc="http://purl.org/dc/elements/1.1/"><channel>
            <pubDate>Fri, 25 Dec 2026 00:00:00 -0500</pubDate>"#,
        );
        for i in 0..count {
            xml.push_str(&format!(r#"<item><title>Title &amp; {i}</title><category>math.PR</category><category>cs.LG</category>
                <link>https://arxiv.org/abs/2612.{i:05}</link><dc:creator>Alice, Bob</dc:creator>
                <arxiv:announce_type>new</arxiv:announce_type><description>arXiv:2612.{i:05}v1 Announce Type: new
                Abstract: {description}</description></item>"#));
        }
        xml.push_str("</channel></rss>");
        xml
    }

    #[test]
    fn arxiv_uses_announcement_day_order_and_metadata_and_ignores_replacements() {
        let xml = rss(3, "Learn   a\nmodel.").replacen(">new<", ">replace<", 1);
        let output = papers(&xml).unwrap();
        assert_eq!(output["date"], "2026-12-25");
        assert_eq!(output["items"].as_array().unwrap().len(), 2);
        assert_eq!(
            output["items"][0],
            json!({"title":"Title & 1","authors":"Alice, Bob",
            "url":"https://arxiv.org/abs/2612.00001","category":"cs.LG","summary":"Learn a model."})
        );
        assert_eq!(
            papers(&xml.replace("arxiv.org/abs", "example.org/abs")).unwrap()["items"],
            json!([])
        );
        assert!(papers("<rss><channel/></rss>").is_err());
        assert!(
            papers("<!DOCTYPE rss [<!ENTITY x 'x'>]><rss><channel>&x;</channel></rss>").is_err()
        );
    }

    #[test]
    fn serialized_feeds_fit_together_even_with_multibyte_text_and_json_escapes() {
        let news = parse_stories(
            (0..80)
                .map(|i| story(i, i, &format!("Rust {}", "🦀".repeat(400))))
                .collect(),
        );
        let research = papers(&rss(120, &"漢字 &quot; 🦀 ".repeat(120))).unwrap();
        assert!(news["items"].as_array().unwrap().len() <= 25);
        assert!(research["items"].as_array().unwrap().len() > 5);
        assert!(serde_json::to_vec(&news).unwrap().len() <= STORY_BYTES);
        assert!(serde_json::to_vec(&research).unwrap().len() <= PAPER_BYTES);
        assert!(
            serde_json::to_vec(&json!({"news":news,"research":research,"minutes":45}))
                .unwrap()
                .len()
                < 65536
        );
    }

    #[test]
    fn cancelled_runs_send_no_request() {
        let cancel = AtomicBool::new(true);
        assert!(fetch(Source::HackerNews, &cancel).is_err());
        assert!(fetch(Source::Arxiv, &cancel).is_err());
    }

    #[test]
    #[ignore = "Requires internet access to Hacker News and arXiv"]
    fn live_public_feeds() {
        let cancel = AtomicBool::new(false);
        let stories = fetch(Source::HackerNews, &cancel).unwrap();
        let papers = fetch(Source::Arxiv, &cancel).unwrap();
        assert_eq!(stories["date"], Utc::now().date_naive().to_string());
        for feed in [&stories, &papers] {
            eprintln!(
                "{} · {} items · {} bytes",
                feed["date"],
                feed["items"].as_array().unwrap().len(),
                serde_json::to_vec(feed).unwrap().len()
            );
            for item in feed["items"].as_array().unwrap() {
                assert!(item.as_object().unwrap().values().all(|x| !x.is_null()));
            }
        }
        for story in stories["items"].as_array().unwrap() {
            assert!(
                story["id"]
                    .as_str()
                    .is_some_and(|s| s.bytes().all(|c| c.is_ascii_digit()))
            );
            assert!(story["points"].is_u64() && story["comments"].is_u64());
        }
        for paper in papers["items"].as_array().unwrap() {
            assert!(paper["authors"].is_string());
            assert!(
                paper["url"]
                    .as_str()
                    .unwrap()
                    .starts_with("https://arxiv.org/abs/")
            );
            assert!(paper["summary"].as_str().unwrap().chars().count() <= 256);
        }
        assert!(papers["items"].as_array().unwrap().len() >= 5);
        assert_eq!(fetch(Source::Arxiv, &cancel).unwrap(), papers);
    }
}
