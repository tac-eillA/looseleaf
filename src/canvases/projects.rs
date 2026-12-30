//! Workspace-only settings and recovery points. Graphs never contain resolved
//! profile values, device paths or credentials. Loading a backup is read-only.
use super::*;
use anyhow::ensure;
use serde_json::value::RawValue;
use std::collections::BTreeMap;

const SETTINGS: &str = "project.json";
const MAX_SETTINGS: usize = 256 * 1024;
const MAX_ARCHIVE: usize = 256 * 1024 * 1024;
const HISTORY: &str = "revisions";

pub type Variables = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSettings {
    pub active: String,
    pub profiles: BTreeMap<String, Variables>,
    pub rolling: bool,
    pub sync_folder: Option<PathBuf>,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            active: "Default".into(),
            profiles: BTreeMap::from([("Default".into(), Variables::new())]),
            rolling: false,
            sync_folder: None,
        }
    }
}

impl ProjectSettings {
    pub fn variables(&self) -> Variables {
        self.profiles.get(&self.active).cloned().unwrap_or_default()
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.profiles.contains_key(&self.active) && self.profiles.len() <= 32,
            "Choose an active profile and keep at most 32 profiles."
        );
        for (name, vars) in &self.profiles {
            validate_stored_name("profile", name, 48)?;
            ensure!(vars.len() <= 128, "Keep up to 128 variables per profile.");
            for (key, value) in vars {
                ensure!(
                    !key.is_empty()
                        && key.len() <= 64
                        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                    "Use 1–64 letters, digits or underscores for variable names."
                );
                ensure!(
                    value.len() <= 8192 && !value.contains(['\r', '\n', '\0']),
                    "Use single-line values up to 8 KiB."
                );
            }
        }
        ensure!(
            self.sync_folder.as_ref().is_none_or(|p| p.is_absolute()),
            "Choose an absolute sync folder."
        );
        Ok(())
    }

    fn read(root: &Path) -> Result<Self> {
        let Some(bytes) =
            read_regular_if_exists_limited(&root.join(SETTINGS), "project settings", MAX_SETTINGS)?
        else {
            return Ok(Self::default());
        };
        let settings: Self = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow!("Invalid project settings. The file was left untouched."))?;
        settings.validate()?;
        Ok(settings)
    }
}

impl CanvasBook {
    pub fn project_settings(&self) -> Result<ProjectSettings> {
        ProjectSettings::read(self.book_path.parent().unwrap())
    }

    pub fn save_project_settings(
        &self,
        expected: &ProjectSettings,
        next: &ProjectSettings,
    ) -> Result<()> {
        next.validate()?;
        let bytes = serde_json::to_vec_pretty(next)?;
        ensure!(
            bytes.len() <= MAX_SETTINGS,
            "Project settings exceed 256 KiB."
        );
        let _lock = self.lock_for_update()?;
        ensure!(
            &self.project_settings()? == expected,
            "Project settings changed elsewhere. Reopen this workspace before editing."
        );
        disk::atomic_write(&self.book_path.with_file_name(SETTINGS), &bytes)?;
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Revision {
    path: PathBuf,
    pub canvas: Uuid,
    pub time_ms: i64,
    pub automatic: bool,
    pub bytes: u64,
}

impl Revision {
    fn parse(entry: fs::DirEntry) -> Option<Self> {
        if !entry.file_type().ok()?.is_file() {
            return None;
        }
        let filename = entry.file_name().into_string().ok()?;
        let mut parts = filename.strip_suffix(".json")?.split('.');
        let time_ms = parts.next()?.parse().ok()?;
        let canvas = parts.next()?.parse().ok()?;
        let automatic = match parts.next()? {
            "auto" => true,
            "snapshot" => false,
            _ => return None,
        };
        parts.next()?.parse::<Uuid>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            path: entry.path(),
            canvas,
            time_ms,
            automatic,
            bytes: entry.metadata().ok()?.len(),
        })
    }

    pub fn read(&self) -> Result<Graph> {
        require_real_dir(self.path.parent().unwrap(), "recovery folder")?;
        let data = read_regular_if_exists_limited(&self.path, "revision", MAX_GRAPH_FILE_BYTES)?
            .context("This revision was removed.")?;
        Graph::from_json(std::str::from_utf8(&data)?)
    }

    pub fn delete(&self) -> Result<()> {
        let dir = self.path.parent().unwrap();
        require_real_dir(dir, "recovery folder")?;
        let _lock = lock_file_exclusive(&dir.parent().unwrap().join(BOOK_LOCK_FILE))?;
        fs::remove_file(&self.path)?;
        disk::sync_dir(dir)?;
        Ok(())
    }
}

fn list(root: &Path) -> Result<Vec<Revision>> {
    let dir = root.join(HISTORY);
    if !require_real_dir_if_exists(&dir, "recovery folder")? {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(dir)? {
        if let Some(item) = Revision::parse(entry?) {
            items.push(item);
        }
    }
    items.sort_by_key(|r| std::cmp::Reverse(r.time_ms));
    Ok(items)
}

/// This works even when the live canvas or the book metadata is unreadable.
pub fn revisions(store: &Store, workspace: &Path) -> Result<Vec<Revision>> {
    let path = store.graph_path(workspace)?;
    list(path.parent().unwrap())
}

fn record(root: &Path, canvas: Uuid, bytes: &[u8], automatic: bool) -> Result<()> {
    let dir = root.join(HISTORY);
    disk::ensure_private_dir(&dir)?;
    let items = list(root)?;
    if !automatic {
        ensure!(
            items.iter().filter(|i| !i.automatic).count() < 32,
            "Remove a snapshot before saving another. This workspace already has 32."
        );
    }
    let kind = if automatic { "auto" } else { "snapshot" };
    let file = format!(
        "{}.{canvas}.{kind}.{}.json",
        chrono::Utc::now().timestamp_millis(),
        Uuid::new_v4()
    );
    disk::atomic_write(&dir.join(file), bytes)?;
    if automatic {
        let mut size = bytes.len() as u64;
        for (index, older) in items.into_iter().filter(|item| item.automatic).enumerate() {
            size = size.saturating_add(older.bytes);
            if index >= 9 || size > MAX_ARCHIVE as u64 {
                fs::remove_file(older.path)?;
            }
        }
    }
    Ok(())
}

impl CanvasGraph {
    // Called under the book lock, after exact-byte verification. Failed
    // secondary copies must never invalidate a committed primary save.
    pub(super) fn record_recovery(&self, bytes: &[u8]) -> Result<()> {
        let root = self.book_path.parent().unwrap();
        if ProjectSettings::read(root)?.rolling {
            record(root, self.canvas_id, bytes, true)?;
        }
        Ok(())
    }
}

impl CanvasBook {
    pub fn snapshot(&self, graph: &Graph) -> Result<()> {
        let json = graph.to_json()?;
        let _lock = self.lock_for_update()?;
        record(
            self.book_path.parent().unwrap(),
            self.active_id,
            json.as_bytes(),
            false,
        )
    }
}

/// A transfer contains only graphs, names, and embedded attachments. Keep
/// execution grants, private profiles, conversations and agent state local.
#[derive(Clone, Debug)]
pub struct Transfer(pub Vec<(String, Graph)>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive<'a> {
    #[serde(alias = "aero_project")]
    looseleaf_project: u32,
    #[serde(borrow)]
    canvases: Vec<Sheet<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheet<'a> {
    name: String,
    #[serde(borrow)]
    graph: &'a RawValue,
}

impl Transfer {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = read_regular_if_exists_limited(path, "project backup", MAX_ARCHIVE)?
            .context("Missing backup.")?;
        let doc: Archive = serde_json::from_slice(&raw).context("Invalid project backup")?;
        ensure!(
            doc.looseleaf_project == 1 && (1..=MAX_BOOK_CANVASES).contains(&doc.canvases.len()),
            "Unsupported project backup."
        );
        let mut sheets = Vec::new();
        for sheet in doc.canvases {
            validate_stored_name("canvas", &sheet.name, MAX_CANVAS_NAME_CHARS)?;
            sheets.push((sheet.name, Graph::from_json(sheet.graph.get())?));
        }
        Ok(Self(sheets))
    }
}

impl CanvasBook {
    /// Export a consistent book under the same lock used by graph commits.
    /// The frontmost editor can have fresher changes than its disk slot.
    pub fn export_project(&self, current: &Graph, destination: &Path) -> Result<()> {
        let mut output = br#"{"looseleaf_project":1,"canvases":["#.to_vec();
        {
            let _lock = self.lock_for_update()?;
            for canvas in &self.canvases {
                let graph = if canvas.id == self.active_id {
                    current.to_json()?
                } else {
                    let path = self.canvas_path(canvas.id)?;
                    let data = read_regular_if_exists_limited(
                        &path,
                        "canvas graph",
                        MAX_GRAPH_FILE_BYTES,
                    )?;
                    match data {
                        Some(bytes) => Graph::from_json(std::str::from_utf8(&bytes)?)?.to_json()?,
                        None if path == self.legacy_path => Graph::starter().to_json()?,
                        _ => bail!("A saved canvas is missing."),
                    }
                };
                output.extend_from_slice(br#"{"name":"#);
                serde_json::to_writer(&mut output, &canvas.name)?;
                output.extend_from_slice(br#","graph":"#);
                ensure!(
                    output.len() + graph.len() + 3 <= MAX_ARCHIVE,
                    "Backup exceeds 256 MiB. Save individual canvases with Save As."
                );
                output.extend_from_slice(graph.as_bytes());
                output.extend_from_slice(b"},");
            }
        }
        output.pop();
        output.extend_from_slice(b"]}");
        require_regular_if_exists(destination, "backup")?;
        disk::atomic_write(destination, &output)?;
        Ok(())
    }

    /// Publish all new graph slots in one metadata commit. On failure an
    /// existing canvas is never a rollback target.
    pub fn import_project(&mut self, transfer: &Transfer) -> Result<CanvasCreateReport> {
        ensure!(
            !transfer.0.is_empty() && self.canvases.len() + transfer.0.len() <= MAX_BOOK_CANVASES,
            "Too many canvases for this workspace."
        );
        let _lock = self.lock_for_update()?;
        ensure_canvases_dir(&self.canvases_dir)?;
        let mut next = self.canvases.clone();
        let mut created = Vec::new();
        let mut warnings = Vec::new();
        let mut revisions = Vec::new();
        let result = (|| -> Result<Vec<u8>> {
            for (name, graph) in &transfer.0 {
                validate_stored_name("canvas", name, MAX_CANVAS_NAME_CHARS)?;
                let mut label = name.clone();
                let mut number = 1;
                while next.iter().any(|c| same_name(&label, &c.name)) {
                    label = format!("{} ({number})", name.chars().take(70).collect::<String>());
                    number += 1;
                }
                let id = self.fresh_canvas_id()?;
                let path = self.path_for_id(id);
                ensure_new_file_absent(&path)?;
                let json = graph.to_json()?;
                match disk::atomic_write(&path, json.as_bytes()) {
                    Ok(()) => {}
                    Err(err) if err.committed() => push_warning(&mut warnings, err.to_string()),
                    Err(err) => return Err(err.into()),
                }
                created.push(path);
                revisions.push((id, GraphRevision::from_bytes(json.as_bytes())));
                next.push(Canvas { id, name: label });
            }
            let bytes = encode_book(&self.to_file_with(&next, self.active_id, &self.actions))?;
            match write_book_bytes(&self.book_path, &bytes) {
                Ok(()) => {}
                Err(err) if err.committed() => push_warning(&mut warnings, err.to_string()),
                Err(err) => return Err(err.into()),
            }
            Ok(bytes)
        })();
        self.snapshot = result.inspect_err(|_| rollback_created_graphs(&created))?;
        for (id, revision) in revisions {
            self.record_revision(id, revision);
        }
        let canvas = next[self.canvases.len()].clone();
        self.canvases = next;
        Ok(CanvasCreateReport {
            canvas,
            durability_warning: joined_warning(warnings),
        })
    }
}

/// Read the saved inventory without opening, repairing or selecting a book.
pub fn inventory(store: &Store, workspace: &Path) -> Result<Vec<(Canvas, PathBuf)>> {
    let legacy = store.graph_path(workspace)?;
    let root = legacy.parent().unwrap();
    let metadata = root.join(BOOK_FILE);
    let Some(raw) = read_regular_if_exists(&metadata, "canvas metadata")? else {
        return Ok(Vec::new());
    };
    let dir = root.join(CANVASES_DIR);
    require_real_dir_if_exists(&dir, "canvas storage directory")?;
    let book = CanvasBook::from_file(
        store.root().to_owned(),
        legacy,
        metadata,
        dir,
        serde_json::from_slice(&raw)?,
    )?;
    Ok(book
        .canvases
        .iter()
        .map(|c| (c.clone(), book.path_for_id(c.id)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (tempfile::TempDir, tempfile::TempDir, Store, CanvasBook) {
        let data = tempfile::tempdir().unwrap();
        let ws = tempfile::tempdir().unwrap();
        let store = Store::open_at(data.path()).unwrap();
        let book = CanvasBook::open(&store, ws.path()).unwrap();
        (data, ws, store, book)
    }

    #[test]
    fn settings_are_private_validated_and_stale_writers_cannot_replace_them() {
        let (_data, _ws, _store, book) = setup();
        let initial = book.project_settings().unwrap();
        let mut next = initial.clone();
        next.profiles
            .get_mut("Default")
            .unwrap()
            .insert("days".into(), "7".into());
        book.save_project_settings(&initial, &next).unwrap();
        assert!(book.save_project_settings(&initial, &initial).is_err());
        assert_eq!(book.project_settings().unwrap(), next);
        let mut wrong = next.clone();
        wrong.active = "missing".into();
        assert!(book.save_project_settings(&next, &wrong).is_err());
        fs::write(book.book_path.with_file_name(SETTINGS), "{").unwrap();
        assert!(book.save_project_settings(&next, &initial).is_err());
    }

    #[test]
    fn history_is_optional_bounded_and_recoverable_even_from_broken_book() {
        let (_data, ws, store, book) = setup();
        let handle = book.graph_handle(book.active_id()).unwrap();
        let starter = Graph::starter().to_json().unwrap();
        let blank = Graph::new().to_json().unwrap();
        handle.commit(starter.as_bytes()).unwrap();
        assert!(revisions(&store, ws.path()).unwrap().is_empty());
        book.snapshot(&Graph::starter()).unwrap();
        let initial = book.project_settings().unwrap();
        book.save_project_settings(
            &initial,
            &ProjectSettings {
                rolling: true,
                ..initial.clone()
            },
        )
        .unwrap();
        for _ in 0..7 {
            handle.commit(blank.as_bytes()).unwrap();
            handle.commit(starter.as_bytes()).unwrap();
        }
        fs::write(book.active_path(), b"damaged").unwrap();
        fs::write(&book.book_path, b"damaged").unwrap();
        let points = revisions(&store, ws.path()).unwrap();
        assert_eq!(points.len(), 11);
        let manual = points.iter().find(|p| !p.automatic).unwrap();
        assert_eq!(manual.read().unwrap(), Graph::starter());
        manual.delete().unwrap();
        assert_eq!(revisions(&store, ws.path()).unwrap().len(), 10);
    }

    #[test]
    fn transfer_is_inert_additive_and_rolls_back_on_invalid_sheet() {
        let (dir, ws, store, mut book) = setup();
        let other = book.create_canvas("Other").unwrap();
        book.pin_build_action(other.id, None, "Review").unwrap();
        let output = dir.path().join("backup.json");
        let settings = ProjectSettings {
            active: "Tester".into(),
            profiles: BTreeMap::from([(
                "Tester".into(),
                BTreeMap::from([("only_local".into(), "private-value".into())]),
            )]),
            ..Default::default()
        };
        book.save_project_settings(&Default::default(), &settings)
            .unwrap();
        book.export_project(&Graph::starter(), &output).unwrap();
        let text = fs::read_to_string(&output).unwrap();
        assert!(!text.contains("private-value"));
        assert!(text.contains("\"looseleaf_project\":1"));
        let legacy = dir.path().join("legacy.json");
        fs::write(
            &legacy,
            text.replacen("looseleaf_project", "aero_project", 1),
        )
        .unwrap();
        let transfer = Transfer::load(&output).unwrap();
        assert_eq!(Transfer::load(&legacy).unwrap().0, transfer.0);
        assert_eq!(transfer.0[0].1, Graph::starter());
        assert_eq!(transfer.0[1].1, Graph::new());
        let report = book.import_project(&transfer).unwrap();
        assert_eq!(book.actions().len(), 1);
        assert_eq!(book.canvases().len(), 4);
        assert_ne!(book.active().name, report.canvas.name);
        assert_eq!(
            book.open_canvas_graph(report.canvas.id)
                .unwrap()
                .graph
                .unwrap(),
            Graph::starter()
        );
        let mut bad = transfer;
        bad.0[1].0 = " ".into();
        assert!(book.import_project(&bad).is_err());
        assert_eq!(fs::read_dir(&book.canvases_dir).unwrap().count(), 3);
        assert_eq!(inventory(&store, ws.path()).unwrap().len(), 4);
        fs::write(
            &output,
            text.replace("\"looseleaf_project\":1", "\"looseleaf_project\":9"),
        )
        .unwrap();
        assert!(Transfer::load(&output).is_err());
    }
}
