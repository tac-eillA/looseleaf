//! User-local editor shortcuts. Capture is confined to the shortcuts page.
//! Do not write settings while restoring an older profile or opening a graph.
use super::*;
use crate::disk;
use crate::editor::{EditorCommand, Shortcuts};
use crate::skin::{self, Tone};
use anyhow::{Result, ensure};
use chrome::col;
use std::io::Read as _;

const FILE: &str = "shortcuts.json";
const MAX_BYTES: u64 = 4096;

fn load(store: &Store) -> Result<Shortcuts> {
    let Some(file) = disk::open_private_file_if_exists(&store.root().join(FILE))? else {
        return Ok(Shortcuts::default());
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_BYTES as usize,
        "shortcuts.json exceeds 4 KiB"
    );
    let keys: Shortcuts = serde_json::from_slice(&bytes)?;
    keys.validate()?;
    Ok(keys)
}

fn save(store: &Store, previous: &Shortcuts, next: &Shortcuts) -> Result<()> {
    next.validate()?;
    ensure!(
        &load(store)? == previous,
        "Shortcuts have changed on disk. Restart Looseleaf to reload them."
    );
    disk::atomic_write(&store.root().join(FILE), &serde_json::to_vec_pretty(next)?)?;
    Ok(())
}

#[derive(Default)]
pub(super) struct Recorder {
    pub(super) active: Option<EditorCommand>,
    error: Option<String>,
}

impl LooseleafApp {
    pub(super) fn load_shortcuts(&mut self, store: &Store, cx: &mut Context<Self>) {
        match load(store) {
            Ok(keys) => self.editor.update(cx, |editor, _| editor.shortcuts = keys),
            Err(err) => self.error(format!("Using default shortcuts. {err}"), cx),
        }
    }

    fn persist_shortcuts(&mut self, next: Shortcuts, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        match save(store, &self.editor.read(cx).shortcuts, &next) {
            Ok(()) => {
                self.editor.update(cx, |editor, cx| {
                    editor.shortcuts = next;
                    cx.notify();
                });
                self.recorder = Recorder::default();
            }
            Err(err) => self.error(format!("Could not save shortcuts. {err}"), cx),
        }
        cx.notify();
    }

    pub(super) fn capture_shortcut(
        &mut self,
        command: EditorCommand,
        key: &Keystroke,
        cx: &mut Context<Self>,
    ) {
        if self.hub != Some(Hub::Shortcuts) || self.recorder.active != Some(command) {
            return;
        }
        if key.key == "escape" {
            self.recorder = Recorder::default();
        } else {
            let mut next = self.editor.read(cx).shortcuts.clone();
            match next.bind(command, key) {
                Ok(()) => self.persist_shortcuts(next, cx),
                Err(message) => self.recorder.error = Some(message),
            }
        }
        cx.notify();
    }

    pub(super) fn shortcuts_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div().flex().flex_col().gap(px(10.)).flex_none();
        let mut list = skin::panel().flex().flex_col().w_full().flex_none();
        for (i, &command) in EditorCommand::ALL.iter().enumerate() {
            let active = self.recorder.active == Some(command);
            let binding = self.editor.read(cx).shortcuts.hint(command);
            let label = if active {
                "Press a key…".to_owned()
            } else if binding.is_empty() {
                "Set key".to_owned()
            } else {
                binding
            };
            let mut text = div()
                .flex()
                .flex_col()
                .min_w_0()
                .flex_1()
                .gap(px(4.))
                .child(div().text_size(px(13.)).child(command.label()));
            if active {
                let (note, color) = match &self.recorder.error {
                    Some(note) => (note.as_str(), d::DANGER),
                    None => ("Esc cancels recording.", d::SECONDARY),
                };
                text = text.child(
                    div()
                        .text_size(px(12.))
                        .text_color(col(color))
                        .whitespace_normal()
                        .child(note.to_owned()),
                );
            }
            list = list.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(7.))
                    .when(i > 0, |row| {
                        row.border_t_1().border_color(col(d::LINE_SUBTLE))
                    })
                    .child(text)
                    .child(
                        skin::button(
                            ("record-binding", i),
                            label,
                            if active {
                                Tone::Selected
                            } else {
                                Tone::Secondary
                            },
                        )
                        .tab_index(0)
                        .on_click(cx.listener(
                            move |app, _, window, cx| {
                                app.focus_handle.focus(window);
                                app.recorder = Recorder {
                                    active: (!active).then_some(command),
                                    error: None,
                                };
                                cx.notify();
                            },
                        )),
                    ),
            );
        }
        body = body
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        skin::button("help-fixed-keys", "View fixed shortcuts", Tone::Quiet)
                            .tab_index(0)
                            .on_click(cx.listener(|app, _, window, cx| {
                                app.open_hub(Hub::Help, window, cx)
                            })),
                    )
                    .child(
                        skin::button("reset-bindings", "Restore defaults", Tone::Secondary)
                            .tab_index(0)
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.persist_shortcuts(Shortcuts::default(), cx)
                            })),
                    ),
            )
            .child(list);
        let subtitle = if cfg!(target_os = "macos") {
            "Click a shortcut, then press a letter or number, optionally with Cmd or Shift. Esc cancels. Changes are saved on this device."
        } else {
            "Click a shortcut, then press a letter or number, optionally with Ctrl or Shift. Esc cancels. Changes are saved on this device."
        };
        hub::content_page("shortcut-page", "Canvas shortcuts", subtitle, body)
    }
}

#[cfg(test)]
mod tests {
    use super::{EditorCommand, FILE, Keystroke, MAX_BYTES, Shortcuts, Store, load, save};

    #[test]
    fn preferences_survive_reopen_and_stale_edits_cannot_overwrite_them() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open_at(root.path()).unwrap();
        let original = load(&store).unwrap();
        assert!(!root.path().join(FILE).exists());
        let mut keys = original.clone();
        keys.bind(
            EditorCommand::Minimap,
            &Keystroke::parse("shift-i").unwrap(),
        )
        .unwrap();
        save(&store, &original, &keys).unwrap();
        assert_eq!(load(&Store::open_at(root.path()).unwrap()).unwrap(), keys);
        assert!(save(&store, &original, &original).is_err());
        assert_eq!(load(&store).unwrap(), keys);
        save(&store, &keys, &original).unwrap();
        assert_eq!(load(&store).unwrap(), original);
    }

    #[test]
    fn invalid_or_newer_shortcuts_are_never_replaced() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open_at(root.path()).unwrap();
        let path = root.path().join(FILE);
        let keys = Shortcuts::default();
        let oversized = vec![b' '; MAX_BYTES as usize + 1];
        for bytes in [
            b"broken".as_slice(),
            br#"{"overrides":{"future_action":"i"}}"#,
            br#"{"overrides":{"focus":"secondary-k"}}"#,
            br#"{"overrides":{"delete":"g"}}"#,
            &oversized,
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert!(load(&store).is_err());
            assert!(save(&store, &keys, &keys).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
    }
}
