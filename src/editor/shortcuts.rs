//! Portable, canvas-scoped bindings. The editor owns dispatch and focus checks.
//! Only explicit changes are stored so future commands can supply defaults.
use gpui::Keystroke;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

// Keep command search, Help, the recorder and keyboard dispatch in sync.
macro_rules! editor_commands {
    ($($id:ident => ($label:literal, $aliases:literal, $key:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum EditorCommand { $($id),+ }

        impl EditorCommand {
            pub(crate) const ALL: &[Self] = &[$(Self::$id),+];
            pub(crate) fn label(self) -> &'static str {
                match self { $(Self::$id => $label),+ }
            }
            pub(crate) fn aliases(self) -> &'static str {
                match self { $(Self::$id => $aliases),+ }
            }
            fn default_key(self) -> &'static str {
                match self { $(Self::$id => $key),+ }
            }
        }
    }
}

editor_commands! {
    SelectAll => ("Select all nodes", "selection", "secondary-a"),
    Copy => ("Copy selected nodes", "clipboard selection wires", "secondary-c"),
    Paste => ("Paste nodes", "clipboard wires", "secondary-v"),
    Duplicate => ("Duplicate selected nodes", "clone selection wires", "secondary-d"),
    Delete => ("Delete selection", "remove nodes wire backspace", "delete"),
    Group => ("Group into frame", "group nodes selection", "secondary-g"),
    Ungroup => ("Ungroup frame", "release nodes", "secondary-shift-g"),
    Collapse => ("Collapse or expand frame", "toggle group fold unfold", "h"),
    Left => ("Align left", "arrange nodes", ""),
    CenterX => ("Align horizontal centers", "arrange center x", ""),
    Right => ("Align right", "arrange nodes", ""),
    Top => ("Align top", "arrange nodes", ""),
    CenterY => ("Align vertical centers", "arrange center y", ""),
    Bottom => ("Align bottom", "arrange nodes", ""),
    DistributeX => ("Distribute horizontally", "arrange spacing x", ""),
    DistributeY => ("Distribute vertically", "arrange spacing y", ""),
    Auto => ("Auto-layout nodes", "auto layout arrange graph tidy", "l"),
    Grid => ("Toggle grid snapping", "snap to grid", "g"),
    Guides => ("Toggle alignment guides", "snap guides", "shift-g"),
    Minimap => ("Toggle minimap", "overview navigate mini map", "m"),
    Bookmark => ("Add bookmark", "save view", "p"),
    NextBookmark => ("Next bookmark", "navigate view", "j"),
    PreviousBookmark => ("Previous bookmark", "navigate view", "shift-j"),
    RemoveBookmark => ("Remove bookmark", "delete saved view", ""),
    Fit => ("Fit canvas", "zoom view all", "0"),
    Focus => ("Toggle focus mode", "hide show controls", "f"),
    Tutorial => ("Start editor tutorial", "interactive canvas guide tour", ""),
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Shortcuts {
    overrides: BTreeMap<EditorCommand, String>,
}

impl Shortcuts {
    fn key(&self, command: EditorCommand) -> &str {
        self.overrides
            .get(&command)
            .map_or_else(|| command.default_key(), String::as_str)
    }

    pub(crate) fn hint(&self, command: EditorCommand) -> String {
        let key = self.key(command);
        let (prefix, key) = match key.strip_prefix("secondary-") {
            Some(key) => (
                if cfg!(target_os = "macos") {
                    "Cmd+"
                } else {
                    "Ctrl+"
                },
                key,
            ),
            None => ("", key),
        };
        let (shift, key) = match key.strip_prefix("shift-") {
            Some(key) => ("Shift+", key),
            None => ("", key),
        };
        let name = if key == "delete" {
            "Delete".to_owned()
        } else {
            key.to_ascii_uppercase()
        };
        format!("{prefix}{shift}{name}")
    }

    pub(crate) fn resolve(&self, stroke: &Keystroke) -> Option<EditorCommand> {
        let key = canonical(stroke).ok()?;
        self.lookup(&key)
    }

    fn lookup(&self, key: &str) -> Option<EditorCommand> {
        EditorCommand::ALL
            .iter()
            .copied()
            .find(|&command| self.key(command) == key)
    }

    pub(crate) fn bind(
        &mut self,
        command: EditorCommand,
        stroke: &Keystroke,
    ) -> Result<(), String> {
        let key = canonical(stroke)?;
        if let Some(other) = self.lookup(&key)
            && command != other
        {
            return Err(format!(
                "Already used by “{}”. Try another key.",
                other.label()
            ));
        }
        if key == command.default_key() {
            self.overrides.remove(&command);
        } else {
            self.overrides.insert(command, key);
        }
        Ok(())
    }

    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        let mut seen = HashSet::new();
        for &command in EditorCommand::ALL {
            let key = self.key(command);
            if key.is_empty() && !self.overrides.contains_key(&command) {
                continue;
            }
            let stroke = Keystroke::parse(key)?;
            anyhow::ensure!(
                canonical(&stroke).as_deref() == Ok(key) && seen.insert(key),
                "Invalid or conflicting shortcut for {}",
                command.label(),
            );
        }
        Ok(())
    }
}

// Never capture the OS modifier, IME sequences, app navigation, approval,
// drawing tools or undo. Backspace and Delete are one physical-key family
// so changing the Delete binding also disables its laptop alias.
fn canonical(stroke: &Keystroke) -> Result<String, &'static str> {
    let m = stroke.modifiers;
    if m.number_of_modifiers() != u8::from(m.secondary()) + u8::from(m.shift) {
        return Err("Only Shift and the usual Ctrl or Cmd modifier are supported.");
    }
    let key = stroke.key.to_ascii_lowercase();
    if !m.modified() && matches!(key.as_str(), "delete" | "backspace") {
        return Ok("delete".to_owned());
    }
    if key.len() != 1 || !key.as_bytes()[0].is_ascii_alphanumeric() {
        return Err("Choose a letter or number, or press Esc to cancel.");
    }
    if (m.secondary()
        && (matches!(key.as_str(), "z" | "y" | "q" | "w")
            || !m.shift && matches!(key.as_str(), "1" | "2" | "k" | "n" | "b" | "o" | "s")))
        || (!m.secondary() && matches!(key.as_str(), "b" | "e" | "r" | "v"))
    {
        return Err("Reserved shortcut. Choose another key.");
    }
    let modifier = if m.secondary() { "secondary-" } else { "" };
    let shift = if m.shift { "shift-" } else { "" };
    Ok(format!("{modifier}{shift}{key}"))
}

#[cfg(test)]
mod tests {
    use super::{EditorCommand::*, *};

    fn press(key: &str) -> Keystroke {
        Keystroke::parse(key).unwrap()
    }

    #[test]
    fn defaults_and_delete_alias_are_distinct_from_modified_keys() {
        let mut keys = Shortcuts::default();
        keys.validate().unwrap();
        for (chord, action) in [
            ("secondary-c", Copy),
            ("secondary-v", Paste),
            ("secondary-a", SelectAll),
            ("secondary-d", Duplicate),
            ("secondary-g", Group),
            ("secondary-shift-g", Ungroup),
            ("g", Grid),
            ("shift-g", Guides),
            ("backspace", Delete),
            ("delete", Delete),
        ] {
            assert_eq!(keys.resolve(&press(chord)), Some(action));
        }
        keys.bind(Delete, &press("shift-d")).unwrap();
        assert_eq!(keys.resolve(&press("backspace")), None);
        assert_eq!(keys.resolve(&press("delete")), None);
        assert_eq!(keys.resolve(&press("shift-d")), Some(Delete));
    }

    #[test]
    fn remapping_is_atomic_and_cannot_shadow_other_commands_or_fixed_keys() {
        let mut keys = Shortcuts::default();
        keys.bind(DistributeX, &press("shift-x")).unwrap();
        let before = keys.clone();
        for chord in [
            "b",
            "shift-e",
            "r",
            "v",
            "secondary-k",
            "secondary-b",
            "secondary-z",
            "secondary-shift-z",
            "escape",
            "tab",
            "left",
            "alt-t",
            "space",
            "shift-x",
            "secondary-c",
        ] {
            assert!(keys.bind(Focus, &press(chord)).is_err(), "{chord}");
            assert_eq!(before, keys);
        }
        keys.bind(Focus, &press("t")).unwrap();
        assert_eq!(keys.resolve(&press("t")), Some(Focus));
        assert_eq!(keys.resolve(&press("f")), None);
        keys.bind(Focus, &press("f")).unwrap();
        assert_eq!(keys, before);
        assert_eq!(keys.hint(DistributeX), "Shift+X");
    }

    #[test]
    fn invalid_preferences_do_not_install_unknown_reserved_or_duplicate_bindings() {
        for key in ["secondary-b", "m", "", "h", "cmd-q", "a->b", "tab"] {
            let mut keys = Shortcuts::default();
            keys.overrides.insert(Focus, key.to_string());
            assert!(keys.validate().is_err(), "{key}");
        }
    }
}
