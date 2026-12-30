//! Public feeds and opt-in literal topic searches are resolved before the
//! offline Lua worker runs. The app fixes all hosts and request paths.
mod feeds;

use crate::NodeTemplate;
use crate::graph::{Blueprint, Graph, Node};
use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

type Inputs = BTreeMap<String, String>;
const NEWS: &str = "@today/hacker-news";
const PAPERS: &str = "@today/arxiv-cs";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    HackerNews,
    Arxiv,
}

impl Source {
    /// A wired input always wins. Upstream data and ordinary strings cannot
    /// silently turn into network requests.
    pub fn for_node(graph: &Graph, node: &Node) -> Option<Self> {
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

pub fn needs_feeds(graph: &Graph) -> bool {
    graph
        .nodes()
        .iter()
        .any(|node| Source::for_node(graph, node).is_some() || live_topic(graph, node).is_some())
}

pub fn templates() -> [(NodeTemplate, Inputs); 3] {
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
pub struct Story {
    pub title: String,
    pub url: String,
    pub id: String,
    pub points: u32,
    pub comments: u32,
}

#[derive(Debug, Deserialize)]
pub struct Paper {
    pub title: String,
    pub url: String,
    pub category: String,
    pub authors: String,
    pub summary: String,
}

#[derive(Debug, Deserialize)]
pub struct Slot {
    pub minutes: u32,
    pub task: String,
}

#[derive(Debug, Deserialize)]
pub struct Schedule {
    pub day: String,
    pub edition: String,
    pub minutes: u32,
    pub slots: Vec<Slot>,
}

#[derive(Debug)]
pub struct Plan {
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
    pub fn from_outputs(out: &BTreeMap<String, Value>) -> Option<Self> {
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

pub mod placement;
mod search;
pub mod starter;
pub use search::live_topic;
pub(crate) use search::research;

#[derive(Debug, Deserialize)]
pub struct BriefSection {
    pub heading: String,
    pub text: String,
    pub reference: usize,
}
#[derive(Debug, Deserialize)]
pub struct Citation {
    pub title: String,
    pub url: String,
}
#[derive(Debug, Deserialize)]
pub struct Brief {
    pub topic: String,
    pub level: String,
    pub minutes: u32,
    pub status: String,
    pub sections: Vec<BriefSection>,
    #[serde(skip)]
    pub citations: Vec<Citation>,
    #[serde(skip)]
    pub questions: Vec<String>,
}

impl Brief {
    pub fn from_outputs(out: &BTreeMap<String, Value>) -> Option<Self> {
        let mut brief = Self::deserialize(out.get("brief")?).ok()?;
        brief.citations = Vec::deserialize(out.get("citations")?).ok()?;
        brief.questions = Vec::deserialize(out.get("questions")?).ok()?;
        if brief.topic.trim().is_empty()
            || !(1..=60).contains(&brief.minutes)
            || !(1..=15).contains(&brief.citations.len())
            || !(1..=15).contains(&brief.sections.len())
            || brief.questions.len() > 5
            || brief
                .sections
                .iter()
                .any(|s| !(1..=brief.citations.len()).contains(&s.reference))
            || brief
                .citations
                .iter()
                .any(|c| c.title.trim().is_empty() || !web_link(&c.url, false))
        {
            return None;
        }
        Some(brief)
    }

    pub fn text(&self) -> String {
        use std::fmt::Write;
        let mut text = format!(
            "{}\n{} · {} min · {}\n",
            self.topic, self.level, self.minutes, self.status
        );
        for s in &self.sections {
            let _ = writeln!(text, "\n{} [{}]\n{}", s.heading, s.reference, s.text);
        }
        text.push_str("\nCheck your understanding\n");
        for q in &self.questions {
            let _ = writeln!(text, "• {q}");
        }
        text.push_str("\nSources\n");
        for (i, c) in self.citations.iter().enumerate() {
            let _ = writeln!(text, "[{}] {}\n{}", i + 1, c.title, c.url);
        }
        text
    }
}
