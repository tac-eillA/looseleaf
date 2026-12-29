//! Two public feeds are available to the daily reader. The app resolves
//! these specific source pins before invoking the ordinary offline Lua worker.
//! Nothing in a graph can supply the host, request path, or HTTP parameters.
mod feeds;

use crate::graph::{Blueprint, Graph, Node};
use crate::store::NodeTemplate;
use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

type Inputs = BTreeMap<String, String>;
const NEWS: &str = "@today/hacker-news";
const PAPERS: &str = "@today/arxiv-cs";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    HackerNews,
    Arxiv,
}

impl Source {
    /// A wired input always wins. Upstream data and ordinary strings cannot
    /// silently turn into network requests.
    pub(crate) fn for_node(graph: &Graph, node: &Node) -> Option<Self> {
        let source = match node.input_values.get("feed")?.as_str() {
            NEWS => Self::HackerNews,
            PAPERS => Self::Arxiv,
            _ => return None,
        };
        if node.blueprint.as_ref()?.inputs != ["feed"]
            || graph
                .edges()
                .iter()
                .any(|e| e.to == node.id && e.input.as_deref() == Some("feed"))
        {
            return None;
        }
        Some(source)
    }

    pub(crate) fn fetch(self, cancel: &AtomicBool) -> Result<Value> {
        feeds::fetch(self, cancel)
    }
}

pub(crate) fn needs_feeds(graph: &Graph) -> bool {
    graph
        .nodes()
        .iter()
        .any(|node| Source::for_node(graph, node).is_some())
}

pub(crate) fn templates() -> [(NodeTemplate, Inputs); 3] {
    fn template(
        title: &str,
        body: &str,
        inputs: &[&str],
        outputs: &[&str],
        code: &str,
    ) -> NodeTemplate {
        NodeTemplate {
            title: title.into(),
            description: body.into(),
            blueprint: Blueprint {
                inputs: inputs.iter().map(|s| s.to_string()).collect(),
                outputs: outputs.iter().map(|s| s.to_string()).collect(),
                code: code.trim().into(),
            },
        }
    }
    [
        (
            template(
                "Hacker News",
                "Rank today’s tech stories by points and keep the top five.",
                &["feed"],
                &["news"],
                include_str!("reading/news.lua"),
            ),
            Inputs::from([("feed".into(), NEWS.into())]),
        ),
        (
            template(
                "arXiv papers",
                "Collect the latest computer science papers and abstracts.",
                &["feed"],
                &["research"],
                include_str!("reading/papers.lua"),
            ),
            Inputs::from([("feed".into(), PAPERS.into())]),
        ),
        (
            template(
                "Daily reading plan",
                "Match five papers to the news and split your reading time.",
                &["news", "research", "minutes"],
                &["stories", "papers", "schedule"],
                include_str!("reading/plan.lua"),
            ),
            Inputs::from([("minutes".into(), "60".into())]),
        ),
    ]
}

#[derive(Debug, Deserialize)]
pub(crate) struct Story {
    pub title: String,
    pub url: String,
    pub id: String,
    pub points: u32,
    pub comments: u32,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Paper {
    pub title: String,
    pub url: String,
    pub category: String,
    pub authors: String,
    pub summary: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Slot {
    pub minutes: u32,
    pub task: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Schedule {
    pub day: String,
    pub edition: String,
    pub minutes: u32,
    pub slots: Vec<Slot>,
}

#[derive(Debug)]
pub(crate) struct Plan {
    pub stories: Vec<Story>,
    pub papers: Vec<Paper>,
    pub schedule: Schedule,
}

fn web_link(raw: &str, paper: bool) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    matches!(url.scheme(), "https" | "http")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && !raw.chars().any(char::is_control)
        && (!paper || (url.host_str() == Some("arxiv.org") && url.path().starts_with("/abs/")))
}

impl Plan {
    /// Results are editable Lua output. Validate the schedule and links
    /// independently even though the built-in source nodes check their inputs.
    pub(crate) fn from_outputs(out: &BTreeMap<String, Value>) -> Option<Self> {
        let stories = Vec::<Story>::deserialize(out.get("stories")?).ok()?;
        let papers = Vec::<Paper>::deserialize(out.get("papers")?).ok()?;
        let schedule = Schedule::deserialize(out.get("schedule")?).ok()?;
        if stories.len() > 5
            || !(1..=5).contains(&papers.len())
            || papers.len() != schedule.slots.len()
            || schedule
                .slots
                .iter()
                .any(|s| s.minutes == 0 || s.task.trim().is_empty())
            || schedule
                .slots
                .iter()
                .map(|s| u64::from(s.minutes))
                .sum::<u64>()
                != u64::from(schedule.minutes)
            || papers
                .iter()
                .any(|p| p.title.trim().is_empty() || !web_link(&p.url, true))
            || stories.iter().any(|s| {
                s.title.trim().is_empty()
                    || !web_link(&s.url, false)
                    || s.id.is_empty()
                    || !s.id.bytes().all(|c| c.is_ascii_digit())
            })
        {
            return None;
        }
        Some(Self {
            stories,
            papers,
            schedule,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{NodeEdit, NodeKind};

    #[test]
    fn only_exact_unwired_feed_literals_enable_fetch() {
        let mut graph = Graph::new();
        let (news, values) = templates().into_iter().next().unwrap();
        let news_id = graph
            .add_node(NodeKind::Function, "Feed", "", 0., 0.)
            .unwrap();
        graph
            .edit_node(
                news_id,
                NodeEdit {
                    blueprint: Some(Some(news.blueprint.clone())),
                    input_values: Some(values.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(needs_feeds(&graph));
        for text in [
            "https://example.org/feed",
            "@today/hacker-news?x",
            "\"@today/hacker-news\"",
        ] {
            graph
                .edit_node(
                    news_id,
                    NodeEdit {
                        input_values: Some(BTreeMap::from([("feed".into(), text.into())])),
                        ..Default::default()
                    },
                )
                .unwrap();
            assert!(!needs_feeds(&graph));
        }
        graph
            .edit_node(
                news_id,
                NodeEdit {
                    input_values: Some(values),
                    ..Default::default()
                },
            )
            .unwrap();
        let from = graph
            .add_node(NodeKind::Function, "Local", "", 0., 0.)
            .unwrap();
        graph
            .edit_node(
                from,
                NodeEdit {
                    blueprint: Some(Some(news.blueprint)),
                    ..Default::default()
                },
            )
            .unwrap();
        graph
            .connect_ports(from, Some("news".into()), news_id, Some("feed".into()))
            .unwrap();
        assert!(!needs_feeds(&graph));
    }

    #[test]
    fn result_links_only_open_web_pages_and_paper_links_stay_on_arxiv() {
        assert!(web_link("https://arxiv.org/abs/2612.12345", true));
        assert!(web_link("https://example.org/articles/1", false));
        for url in [
            "file:///tmp/file",
            "data:text/plain,abc",
            "javascript:alert(1)",
            "https://name@example.org/",
        ] {
            assert!(!web_link(url, false));
        }
        assert!(!web_link(
            "https://arxiv.org.example.org/abs/2612.12345",
            true
        ));
        assert!(!web_link("https://arxiv.org/help", true));
    }
}
