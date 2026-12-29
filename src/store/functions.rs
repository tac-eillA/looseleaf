//! Versioned portable functions use the same strict graph reader as saved
//! canvases. No code is evaluated on load, import or export.
use super::*;
use crate::graph::Graph;
use anyhow::ensure;
use serde_json::value::RawValue;
use std::collections::HashSet;

const FILE: &str = "functions.json";
const FUNCTION_BYTES: usize = 128 * 1024 * 1024 + 128 * 1024;
const LIBRARY_BYTES: usize = 256 * 1024 * 1024;
const MAX_FUNCTIONS: usize = 4096;

/// An unversioned v1 library row acquires an identity on its next save.
/// Portable imports always start a new local lineage, even on name reuse.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FunctionInfo {
    pub id: Uuid,
    pub revision: u32,
    pub folder: String,
    pub tags: String,
    pub favorite: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedFunction {
    pub name: String,
    pub description: String,
    pub graph: Graph,
    pub info: FunctionInfo,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<'a> {
    version: u32,
    name: String,
    description: String,
    #[serde(borrow)]
    graph: &'a RawValue,
    #[serde(default)]
    info: FunctionInfo,
}

impl SavedFunction {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty()
                && self.name.len() <= 256
                && !self.name.chars().any(char::is_control),
            "Give the function a single-line name of up to 256 bytes."
        );
        ensure!(
            self.description.len() <= 16384
                && !self.description.contains('\0')
                && (self.description.is_empty() || !self.description.trim().is_empty()),
            "Describe the function in up to 16 KiB of text or leave the description empty."
        );
        ensure!(
            self.graph.strokes().is_empty(),
            "Functions cannot contain drawing strokes."
        );
        ensure!(
            self.graph.build_instruction().is_none(),
            "Functions cannot contain a canvas build instruction."
        );
        ensure!(
            self.graph.node_count() > 0,
            "Add at least one node before saving this function."
        );
        let info = &self.info;
        ensure!(
            info.id.is_nil() == (info.revision == 0),
            "Invalid function revision."
        );
        ensure!(
            info.folder.len() <= 256
                && info.tags.len() <= 1024
                && !info
                    .folder
                    .chars()
                    .chain(info.tags.chars())
                    .any(char::is_control),
            "Use one line each for the folder (256 bytes) and tags (1024 bytes)."
        );
        ensure!(
            !self
                .graph
                .nodes()
                .iter()
                .flat_map(|n| &n.links)
                .any(|l| l.function == info.id),
            "A function cannot depend on itself. Detach the nested instance first."
        );
        self.graph.validate()
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= FUNCTION_BYTES,
            "Function exceeds the file size limit."
        );
        ensure!(
            bytes.iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'{'),
            "Expected a function object."
        );
        let doc: Document = serde_json::from_slice(bytes)?;
        ensure!(
            doc.version == 1,
            "Unsupported function version. This build reads version 1."
        );
        let item = Self {
            name: doc.name,
            description: doc.description,
            graph: Graph::from_json(doc.graph.get())?,
            info: doc.info,
        };
        item.validate()?;
        Ok(item)
    }

    fn encode(&self) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        struct Export<'a> {
            version: u32,
            name: &'a str,
            description: &'a str,
            graph: &'a Graph,
            info: &'a FunctionInfo,
        }
        self.validate()?;
        let mut writer = BoundedWriter::new(FUNCTION_BYTES);
        serde_json::to_writer(
            &mut writer,
            &Export {
                version: 1,
                name: &self.name,
                description: &self.description,
                graph: &self.graph,
                info: &self.info,
            },
        )?;
        Ok(writer.bytes)
    }

    pub fn load_from_path(path: &Path) -> Result<Self> {
        // Portable files can belong to someone else. Never change their modes.
        ensure!(
            fs::symlink_metadata(path)?.is_file(),
            "Choose a regular function file."
        );
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path)?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= FUNCTION_BYTES as u64,
            "Function file exceeds the file size limit or is not a regular file."
        );
        let mut bytes = Vec::new();
        file.take(FUNCTION_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        Self::decode(&bytes).map_err(|e| anyhow!("Cannot import {}. {e}", path.display()))
    }

    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        disk::atomic_write(path, &self.encode()?)?;
        Ok(())
    }
}

// Keep unmodified records borrowed, so a rename doesn't re-encode other
// functions' image data. Limit the count before allocating the entire index.
#[derive(Default)]
struct Library<'a> {
    items: Vec<SavedFunction>,
    rows: Vec<&'a RawValue>,
}

impl<'de> Visitor<'de> for Library<'de> {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of saved functions")
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> std::result::Result<Self, A::Error> {
        let mut names = HashSet::new();
        let mut ids = HashSet::new();
        while let Some(raw) = seq.next_element::<&RawValue>()? {
            if self.items.len() >= MAX_FUNCTIONS {
                return Err(de::Error::custom(
                    "Function library exceeds its 4096 function limit.",
                ));
            }
            let item = SavedFunction::decode(raw.get().as_bytes()).map_err(de::Error::custom)?;
            if !names.insert(item.name.trim().to_lowercase()) {
                return Err(de::Error::custom("Duplicate function name."));
            }
            if !item.info.id.is_nil() && !ids.insert(item.info.id) {
                return Err(de::Error::custom("Duplicate function identity."));
            }
            self.items.push(item);
            self.rows.push(raw);
        }
        Ok(self)
    }
}

fn entries(bytes: &[u8]) -> Result<Library<'_>> {
    let mut reader = serde_json::Deserializer::from_slice(bytes);
    let library = reader.deserialize_seq(Library::default())?;
    reader.end()?;
    Ok(library)
}

impl Store {
    fn function_bytes(&self) -> Result<Vec<u8>> {
        Ok(read_private_bytes(
            &self.root.join(FILE),
            LIBRARY_BYTES,
            "function library",
            "Remove unused functions before saving more.",
        )?
        .unwrap_or_else(|| b"[]".to_vec()))
    }
    pub fn functions(&self) -> Result<Vec<SavedFunction>> {
        Ok(entries(&self.function_bytes()?)?.items)
    }

    pub fn update_function(
        &self,
        original: Option<&SavedFunction>,
        next: Option<&SavedFunction>,
    ) -> Result<Vec<SavedFunction>> {
        ensure!(
            original.is_some() || next.is_some(),
            "No function to change."
        );
        let mut next = next.cloned();
        if let Some(next) = &mut next {
            let previous = original
                .map(|old| &old.info)
                .filter(|info| !info.id.is_nil());
            next.info.id = previous.map_or_else(Uuid::new_v4, |info| info.id);
            next.info.revision = previous
                .map_or(0, |info| info.revision)
                .checked_add(1)
                .ok_or_else(|| anyhow!("No further revisions are available."))?;
        }
        let encoded = next.as_ref().map(SavedFunction::encode).transpose()?;
        let _lock = lock_file_exclusive(&self.root.join("functions.lock"))?;
        let bytes = self.function_bytes()?;
        let Library {
            mut rows,
            mut items,
        } = entries(&bytes)?;
        if let Some(old) = original {
            let index = items.iter().position(|item| item == old).ok_or_else(|| {
                anyhow!("This saved function changed. Reopen the library and try again.")
            })?;
            items.remove(index);
            rows.remove(index);
        }
        if let (Some(new), Some(encoded)) = (next, encoded.as_deref()) {
            let name = new.name.trim().to_lowercase();
            ensure!(
                !items
                    .iter()
                    .any(|item| item.name.trim().to_lowercase() == name),
                "That function name is already saved. Give this version a new name."
            );
            ensure!(
                items.len() < MAX_FUNCTIONS,
                "Remove an unused function before adding more."
            );
            items.insert(0, new);
            rows.insert(0, serde_json::from_slice(encoded)?);
        }
        let mut writer = BoundedWriter::new(LIBRARY_BYTES);
        serde_json::to_writer(&mut writer, &rows)
            .context("Cannot save the function library within 256 MiB.")?;
        commit_bytes(&self.root.join(FILE), &writer.bytes, "function library")?;
        Ok(items)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Blueprint, InkPoint, NodeEdit, NodeKind, Stroke};
    use std::io::Cursor;

    fn sample(name: &str) -> SavedFunction {
        let mut graph = Graph::new();
        graph
            .add_node(NodeKind::Note, "Scratch", "Draft", -2.25, 3.5)
            .unwrap();
        SavedFunction {
            name: name.into(),
            description: String::new(),
            graph,
            info: FunctionInfo::default(),
        }
    }

    #[test]
    fn legacy_upgrade_nested_versions_import_lineages_and_stale_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open_at(dir.path())?;
        let f = sample("Old");
        let mut json: serde_json::Value = serde_json::from_slice(&f.encode()?)?;
        json.as_object_mut().unwrap().remove("info");
        fs::write(dir.path().join(FILE), serde_json::to_vec(&[json])?)?;
        let legacy = store.functions()?.remove(0);
        assert_eq!(legacy, f);
        let mut next = f.clone();
        next.info.folder = "Design / Review".into();
        next.info.tags = "team, review".into();
        next.info.favorite = true;
        let first = store.update_function(Some(&legacy), Some(&next))?.remove(0);
        assert_eq!(first.info.revision, 1);
        assert!(!first.info.id.is_nil());
        let mut renamed = first.clone();
        renamed.name = "New".into();
        let second = store
            .update_function(Some(&first), Some(&renamed))?
            .remove(0);
        assert_eq!(second.info.id, first.info.id);
        assert_eq!(second.info.revision, 2);
        assert_eq!(second.info.tags, "team, review");
        assert!(second.info.favorite);
        assert!(store.update_function(Some(&first), Some(&renamed)).is_err());
        let copy = store.update_function(None, Some(&first))?.remove(0);
        assert_ne!(copy.info.id, first.info.id);
        let mut cycle = second.clone();
        cycle.graph = Graph::new().insert_linked(&first.graph, first.info.id, 1)?;
        assert!(store.update_function(Some(&second), Some(&cycle)).is_err());
        assert_eq!(store.functions()?, [copy, second]);
        Ok(())
    }

    #[test]
    fn portable_round_trip_keeps_all_kinds_sources_wires_literals_and_shared_images() {
        let mut item = sample("Batch \"A\" · π");
        item.description = "First line\nSecond line".into();
        let graph = &mut item.graph;
        let system = graph
            .add_node(NodeKind::System, "System", "Rules", 1., 2.)
            .unwrap();
        let [source, target] = ["Source", "Target"].map(|name| {
            let id = graph
                .add_node(NodeKind::Function, name, "Body", 45., -27.75)
                .unwrap();
            graph
                .edit_node(
                    id,
                    NodeEdit {
                        blueprint: Some(Some(Blueprint {
                            inputs: vec!["data".into()],
                            outputs: vec!["out".into()],
                            // Even a top-level statement must remain inert.
                            code: "error('must never run during import')".into(),
                        })),
                        input_values: Some([("data".into(), "  [1, 2]  ".into())].into()),
                        ..NodeEdit::default()
                    },
                )
                .unwrap();
            id
        });
        graph
            .connect_ports(source, Some("out".into()), target, Some("data".into()))
            .unwrap();
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        for id in [system, target] {
            graph
                .attach_image_bytes(id, Some("sample.png".into()), png.get_ref())
                .unwrap();
        }
        assert_eq!(graph.image_count(), 1);

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("shared.json");
        item.save_to_path(&file).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(json["version"], 1);
        assert_eq!(json["graph"]["nodes"].as_array().unwrap().len(), 4);
        assert_eq!(SavedFunction::load_from_path(&file).unwrap(), item);
        let store = Store::open_at(dir.path().join("private")).unwrap();
        let saved = store.update_function(None, Some(&item)).unwrap();
        assert_eq!(saved[0].graph, item.graph);
        assert_eq!(store.functions().unwrap(), saved);
    }

    #[test]
    fn shared_library_rejects_stale_graph_edits_and_case_collisions_without_touching_nodes() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_at(dir.path()).unwrap();
        fs::write(dir.path().join("nodes.json"), b"[]").unwrap();
        let original = sample("İ");
        assert!(store.functions().unwrap().is_empty());
        let original = store
            .update_function(None, Some(&original))
            .unwrap()
            .remove(0);
        let other = Store::open_at(dir.path()).unwrap();
        let second = sample("Second");
        let saved = other.update_function(None, Some(&second)).unwrap();
        let second = saved[0].clone();
        assert_eq!(saved, [second.clone(), original.clone()]);
        let mut changed = original.clone();
        changed.name = "i\u{307}".into();
        assert!(
            other
                .update_function(None, Some(&changed))
                .unwrap_err()
                .to_string()
                .contains("already saved")
        );
        changed.name.clone_from(&original.name);
        changed
            .graph
            .add_node(NodeKind::Note, "Loose", "", 2., 7.)
            .unwrap();
        let changed = store
            .update_function(Some(&original), Some(&changed))
            .unwrap()
            .remove(0);
        let bytes = fs::read(dir.path().join(FILE)).unwrap();
        assert!(
            other
                .update_function(Some(&original), Some(&second))
                .unwrap_err()
                .to_string()
                .contains("changed")
        );
        assert!(other.update_function(Some(&original), None).is_err());
        assert_eq!(fs::read(dir.path().join(FILE)).unwrap(), bytes);
        let mut renamed = changed.clone();
        renamed.name = "New".into();
        let renamed = other
            .update_function(Some(&changed), Some(&renamed))
            .unwrap()
            .remove(0);
        assert_eq!(
            store.functions().unwrap(),
            [renamed.clone(), second.clone()]
        );
        assert_eq!(
            store.update_function(Some(&renamed), None).unwrap(),
            [second]
        );
        assert_eq!(fs::read(dir.path().join("nodes.json")).unwrap(), b"[]");
    }

    #[test]
    fn concurrent_additions_keep_both_functions_and_deleting_the_last_writes_an_empty_library() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_at(dir.path()).unwrap();
        let start = std::sync::Barrier::new(2);
        let items = [sample("Left"), sample("Right")];
        std::thread::scope(|scope| {
            for item in &items {
                scope.spawn(|| {
                    start.wait();
                    store.update_function(None, Some(item)).unwrap();
                });
            }
        });
        let mut actual = store.functions().unwrap();
        actual.sort_by(|a, b| a.name.cmp(&b.name));
        for (saved, expected) in actual.iter().zip(&items) {
            assert_eq!(saved.name, expected.name);
            assert_eq!(saved.graph, expected.graph);
        }
        for item in &actual {
            store.update_function(Some(item), None).unwrap();
        }
        assert!(store.functions().unwrap().is_empty());
    }

    #[test]
    fn export_rejects_canvas_only_data_and_empty_graphs_before_touching_the_destination() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("draft.json");
        fs::write(&file, b"existing").unwrap();
        let mut item = sample("Valid");
        item.graph
            .set_build_instruction(Some("Build".into()))
            .unwrap();
        assert!(
            item.save_to_path(&file)
                .unwrap_err()
                .to_string()
                .contains("build instruction")
        );
        item.graph.set_build_instruction(None).unwrap();
        item.graph
            .add_stroke(Stroke {
                points: vec![InkPoint {
                    x: 0.,
                    y: 0.,
                    pressure: 1.,
                }],
                width: 2.,
                color: 0,
            })
            .unwrap();
        assert!(
            item.save_to_path(&file)
                .unwrap_err()
                .to_string()
                .contains("drawing")
        );
        item.graph = Graph::new();
        assert!(item.validate().is_err());
        assert!(item.save_to_path(&file).is_err());
        assert_eq!(fs::read(file).unwrap(), b"existing");
    }

    #[test]
    fn invalid_and_oversize_imports_leave_private_state_intact() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_at(dir.path()).unwrap();
        let path = dir.path().join("import.json");
        let item = sample("Valid");
        let mut json: serde_json::Value = serde_json::from_slice(&item.encode().unwrap()).unwrap();
        json["version"] = 2.into();
        fs::write(&path, json.to_string()).unwrap();
        assert!(
            SavedFunction::load_from_path(&path)
                .unwrap_err()
                .to_string()
                .contains("version")
        );
        json["version"] = 1.into();
        json["graph"]["build_instruction"] = "Applies to the whole canvas".into();
        fs::write(&path, json.to_string()).unwrap();
        assert!(
            SavedFunction::load_from_path(&path)
                .unwrap_err()
                .to_string()
                .contains("build instruction")
        );
        json["graph"]["build_instruction"] = serde_json::Value::Null;
        json["graph"]["nodes"][0]["unexpected"] = true.into();
        fs::write(&path, json.to_string()).unwrap();
        assert!(SavedFunction::load_from_path(&path).is_err());
        fs::File::create(&path)
            .unwrap()
            .set_len(FUNCTION_BYTES as u64 + 1)
            .unwrap();
        assert!(
            SavedFunction::load_from_path(&path)
                .unwrap_err()
                .to_string()
                .contains("exceeds")
        );
        assert!(store.functions().unwrap().is_empty());
        let bad = dir.path().join(FILE);
        for data in [b"garbage".as_slice(), b"[{}]", b"[]{}"] {
            fs::write(&bad, data).unwrap();
            assert!(store.update_function(None, Some(&item)).is_err());
            assert_eq!(fs::read(&bad).unwrap(), data);
        }
    }
}
