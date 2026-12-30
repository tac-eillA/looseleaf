//! Only the original topic template, with literal, unwired fields, can search.
//! Graph values never choose a host, path, or other request parameters.
use super::{feeds, starter};
use crate::graph::{Graph, Node};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use url::Url;

static TOPIC: LazyLock<starter::Seed> = LazyLock::new(starter::topic);

pub fn live_topic<'a>(graph: &Graph, node: &'a Node) -> Option<&'a str> {
    if node.input_values.get("mode")? != "live"
        || node.blueprint.as_ref()? != &TOPIC.0.blueprint
        || graph
            .edges()
            .iter()
            .any(|e| e.to == node.id && e.input.is_some())
    {
        return None;
    }
    let topic = node.input_values.get("topic")?.trim();
    (!topic.is_empty() && !topic.contains("${") && !topic.chars().any(char::is_control))
        .then_some(topic)
}

#[derive(Clone, Copy)]
enum Provider {
    Wikipedia,
    Crossref,
    DataCite,
}
impl Provider {
    fn url(self, topic: &str) -> Result<Url> {
        let (base, key) = match self {
            Self::Wikipedia => (
                "https://en.wikipedia.org/w/api.php?action=query&format=json&formatversion=2&generator=search&gsrlimit=5&prop=extracts&exintro=1&explaintext=1&exchars=480&exlimit=5",
                "gsrsearch",
            ),
            Self::Crossref => (
                "https://api.crossref.org/works?rows=12&filter=type:journal-article,has-abstract:true&select=DOI,title,abstract,published",
                "query.title",
            ),
            Self::DataCite => (
                "https://api.datacite.org/dois?resource-type-id=dataset&page%5Bsize%5D=12",
                "query",
            ),
        };
        let mut url = Url::parse(base)?;
        url.query_pairs_mut().append_pair(key, topic);
        Ok(url)
    }

    fn parse(self, root: &Value) -> Vec<Value> {
        let (path, kind) = match self {
            Self::Wikipedia => ("/query/pages", "article"),
            Self::Crossref => ("/message/items", "paper"),
            Self::DataCite => ("/data", "dataset"),
        };
        let Some(rows) = root.pointer(path).and_then(Value::as_array) else {
            return vec![];
        };
        let mut results = Vec::new();
        for row in rows.iter().take(12) {
            let (title, summary, url, year) = match self {
                Self::Wikipedia => {
                    let Some(id) = row["pageid"].as_u64() else {
                        continue;
                    };
                    (
                        &row["title"],
                        &row["extract"],
                        format!("https://en.wikipedia.org/?curid={id}"),
                        None,
                    )
                }
                Self::Crossref => (
                    &row["title"][0],
                    &row["abstract"],
                    format!(
                        "https://doi.org/{}",
                        row["DOI"].as_str().unwrap_or_default()
                    ),
                    row["published"]["date-parts"][0][0].as_u64(),
                ),
                Self::DataCite => {
                    let a = &row["attributes"];
                    (
                        &a["titles"][0]["title"],
                        &a["descriptions"][0]["description"],
                        format!("https://doi.org/{}", row["id"].as_str().unwrap_or_default()),
                        a["publicationYear"].as_u64(),
                    )
                }
            };
            let mut title = clean(title, 150);
            if title.is_empty() || url.len() > 380 || url == "https://doi.org/" {
                continue;
            }
            if let Some(year) = year {
                title.push_str(&format!(" ({year})"))
            }
            let rank = row["index"].as_u64().unwrap_or(results.len() as u64 + 1);
            results.push(json!({"title":title,"kind":kind,"summary":clean(summary,440),"url":url,"rank":rank}));
        }
        results
    }

    fn query(self, topic: &str, cancel: &AtomicBool) -> Result<Vec<Value>> {
        let keywords = terms(topic);
        let query = if keywords.is_empty() {
            topic.to_owned()
        } else if matches!(self, Self::DataCite) {
            format!("titles.title:({})", keywords.join(" AND "))
        } else {
            keywords.join(" ")
        };
        let (bytes, _) = feeds::request(
            self.url(&query)?.into(),
            "application/json",
            2 * 1024 * 1024,
            false,
            cancel,
        )?;
        let mut rows = self.parse(&serde_json::from_slice(&bytes)?);
        rows.sort_by_key(|row| row["rank"].as_u64());
        rows.retain(|row| {
            let title = row["title"].as_str().unwrap_or_default().to_lowercase();
            let summary = row["summary"].as_str().unwrap_or_default().to_lowercase();
            let hits = keywords
                .iter()
                .filter(|term| {
                    let word = if term.len() > 4 {
                        term.trim_end_matches('s')
                    } else {
                        term.as_str()
                    };
                    title.contains(word) || summary.contains(word)
                })
                .count();
            !summary.is_empty() && hits >= keywords.len().div_ceil(2)
        });
        rows.truncate(5);
        for (i, row) in rows.iter_mut().enumerate() {
            row["rank"] = json!(i + 1);
        }
        Ok(rows)
    }
}

fn terms(topic: &str) -> Vec<String> {
    topic
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            !matches!(
                *w,
                "" | "how"
                    | "do"
                    | "does"
                    | "what"
                    | "why"
                    | "is"
                    | "are"
                    | "the"
                    | "a"
                    | "an"
                    | "of"
                    | "work"
                    | "works"
                    | "and"
                    | "to"
                    | "in"
                    | "for"
                    | "about"
            )
        })
        .map(str::to_owned)
        .collect()
}

fn clean(value: &Value, max: usize) -> String {
    let mut tag = false;
    let stripped: String = value
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|&c| match c {
            '<' => {
                tag = true;
                false
            }
            '>' => {
                tag = false;
                false
            }
            _ => !tag,
        })
        .collect();
    feeds::text(&stripped, max)
}

pub(crate) fn research(topic: &str, cancel: &AtomicBool) -> Result<Value> {
    ensure!(
        topic.len() <= 200,
        "Shorten your topic to 200 bytes or less."
    );
    let mut items = vec![];
    let mut missing = vec![];
    std::thread::scope(|scope| {
        let tasks = [
            ("Wikipedia", Provider::Wikipedia),
            ("Crossref", Provider::Crossref),
            ("DataCite", Provider::DataCite),
        ]
        .map(|(name, p)| (name, scope.spawn(move || p.query(topic, cancel))));
        for (name, task) in tasks {
            match task.join() {
                Ok(Ok(rows)) if !rows.is_empty() => items.extend(rows),
                _ => missing.push(name),
            }
        }
    });
    ensure!(!cancel.load(Ordering::Acquire), "Search cancelled.");
    ensure!(
        !items.is_empty(),
        "No sources returned. Check your connection or try shorter keywords."
    );
    let mut status = "Live source excerpts".to_owned();
    if !missing.is_empty() {
        status.push_str(&format!(" · No results from {}", missing.join(", ")))
    }
    for item in &mut items {
        item["topic"] = json!(topic);
        item["status"] = json!(status);
    }
    Ok(json!({"items":items}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{NodeEdit, NodeKind};
    #[test]
    fn search_requires_original_literal_fields() {
        let mut g = Graph::new();
        let id = g.add_node(NodeKind::Function, "Topic", "", 0., 0.).unwrap();
        let (node, mut fields) = starter::topic();
        for (mode, topic, enabled) in [
            ("sample", "solar", false),
            ("live", "${secret}", false),
            ("live", "solar & wind", true),
        ] {
            fields.insert("mode".into(), mode.into());
            fields.insert("topic".into(), topic.into());
            g.edit_node(
                id,
                NodeEdit {
                    blueprint: Some(Some(node.blueprint.clone())),
                    input_values: Some(fields.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(live_topic(&g, g.node(id).unwrap()).is_some(), enabled);
        }
        let from = g.add_node(NodeKind::Function, "From", "", 0., 0.).unwrap();
        g.edit_node(
            from,
            NodeEdit {
                blueprint: Some(Some(node.blueprint)),
                ..Default::default()
            },
        )
        .unwrap();
        g.connect_ports(from, Some("collection".into()), id, Some("topic".into()))
            .unwrap();
        assert!(live_topic(&g, g.node(id).unwrap()).is_none());
    }
    #[test]
    fn providers_encode_queries_and_extract_metadata() {
        assert_eq!(terms("How do solar panels work?"), ["solar", "panels"]);
        for p in [Provider::Wikipedia, Provider::Crossref, Provider::DataCite] {
            let u = p.url("a&limit=9#b").unwrap();
            assert!(u.query_pairs().any(|(_, v)| v == "a&limit=9#b"));
            assert!(u.fragment().is_none());
        }
        let wiki = Provider::Wikipedia.parse(
            &json!({"query":{"pages":[{"pageid":42,"title":"Light","extract":"Light travels."}]}}),
        );
        assert_eq!(wiki[0]["url"], "https://en.wikipedia.org/?curid=42");
        let papers=Provider::Crossref.parse(&json!({"message":{"items":[{"title":["Waves"],"DOI":"10.1/x","abstract":"<p>Measured</p>"}]}}));
        assert_eq!(papers[0]["summary"], "Measured");
        let data=Provider::DataCite.parse(&json!({"data":[{"id":"10.2/y","attributes":{"titles":[{"title":"Records"}],"publicationYear":2024}}]}));
        assert_eq!(data[0]["title"], "Records (2024)");
    }
    #[test]
    #[ignore = "Requires public search endpoints"]
    fn live_research() {
        let results = research("solar panels", &AtomicBool::new(false)).unwrap();
        for kind in ["article", "paper", "dataset"] {
            assert!(
                results["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["kind"] == kind),
                "{}",
                results["items"][0]["status"]
            );
        }
    }
}
