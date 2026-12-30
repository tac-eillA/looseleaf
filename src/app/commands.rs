//! In-app command search. Index only names and identifiers from the open
//! workspace. Resolving a pinned action remains the normal guarded UI flow.

use super::*;
use crate::editor::{EditorCommand, Shortcuts};
use crate::graph::NodeKind;
use crate::icons::{UiIcon, icon};
use crate::skin::{self, Tone};
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
use gpui_component::{h_flex, v_flex};
use looseleaf::design::rgb;
use ui::LooseleafStyled as _;

#[derive(Default)]
pub(super) struct Commands {
    input: Option<Entity<InputState>>,
    _subscription: Option<Subscription>,
    entries: Rc<Vec<Entry>>,
    results: Rc<Vec<usize>>,
    active: usize,
    scroll: UniformListScrollHandle,
}

struct Entry {
    action: HubAction,
    icon: UiIcon,
    category: &'static str,
    label: String,
    terms: String,
    shortcut: String,
}

impl Entry {
    fn new(
        action: HubAction,
        icon: UiIcon,
        category: &'static str,
        label: &str,
        aliases: &str,
        shortcut: impl Into<String>,
    ) -> Self {
        let label = label.trim();
        Self {
            action,
            icon,
            category,
            label: label.to_owned(),
            terms: format!("{label} {category} {aliases}").to_lowercase(),
            shortcut: shortcut.into(),
        }
    }
}

fn catalog(graph: &Graph, book: Option<&CanvasBook>, bindings: &Shortcuts) -> Vec<Entry> {
    use HubAction as A;
    use UiIcon as I;

    let mut entries = vec![
        Entry::new(
            A::Home,
            I::Home,
            "Navigate",
            "Home",
            "recent projects start",
            "",
        ),
        Entry::new(
            A::Graph,
            I::Graph,
            "Navigate",
            "Show graph",
            "canvas editor",
            "Mod+1",
        ),
        Entry::new(
            A::Chat,
            I::Chat,
            "Navigate",
            "Show chat",
            "ask agent",
            "Mod+2",
        ),
        Entry::new(
            A::Workspace,
            I::FolderOpen,
            "Project",
            "Open workspace",
            "choose folder project",
            "",
        ),
        Entry::new(
            A::Projects,
            I::Folder,
            "Project",
            "Project tools",
            "revisions snapshot recovery backup transfer import export sync profiles variables attachments search chats functions",
            "",
        ),
        Entry::new(
            A::Automation,
            I::Code,
            "Project",
            "Automation",
            "permissions credentials jobs triggers schedule webhook file http rss csv json sqlite github calendar mail",
            "",
        ),
        Entry::new(
            A::Library,
            I::Box,
            "Create",
            "Open library",
            "new reusable node functions import export",
            "",
        ),
        Entry::new(
            A::Dictate,
            I::Mic,
            "Create",
            "Dictate a workflow",
            "voice speech microphone parakeet whisper audio wav transcript",
            "",
        ),
        Entry::new(
            A::Models,
            I::Model,
            "Agent",
            "Choose model",
            "provider pi claude codex opencode local",
            "",
        ),
        Entry::new(
            A::Supervision,
            I::Terminal,
            "Agent",
            "Agent tasks",
            "live tool calls usage tokens cost safe log troubleshoot supervision",
            "",
        ),
        Entry::new(
            A::Routing,
            I::Graph,
            "Agent",
            "Model routing",
            "role pin test local inference llama ollama discover",
            "",
        ),
        Entry::new(
            A::GitReview,
            I::History,
            "Agent",
            "Git and checkpoints",
            "status branches commits diff review changes rollback restore files",
            "",
        ),
        Entry::new(
            A::Updates,
            I::Refresh,
            "App",
            "Looseleaf updates",
            "release changelog version download install",
            "",
        ),
        Entry::new(
            A::NewChat,
            I::Plus,
            "Agent",
            "New chat",
            "ask conversation",
            "Mod+N",
        ),
        Entry::new(
            A::ReviewBuild,
            I::Code,
            "Agent",
            "Review build",
            "instructions preview",
            "Mod+B",
        ),
        Entry::new(
            A::OpenGraph,
            I::FolderOpen,
            "File",
            "Open graph",
            "load json",
            "Mod+O",
        ),
        Entry::new(
            A::SaveAs,
            I::Save,
            "File",
            "Save graph as",
            "copy json export",
            "Mod+S",
        ),
        Entry::new(
            A::Clamp,
            I::Code,
            "Example",
            "Add clamp value",
            "offline example luajit",
            "",
        ),
        Entry::new(
            A::Reading,
            I::Note,
            "Example",
            "Add daily reading plan",
            "news hacker arxiv papers",
            "",
        ),
        Entry::new(
            A::Settings,
            I::Settings,
            "Looseleaf",
            "Settings",
            "preferences appearance theme light dark",
            "Mod+,",
        ),
        Entry::new(
            A::Activity,
            I::History,
            "Looseleaf",
            "Activity",
            "notifications messages errors",
            "",
        ),
        Entry::new(
            A::Diagnostics,
            I::Info,
            "Looseleaf",
            "Diagnostics",
            "troubleshoot check system device",
            "",
        ),
        Entry::new(
            A::Setup,
            I::Sparkles,
            "Looseleaf",
            "Replay setup",
            "welcome onboarding first run",
            "",
        ),
        Entry::new(
            A::Shortcuts,
            I::Keyboard,
            "Looseleaf",
            "Edit canvas shortcuts",
            "remap key bindings customize keyboard",
            "",
        ),
        Entry::new(
            A::Help,
            I::Info,
            "Looseleaf",
            "Help and shortcuts",
            "keys keyboard guide",
            "F1",
        ),
    ];
    for &command in EditorCommand::ALL {
        use EditorCommand as E;
        let glyph = match command {
            E::SelectAll => I::Select,
            E::Copy | E::Duplicate => I::Copy,
            E::Paste => I::Plus,
            E::Delete => I::Trash,
            E::Group | E::Ungroup | E::Collapse => I::Box,
            E::Focus | E::Minimap => I::Eye,
            E::Fit => I::Fit,
            E::Tutorial => I::Sparkles,
            E::Bookmark => I::Pin,
            E::NextBookmark => I::ArrowRight,
            E::PreviousBookmark => I::ArrowLeft,
            E::RemoveBookmark => I::Unpin,
            _ => I::Graph,
        };
        entries.push(Entry::new(
            A::Editor(command),
            glyph,
            "Canvas",
            command.label(),
            command.aliases(),
            bindings.hint(command),
        ));
    }
    if let Some(book) = book {
        for canvas in book.canvases() {
            entries.push(Entry::new(
                A::Canvas(canvas.id),
                I::Graph,
                "Canvas",
                &canvas.name,
                "switch workflow",
                "",
            ));
        }
        for pin in book.actions() {
            entries.push(Entry::new(
                A::Pinned(pin.id),
                I::Pin,
                if pin.build { "Review Build" } else { "Run Ask" },
                &pin.name,
                "pinned action",
                "",
            ));
        }
    }
    for node in graph.nodes() {
        let (glyph, category) = match node.kind {
            NodeKind::Function if node.blueprint.is_some() => (I::Code, "LuaJIT function"),
            NodeKind::Function => (I::Code, "Function"),
            NodeKind::System => (I::Box, "System"),
            NodeKind::Note => (I::Note, "Note"),
        };
        let title = if node.title.trim().is_empty() {
            "Untitled"
        } else {
            &node.title
        };
        entries.push(Entry::new(
            A::Node(node.id),
            glyph,
            category,
            title,
            "node reveal",
            "",
        ));
    }
    entries
}

// Keep catalog order for ties, including nodes with duplicate names.
fn search(entries: &[Entry], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (0..entries.len()).collect();
    }
    let words: Vec<_> = query.split_whitespace().collect();
    let mut ranked = [vec![], vec![], vec![], vec![]];
    for (i, entry) in entries.iter().enumerate() {
        if !words.iter().all(|word| entry.terms.contains(word)) {
            continue;
        }
        let score = if entry.terms.starts_with(&query) {
            usize::from(entry.label.to_lowercase() != query)
        } else if entry.terms.contains(&query) {
            2
        } else {
            3
        };
        ranked[score].push(i);
    }
    ranked.into_iter().flatten().collect()
}

impl Commands {
    pub(super) fn search_focused(&self, window: &Window, cx: &App) -> bool {
        self.input
            .as_ref()
            .is_some_and(|field| field.read(cx).focus_handle(cx).is_focused(window))
    }

    fn filter(&mut self, query: &str) {
        self.results = Rc::new(search(&self.entries, query));
        self.active = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn step(&mut self, down: bool) {
        let count = self.results.len();
        if count != 0 {
            self.active = if down {
                (self.active + 1) % count
            } else {
                (self.active + count - 1) % count
            };
            self.scroll
                .scroll_to_item(self.active, ScrollStrategy::Center);
        }
    }

    fn selection(&self) -> Option<HubAction> {
        self.results
            .get(self.active)
            .map(|&i| self.entries[i].action)
    }
}

fn shortcut(label: &str, cx: &App) -> Div {
    let modifier = if cfg!(target_os = "macos") {
        "Cmd+"
    } else {
        "Ctrl+"
    };
    div()
        .flex_none()
        .mono(cx)
        .text_size(px(11.5))
        .text_color(rgb(d::SECONDARY))
        .child(label.replace("Mod+", modifier))
}

fn page(title: &'static str, width: f32, narrow: bool) -> Div {
    v_flex()
        .size_full()
        .min_h(px(0.))
        .max_w(px(width))
        .p(px(if narrow { 12. } else { 24. }))
        .gap(px(12.))
        .child(
            div()
                .flex_none()
                .text_size(px(if narrow { 20. } else { 24. }))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
}

fn surface(content: Div) -> AnyElement {
    skin::shell()
        .flex()
        .size_full()
        .min_h(px(0.))
        .justify_center()
        .child(content)
        .into_any_element()
}

impl LooseleafApp {
    pub(super) fn prepare_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search commands, canvases, actions and nodes…")
                .validate(|text, _| text.len() <= 512)
        });
        let subscription = cx.subscribe(&input, |app, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                app.commands.filter(&input.read(cx).value());
                cx.notify();
            }
        });
        self.commands = Commands {
            input: Some(input.clone()),
            _subscription: Some(subscription),
            entries: Rc::new(catalog(
                self.editor.read(cx).graph(),
                self.canvas_book.as_ref(),
                &self.editor.read(cx).shortcuts,
            )),
            ..Default::default()
        };
        self.commands.filter("");
        input.update(cx, |field, cx| field.focus(window, cx));
    }

    pub(super) fn command_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match key {
            "up" | "down" => self.commands.step(key == "down"),
            "enter" => {
                if let Some(action) = self.commands.selection() {
                    self.run_hub_action(action, window, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn render_commands(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Recreate the index if the palette was restored from another view.
        if self.commands.input.is_none() {
            self.prepare_commands(window, cx);
        }
        let input = self
            .commands
            .input
            .as_ref()
            .expect("prepared command field");
        let narrow =
            window.viewport_size().width < px(650.) || window.viewport_size().height < px(560.);
        let results = self.commands.results.clone();
        let entries = self.commands.entries.clone();
        let active = self.commands.active;
        let count = results.len();
        let app = cx.weak_entity();

        let field = h_flex()
            .w_full()
            .flex_none()
            .h(px(44.))
            .gap(px(10.))
            .px(px(14.))
            .border_b_1()
            .border_color(rgb(d::LINE_SUBTLE))
            .child(icon(UiIcon::Search, 17., rgb(d::SECONDARY)))
            .child(
                div().flex_1().min_w(px(0.)).child(
                    ui::lcd_input(input)
                        .w_full()
                        .text_size(px(14.))
                        .text_color(rgb(d::TEXT)),
                ),
            )
            .child(
                div()
                    .flex_none()
                    .mono(cx)
                    .text_size(px(11.))
                    .text_color(rgb(d::TERTIARY))
                    .child(format!(
                        "{} / {count}",
                        if count == 0 { 0 } else { active + 1 }
                    )),
            );

        let list = if count == 0 {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(7.))
                .child(icon(UiIcon::Search, 20., rgb(d::TERTIARY)))
                .child(div().font_weight(FontWeight::MEDIUM).child("No matches"))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(d::SECONDARY))
                        .child("Try a node title, “voice” or “library”."),
                )
                .into_any_element()
        } else {
            let rows = uniform_list("command-results", count, move |range, _, cx| {
                range
                    .map(|index| {
                        let row = &entries[results[index]];
                        let action = row.action;
                        let app = app.clone();
                        let selected = index == active;
                        let hint = if row.shortcut.is_empty() {
                            row.category
                        } else {
                            row.shortcut.as_str()
                        };
                        div()
                            .w_full()
                            .h(px(39.))
                            .py(px(1.))
                            .pl(px(6.))
                            .pr(px(12.))
                            .child(
                                h_flex()
                                    .id(("command", index))
                                    .size_full()
                                    .px(px(10.))
                                    .gap(px(10.))
                                    .rounded(px(d::RADIUS_CONTROL))
                                    .cursor_pointer()
                                    .when(selected, |r| r.bg(rgb(d::SELECTED)))
                                    .when(!selected, |r| r.hover(|s| s.bg(rgb(d::HOVER))))
                                    .child(icon(row.icon, 15., rgb(d::SECONDARY)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .truncate()
                                            .text_size(px(13.5))
                                            .when(selected, |r| r.font_weight(FontWeight::SEMIBOLD))
                                            .child(row.label.clone()),
                                    )
                                    .child(shortcut(hint, cx))
                                    .on_click(move |_, window, cx| {
                                        let _ = app.update(cx, |app, cx| {
                                            app.run_hub_action(action, window, cx)
                                        });
                                    }),
                            )
                    })
                    .collect::<Vec<_>>()
            })
            .w_full()
            .h_full()
            .track_scroll(self.commands.scroll.clone());

            div()
                .flex_1()
                .w_full()
                .min_h(px(0.))
                .relative()
                .overflow_hidden()
                .child(rows)
                .child(
                    Scrollbar::vertical(&self.commands.scroll)
                        .scrollbar_show(ScrollbarShow::Always),
                )
                .into_any_element()
        };

        let footer = h_flex()
            .w_full()
            .flex_none()
            .h(px(36.))
            .px(px(14.))
            .gap(px(18.))
            .border_t_1()
            .border_color(rgb(d::LINE_SUBTLE))
            .child(shortcut("↑ ↓  Navigate", cx))
            .child(shortcut("Enter  Select", cx))
            .child(shortcut("Esc  Close", cx));

        surface(
            page("Commands", 780., narrow).child(
                skin::panel()
                    .flex()
                    .flex_col()
                    .w_full()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .child(field)
                    .child(list)
                    .child(footer),
            ),
        )
    }

    pub(super) fn render_help(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let narrow = window.viewport_size().width < px(760.);
        let mut guides = v_flex().w_full().gap(px(8.)).flex_none();
        for (title, body, button, action) in [
            (
                "Organize a canvas",
                "Try selecting and moving nodes together with step-by-step guidance in the editor.",
                "Start tutorial",
                HubAction::Editor(EditorCommand::Tutorial),
            ),
            (
                "Canvas shortcuts",
                "Assign a key to any editor command listed in Commands. Change a binding or restore the defaults.",
                "Edit shortcuts",
                HubAction::Shortcuts,
            ),
            (
                "Run a function offline",
                "Add Clamp value, run the canvas and change its input to see a new result.",
                "Open library",
                HubAction::Library,
            ),
            (
                "Speak a workflow",
                "Choose a local speech model and start the mic. Review the text before sending it to a graph model.",
                "Dictate",
                HubAction::Dictate,
            ),
            (
                "Build from a plan",
                "Ask is read-only. Review the brief and authorize each Build before an agent can edit files or run commands.",
                "Review build",
                HubAction::ReviewBuild,
            ),
        ] {
            guides = guides.child(
                skin::panel()
                    .flex()
                    .flex_none()
                    .w_full()
                    .items_center()
                    .p(px(14.))
                    .gap(px(14.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .line_height(px(18.))
                                    .whitespace_normal()
                                    .text_color(rgb(d::SECONDARY))
                                    .child(body),
                            ),
                    )
                    .child(
                        skin::button(button, button, Tone::Secondary)
                            .tab_index(0)
                            .on_click(cx.listener(move |app, _, window, cx| {
                                app.run_hub_action(action, window, cx)
                            })),
                    ),
            );
        }
        let bindings = &self.editor.read(cx).shortcuts;
        let hints: Vec<_> = EditorCommand::ALL
            .iter()
            .copied()
            .map(|command| (command.label(), bindings.hint(command)))
            .filter(|(_, hint)| !hint.is_empty())
            .collect();
        let assigned: Vec<_> = hints
            .iter()
            .map(|(label, key)| (*label, key.as_str()))
            .collect();
        let keys = v_flex()
            .flex_1()
            .min_w(px(0.))
            .gap(px(15.))
            .child(keyboard_group(
                "In Looseleaf",
                &[
                    ("Commands", "Mod+K"),
                    ("Settings", "Mod+,"),
                    ("Help", "F1"),
                    ("Armed automation", "F9"),
                    ("Graph and chat", "Mod+1 / Mod+2"),
                    ("New chat", "Mod+N"),
                    ("Open graph", "Mod+O"),
                    ("Save graph as", "Mod+S"),
                    ("Review build", "Mod+B"),
                    ("Close or cancel", "Esc"),
                ],
                cx,
            ))
            .child(keyboard_group(
                "On the canvas",
                &[
                    ("Select, draw, erase, capture", "V / B / E / R"),
                    ("Toggle selection", "Shift+click"),
                    ("Box selection", "Shift+drag"),
                    ("Pan on empty canvas", "Drag"),
                    ("Tool wheel", "Space"),
                    ("Zoom in or out", "+ / −"),
                    ("Nudge selection", "Arrow keys"),
                    ("Fine nudge", "Shift+Arrow"),
                    ("Undo", "Mod+Z"),
                    ("Redo", "Mod+Shift+Z"),
                ],
                cx,
            ))
            .child(keyboard_group("Assigned canvas shortcuts", &assigned, cx));

        let tips = v_flex().flex_1().min_w(px(0.)).gap(px(12.)).child(guides)
            .child(div().text_size(px(12.5)).text_color(rgb(d::SECONDARY)).line_height(px(18.)).whitespace_normal()
                .child("Click the canvas before using letter shortcuts. Double-tapping a captured region sends it to the selected vision model."));
        let scroll = skin::pane_scroll("help-position", 0, window, cx);
        let content = div()
            .id("help-scroll")
            .track_scroll(&scroll)
            .w_full()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .w_full()
                    .items_start()
                    .gap(px(20.))
                    .pr(px(4.))
                    .when(narrow, |el| el.flex_col())
                    .child(tips.when(narrow, |el| el.flex_none().w_full()))
                    .child(keys.when(narrow, |el| el.flex_none().w_full())),
            );
        surface(
            page("Help and shortcuts", 1020., narrow).child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .child(content)
                    .child(Scrollbar::vertical(&scroll).scrollbar_show(ScrollbarShow::Scrolling)),
            ),
        )
    }
}

fn keyboard_group(title: &'static str, rows: &[(&'static str, &str)], cx: &App) -> Div {
    let mut group = v_flex().w_full().flex_none().child(
        div()
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .pb(px(6.))
            .child(title),
    );
    for &(label, keys) in rows {
        group = group.child(
            h_flex()
                .w_full()
                .justify_between()
                .gap(px(8.))
                .py(px(6.))
                .border_t_1()
                .border_color(rgb(d::LINE_SUBTLE))
                .child(div().text_size(px(12.5)).child(label))
                .child(shortcut(keys, cx)),
        );
    }
    group
}

#[cfg(test)]
mod tests {
    use super::{
        CanvasBook, Commands, EditorCommand, Graph, HubAction, Rc, Shortcuts, Store, catalog,
        search,
    };

    #[test]
    fn all_canvas_commands_are_searchable_once_and_show_the_current_binding() {
        let mut keys = Shortcuts::default();
        keys.bind(
            EditorCommand::Left,
            &gpui::Keystroke::parse("shift-i").unwrap(),
        )
        .unwrap();
        let entries = catalog(&Graph::starter(), None, &keys);
        for &command in EditorCommand::ALL {
            let action = HubAction::Editor(command);
            assert_eq!(entries.iter().filter(|e| e.action == action).count(), 1);
            let entry = &entries[search(&entries, command.label())[0]];
            assert_eq!(entry.action, action);
            assert_eq!(entry.shortcut, keys.hint(command));
        }
        for (query, expected) in [
            ("remap", HubAction::Shortcuts),
            ("tutorial", HubAction::Editor(EditorCommand::Tutorial)),
            ("auto layout", HubAction::Editor(EditorCommand::Auto)),
            ("snap to grid", HubAction::Editor(EditorCommand::Grid)),
        ] {
            assert_eq!(entries[search(&entries, query)[0]].action, expected);
        }
    }

    #[test]
    fn command_search_ranks_titles_and_matches_multiple_terms_and_aliases() {
        let entries = catalog(&Graph::starter(), None, &Shortcuts::default());
        let first = |query| entries[search(&entries, query)[0]].action;
        assert_eq!(first("  dIcTaTE  "), HubAction::Dictate);
        assert_eq!(first("whisper"), HubAction::Dictate);
        assert_eq!(first("usage"), HubAction::Supervision);
        assert_eq!(first("safe log"), HubAction::Supervision);
        assert_eq!(first("routing"), HubAction::Routing);
        assert_eq!(first("checkpoint"), HubAction::GitReview);
        assert_eq!(first("changelog"), HubAction::Updates);
        assert_eq!(first("setup"), HubAction::Setup);
        assert_eq!(first("BUILD review"), HubAction::ReviewBuild);
        assert_eq!(first("project folder"), HubAction::Workspace);
        assert!(matches!(first("node SLUG"), HubAction::Node(_)));
        assert!(search(&entries, "not-in-catalog-123").is_empty());
    }

    #[test]
    fn workspace_search_uses_saved_ids_and_distinguishes_access() {
        let data = tempfile::tempdir().unwrap();
        let workspace = tempfile::tempdir().unwrap();
        let store = Store::open_at(data.path()).unwrap();
        let mut book = CanvasBook::open(&store, workspace.path()).unwrap();
        let canvas = book.create_canvas("Café").unwrap();
        let ask = book.pin_action(canvas.id, None, "Read notes").unwrap();
        let build = book
            .pin_build_action(canvas.id, None, "Update notes")
            .unwrap();
        let entries = catalog(&Graph::new(), Some(&book), &Shortcuts::default());
        let first = |query| &entries[search(&entries, query)[0]];
        assert_eq!(first("CAFÉ").action, HubAction::Canvas(canvas.id));
        assert_eq!(first("pinned ask").action, HubAction::Pinned(ask.id));
        assert_eq!(first("build notes").action, HubAction::Pinned(build.id));
        assert_eq!(first("build notes").category, "Review Build");
    }

    #[test]
    fn command_navigation_wraps_resets_and_cannot_activate_stale_results() {
        let mut commands = Commands {
            entries: Rc::new(catalog(&Graph::new(), None, &Shortcuts::default())),
            ..Default::default()
        };
        commands.filter("");
        let first = commands.selection();
        commands.step(false);
        assert_eq!(commands.active, commands.entries.len() - 1);
        commands.step(true);
        assert_eq!(commands.selection(), first);
        commands.step(true);
        commands.filter("diagnostics");
        assert_eq!(commands.selection(), Some(HubAction::Diagnostics));
        commands.filter("zz-nothing");
        commands.step(false);
        assert!(commands.selection().is_none());
    }
}
