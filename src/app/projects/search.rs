//! Explicit local search. Only identifiers and labels reach the UI. Never
//! cache transcripts, code, pin values or serialized graphs in the result list.
use super::*;
use std::path::Path;

#[derive(Clone)]
pub(super) struct Hit {
    pub label: String,
    pub detail: String,
    pub dest: Destination,
}

#[derive(Clone)]
pub(super) enum Destination {
    Workspace(PathBuf),
    Chat(PathBuf, ConversationId),
    Canvas(PathBuf, Uuid),
    Library,
}

pub(super) fn find(store: &Store, paths: &[PathBuf], query: &str) -> Vec<Hit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let matches = |s: &str| s.to_lowercase().contains(&query);
    let mut hits = Vec::new();
    for ws in paths {
        let name = persist::workspace_display_name(ws);
        if matches(&name) {
            hits.push(Hit {
                label: name.clone(),
                detail: "Workspace".into(),
                dest: Destination::Workspace(ws.clone()),
            });
        }
        for (canvas, path) in projects::inventory(store, ws).unwrap_or_default() {
            if hits.len() >= 100 {
                return hits;
            }
            let node = matching_node(&path, &matches);
            if matches(&canvas.name) || node.is_some() {
                hits.push(Hit {
                    label: canvas.name,
                    detail: format!(
                        "{name}  /  Canvas{}",
                        node.map_or(String::new(), |title| format!("  /  {title}"))
                    ),
                    dest: Destination::Canvas(ws.clone(), canvas.id),
                });
            }
        }
        for chat in store.list_conversations(ws).unwrap_or_default() {
            if hits.len() >= 100 {
                return hits;
            }
            if matches(&chat.name)
                || store
                    .open_conversation(ws, chat.id)
                    .is_ok_and(|c| c.entries.iter().any(|e| matches(&e.text)))
            {
                hits.push(Hit {
                    label: chat.name,
                    detail: format!("{name}  /  Chat"),
                    dest: Destination::Chat(ws.clone(), chat.id),
                });
            }
        }
    }
    for item in store.functions().unwrap_or_default() {
        if hits.len() >= 100 {
            break;
        }
        if [
            &item.name,
            &item.description,
            &item.info.tags,
            &item.info.folder,
        ]
        .into_iter()
        .any(|s| matches(s))
            || item
                .graph
                .nodes()
                .iter()
                .any(|node| matches(&node.title) || matches(&node.body))
        {
            hits.push(Hit {
                label: item.name,
                detail: format!("Function  /  {}  {}", item.info.folder, item.info.tags),
                dest: Destination::Library,
            });
        }
    }
    hits.truncate(100);
    hits
}

fn matching_node(path: &Path, matches: &impl Fn(&str) -> bool) -> Option<String> {
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    Graph::load_from_path(path)
        .ok()?
        .nodes()
        .iter()
        .find(|n| matches(&n.title) || matches(&n.body))
        .map(|n| n.title.chars().take(80).collect())
}

#[cfg(test)]
mod tests {
    use super::{CanvasBook, Store, TranscriptEntry, find};
    #[test]
    fn finds_other_projects_and_chat_content_without_returning_text() {
        let data = tempfile::tempdir().unwrap();
        let one = tempfile::tempdir().unwrap();
        let two = tempfile::tempdir().unwrap();
        let store = Store::open_at(data.path()).unwrap();
        let mut book = CanvasBook::open(&store, one.path()).unwrap();
        book.create_canvas("Reading list").unwrap();
        let chat = store.create_conversation(two.path(), "Notes").unwrap();
        store
            .append_turn(
                two.path(),
                chat.id,
                &[TranscriptEntry::user("private reading details")],
            )
            .unwrap();
        let hits = find(&store, &[one.path().into(), two.path().into()], "READING");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[1].label, "Notes");
        assert!(!hits[1].detail.contains("private"));
    }
}
