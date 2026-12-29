//! First-run and utility pages share one window with the active document.
//! They never own or replace the editor, chat draft or workspace.
use super::*;
use crate::icons::{UiIcon, icon};
use crate::skin::{self, Appearance, Tone};
use chrome::{button, col, hint};
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Hub {
    Setup,
    Home,
    Projects,
    Automation,
    Routing,
    Updates,
    GitReview,
    Supervision,
    Settings,
    Diagnostics,
    Commands,
    Help,
    Shortcuts,
    Activity,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum HubAction {
    Home,
    Projects,
    Automation,
    Routing,
    Updates,
    GitReview,
    Supervision,
    Resume,
    Workspace,
    Models,
    Dictate,
    Library,
    Reading,
    Clamp,
    Settings,
    Diagnostics,
    Help,
    Setup,
    Activity,
    Graph,
    Chat,
    OpenGraph,
    SaveAs,
    ReviewBuild,
    NewChat,
    Shortcuts,
    Editor(crate::editor::EditorCommand),
    Node(crate::graph::NodeId),
    Canvas(Uuid),
    Pinned(Uuid),
    NewGraph,
    Memory,
}

impl HubAction {
    fn page(self) -> Option<Hub> {
        Some(match self {
            Self::Home => Hub::Home,
            Self::Projects => Hub::Projects,
            Self::Automation => Hub::Automation,
            Self::Routing => Hub::Routing,
            Self::Updates => Hub::Updates,
            Self::GitReview => Hub::GitReview,
            Self::Supervision => Hub::Supervision,
            Self::Settings => Hub::Settings,
            Self::Diagnostics => Hub::Diagnostics,
            Self::Help => Hub::Help,
            Self::Shortcuts => Hub::Shortcuts,
            Self::Setup => Hub::Setup,
            Self::Activity => Hub::Activity,
            _ => return None,
        })
    }
}

#[derive(Default)]
pub(super) struct Activity(VecDeque<(u64, BannerKind, String)>);

impl Activity {
    // Banners can contain project paths or provider errors. Keep a bounded
    // session history only and never include it in a diagnostic export.
    pub(super) fn record(&mut self, kind: BannerKind, text: &str) {
        let mut summary = text.chars().take(1024).collect::<String>();
        if summary.len() < text.len() {
            summary.push('…');
        }
        if self.0.len() == 48 {
            self.0.pop_back();
        }
        self.0.push_front((chrome::now_ms(), kind, summary));
    }
}

fn shortcut(key: &str, m: Modifiers) -> Option<Hub> {
    if m == Modifiers::default() && key == "f1" {
        return Some(Hub::Help);
    }
    if !m.secondary() || m.number_of_modifiers() != 1 {
        return None;
    }
    match key {
        "k" => Some(Hub::Commands),
        "," | "comma" => Some(Hub::Settings),
        _ => None,
    }
}

impl AeroApp {
    pub(super) fn install_hub_keys(&self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |event, w, cx| {
            let Some(entity) = weak.upgrade() else { return };
            let app = entity.read(cx);
            if app.modal.is_some()
                || app.rail_dialog_open(cx)
                || app.store.is_none()
                || app.workspace_menu_open
                || app.canvas_menu_open
                || !matches!(app.view, MainView::Tab(_))
            {
                return;
            }
            if app.hub == Some(Hub::Shortcuts)
                && let Some(command) = app.recorder.active
            {
                // Capture before app bindings, including Review Build, can fire.
                cx.stop_propagation();
                let stroke = event.keystroke.clone();
                w.defer(cx, move |_, cx| {
                    entity.update(cx, |app, cx| app.capture_shortcut(command, &stroke, cx));
                });
                return;
            }
            let key = event.keystroke.key.as_str();
            let modifiers = event.keystroke.modifiers;
            let active = app.hub;
            let page = shortcut(key, modifiers);
            let esc = key == "escape" && active.is_some();
            let command = active == Some(Hub::Commands)
                && app.commands.search_focused(w, cx)
                && !modifiers.modified()
                && matches!(key, "up" | "down" | "enter");
            if !(esc || command || page.is_some() && active != Some(Hub::Setup)) {
                return;
            }
            cx.stop_propagation();
            let key = key.to_string();
            w.defer(cx, move |w, cx| {
                entity.update(cx, |app, cx| {
                    if app.hub != active || app.modal.is_some() || app.rail_dialog_open(cx) {
                        return;
                    }
                    if command {
                        app.command_key(&key, w, cx);
                    } else if esc || active == page {
                        app.dismiss_hub(w, cx);
                    } else if let Some(page) = page {
                        app.open_hub(page, w, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn hub_available(&self, cx: &App) -> bool {
        self.store.is_some()
            && self.modal.is_none()
            && !self.rail_dialog_open(cx)
            && matches!(self.view, MainView::Tab(_))
            && !self.is_canvas_op_busy()
            && !self.is_transition_busy()
            && !self.is_action_busy()
            && !self.build_preview_pending
            && (self.view != MainView::Tab(Tab::Graph) || self.editor.read(cx).can_leave_canvas())
    }

    pub(super) fn open_hub(&mut self, page: Hub, w: &mut Window, cx: &mut Context<Self>) {
        if !self.hub_available(cx) {
            return;
        }
        self.canvas_menu_open = false;
        self.workspace_menu_open = false;
        self.narrow_rail_open = false;
        self.chat_render.close_history();
        self.automation.dismiss_review();
        self.projects = Default::default();
        self.hub = Some(page);
        self.recorder = Default::default();
        self.commands = Default::default();
        self.focus_handle.focus(w);
        match page {
            Hub::Projects => self.prepare_projects(w, cx),
            Hub::Automation => self.prepare_automation(w, cx),
            Hub::GitReview => self.prepare_git_review(cx),
            Hub::Commands => self.prepare_commands(w, cx),
            Hub::Diagnostics => self.refresh_diagnostics(cx),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn close_hub(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.automation.dismiss_review();
        self.projects = Default::default();
        self.hub = None;
        self.recorder = Default::default();
        self.commands = Default::default();
        self.focus_active_panel_in(w, cx);
        cx.notify();
    }

    fn dismiss_hub(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.hub == Some(Hub::Setup) {
            self.finish_setup(w, cx);
        } else {
            self.close_hub(w, cx);
        }
    }

    pub(super) fn run_hub_action(
        &mut self,
        action: HubAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.hub_available(cx) {
            return;
        }
        if let Some(page) = action.page() {
            self.open_hub(page, w, cx);
            return;
        }
        self.close_hub(w, cx);
        use HubAction as A;
        match action {
            A::Resume => (),
            A::Workspace => self.choose_workspace_folder(w, cx),
            A::Memory => self.open_memory_dialog(w, cx),
            A::Models => self.open_picker(w, cx),
            A::Dictate => self.open_dictate(w, cx),
            A::Chat => self.request_tab(Tab::Chat, w, cx),
            A::NewChat => self.on_new_chat_action(&NewChatShortcut, w, cx),
            A::Pinned(id) => self.begin_run_action(id, w, cx),
            _ => {
                self.request_tab(Tab::Graph, w, cx);
                if self.view != MainView::Tab(Tab::Graph) {
                    return;
                }
                match action {
                    A::NewGraph
                        if self.workspace.is_none()
                            && !self.local_draft_loaded
                            && *self.editor.read(cx).graph() == Graph::starter() =>
                    {
                        self.editor
                            .update(cx, |editor, cx| editor.apply_proposal(Graph::new(), w, cx));
                    }
                    A::NewGraph => self.new_graph_flow(w, cx),
                    A::OpenGraph => self.open_graph_file(w, cx),
                    A::SaveAs => self.save_graph_as(w, cx),
                    A::ReviewBuild => self.on_build_shortcut(&BuildGraphShortcut, w, cx),
                    A::Library => self.open_library(None, cx),
                    A::Node(id) => self.reveal_canvas_node(id, w, cx),
                    A::Canvas(id) => self.select_canvas(id, w, cx),
                    A::Editor(command) => self.editor.update(cx, |e, cx| e.command(command, w, cx)),
                    A::Reading | A::Clamp => {
                        let placed = self.editor.update(cx, |e, cx| {
                            if action == A::Reading {
                                e.place_daily_reader(w, cx)
                            } else {
                                let node = library::example();
                                e.place_template(
                                    &node,
                                    None,
                                    library::example_inputs(&node, None),
                                    w,
                                    cx,
                                )
                            }
                        });
                        match placed {
                            Err(e) => self.error(format!("Could not add the example. {e}"),cx),
                            Ok(()) => self.activity.record(BannerKind::Success, if action == A::Clamp {
                                "Added Clamp value to the canvas. Run it with 15 and then 7 to compare results."
                            } else {
                                "Added Daily reading plan. Fetch & run requests the public feeds."
                            }),
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn render_hub(
        &mut self,
        page: Hub,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = w.viewport_size().width < px(690.);
        let mut nav = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(14.))
            .h(px(48.))
            .border_b_1()
            .border_color(col(d::LINE))
            .bg(col(d::SHELL))
            .child(chrome::brand_mark())
            .when(!compact || page == Hub::Setup, |s| {
                s.child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .mr(px(12.))
                        .child("Aero"),
                )
            });
        if page != Hub::Setup {
            for (i, (label, glyph, target)) in [
                ("Home", UiIcon::Graph, Hub::Home),
                ("Commands", UiIcon::Search, Hub::Commands),
                ("Settings", UiIcon::Settings, Hub::Settings),
                ("Activity", UiIcon::History, Hub::Activity),
                ("Help", UiIcon::Info, Hub::Help),
            ]
            .into_iter()
            .enumerate()
            {
                let tone = if target == page {
                    Tone::Selected
                } else {
                    Tone::Quiet
                };
                let id = ("hub-nav", i);
                let btn = if compact {
                    skin::icon_button(id, glyph, tone, true).tooltip(hint(label))
                } else {
                    button(id, label, Some((glyph, false)), tone, true, 30.)
                };
                nav = nav.child(
                    btn.tab_index(0)
                        .on_click(cx.listener(move |app, _, w, cx| app.open_hub(target, w, cx))),
                );
            }
        }
        nav = nav.child(div().flex_1()).child(
            skin::button(
                "close-hub",
                if page == Hub::Setup {
                    "Skip setup"
                } else {
                    "Close"
                },
                Tone::Secondary,
            )
            .tab_index(0)
            .tooltip(hint("Return to your work  ·  Esc"))
            .on_click(cx.listener(|app, _, w, cx| app.dismiss_hub(w, cx))),
        );
        let body = match page {
            Hub::Home => self.render_home(w, cx),
            Hub::Projects => self.render_projects(cx),
            Hub::Automation => self.render_automation(cx),
            Hub::GitReview => self.render_git_review(cx),
            Hub::Supervision => self.supervision_page(cx),
            Hub::Updates => self.render_updates(cx),
            Hub::Routing => content_page(
                "role-routes",
                "Model routing",
                "Pin a model to a role or follow the model picker. Pins apply across workspaces.",
                self.routing_page(cx),
            ),
            Hub::Setup => self.render_setup(w, cx),
            Hub::Commands => self.render_commands(w, cx),
            Hub::Help => self.render_help(w, cx),
            Hub::Shortcuts => self.shortcuts_page(cx),
            Hub::Diagnostics => self.render_diagnostics(w, cx),
            Hub::Settings => self.settings_page(w, cx),
            Hub::Activity => self.activity_page(cx),
        };
        skin::shell()
            .flex()
            .flex_col()
            .size_full()
            .tab_group()
            .child(nav)
            .child(div().flex_1().min_h_0().overflow_hidden().child(body))
            .into_any_element()
    }
}

pub(super) fn content_page(
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    body: Div,
) -> AnyElement {
    div()
        .id(id)
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(14.))
                .w_full()
                .max_w(px(810.))
                .p(px(20.))
                .child(
                    div()
                        .text_size(px(24.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(col(d::SECONDARY))
                        .child(subtitle),
                )
                .child(body),
        )
        .into_any_element()
}

fn row(
    label: &'static str,
    note: impl Into<SharedString>,
    control: impl IntoElement,
    stacked: bool,
) -> Div {
    div()
        .flex()
        .w_full()
        .flex_none()
        .gap(px(12.))
        .py(px(14.))
        .px(px(16.))
        .border_b_1()
        .border_color(col(d::LINE_SUBTLE))
        .when(stacked, |s| s.flex_col().items_start())
        .when(!stacked, |s| s.items_center())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .min_w_0()
                .when(!stacked, |s| s.flex_1())
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(col(d::SECONDARY))
                        .whitespace_normal()
                        .child(note.into()),
                ),
        )
        .child(control)
}

fn choice(id: &'static str, label: &'static str, selected: bool) -> Stateful<Div> {
    skin::button(
        id,
        label,
        if selected {
            Tone::Selected
        } else {
            Tone::Quiet
        },
    )
    .tab_index(0)
}

impl AeroApp {
    fn settings_page(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let compact = window.viewport_size().width < px(625.);
        let panel = || skin::panel().flex().flex_none().flex_col().w_full();
        let mut modes = div().flex().flex_none().gap(px(2.));
        for (id, mode, label) in [
            ("settings-system", Appearance::System, "System"),
            ("settings-light", Appearance::Light, "Light"),
            ("settings-dark", Appearance::Dark, "Dark"),
        ] {
            modes = modes.child(choice(id, label, skin::appearance() == mode).on_click(
                cx.listener(move |app, _, w, cx| {
                    if let Err(err) = skin::set_appearance(mode, w, cx) {
                        app.error(format!("Could not save appearance. {err}"), cx);
                    }
                    cx.notify();
                }),
            ));
        }
        let mut start = div().flex().flex_none().gap(px(2.));
        for (id, label, home) in [
            ("start-graph", "Canvas", false),
            ("start-home", "Home", true),
        ] {
            start = start.child(
                choice(id, label, self.start_home() == home)
                    .on_click(cx.listener(move |app, _, _, cx| app.set_start_home(home, cx))),
            );
        }
        let link = |label: &'static str, action: HubAction| {
            button(
                label,
                label,
                Some((UiIcon::ChevronRight, true)),
                Tone::Secondary,
                true,
                32.,
            )
            .tab_index(0)
            .on_click(cx.listener(move |app, _, w, cx| app.run_hub_action(action, w, cx)))
        };
        let model = if self.model.id.trim().is_empty() {
            "Choose a provider for chat, builds and workflow proposals.".to_string()
        } else {
            format!(
                "{}  ·  {}",
                source_title(&self.model.source),
                model_display_label(&self.model)
            )
        };
        let mut work = panel()
            .child(row(
                "Model",
                model,
                link("Choose model", HubAction::Models),
                compact,
            ))
            .child(row(
                "Model routing",
                "Choose models for individual roles, discover local servers and test inference.",
                link("Model routing", HubAction::Routing),
                compact,
            ))
            .child(row(
                "Speech recognition",
                "Manage local models, downloads and CPU or GPU preferences in Dictate.",
                link("Open Dictate", HubAction::Dictate),
                compact,
            ));
        if self.workspace.is_some() {
            work = work
                .child(row(
                    "Git and checkpoints",
                    "Inspect this workspace and review files changed during builds.",
                    link("Review changes", HubAction::GitReview),
                    compact,
                ))
                .child(row(
                    "Automation",
                    "Review native operations and manage background jobs for this canvas.",
                    link("Open automation", HubAction::Automation),
                    compact,
                ))
                .child(row(
                    "Workspace memory",
                    "Review the context included in requests for this project.",
                    link("Edit memory", HubAction::Memory),
                    compact,
                ));
        } else {
            work = work.child(row(
                "Workspace",
                "Choose a trusted folder for project memory, chat and builds.",
                link("Choose folder", HubAction::Workspace),
                compact,
            ));
        }
        let body = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                panel()
                    .child(row(
                        "Appearance",
                        "Follow the system theme or use a fixed appearance.",
                        modes,
                        compact,
                    ))
                    .child(row(
                        "On launch",
                        "Aero restores your work with either option.",
                        start,
                        compact,
                    )),
            )
            .child(work)
            .child(
                panel()
                    .child(row(
                        "Diagnostics",
                        "Check storage, speech and installed providers.",
                        link("Run checks", HubAction::Diagnostics),
                        compact,
                    ))
                    .child(row(
                        "Aero updates",
                        "Check for a stable release and read the changelog.",
                        link("Updates", HubAction::Updates),
                        compact,
                    ))
                    .child(row(
                        "Keyboard shortcuts",
                        "Change canvas keys or restore their defaults.",
                        link("Edit shortcuts", HubAction::Shortcuts),
                        compact,
                    ))
                    .child(row(
                        "Setup and privacy",
                        "Revisit how local workflows, agents and permissions work.",
                        link("Replay setup", HubAction::Setup),
                        compact,
                    )),
            );
        content_page(
            "settings-page",
            "Settings",
            "Changes to appearance and startup are saved on this device.",
            body,
        )
    }

    fn activity_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div().flex().flex_col().gap(px(8.));
        body = body.child(row(
            "Agent tasks",
            "Live tool events, usage and a safe session log.",
            skin::button("activity-tasks", "Open tasks", Tone::Secondary)
                .tab_index(0)
                .on_click(cx.listener(|app, _, w, cx| app.open_hub(Hub::Supervision, w, cx))),
            false,
        ));
        if self.activity.0.is_empty() {
            body = body.child(
                skin::well()
                    .p(px(20.))
                    .text_size(px(14.))
                    .child("No messages yet."),
            );
        } else {
            body = body.child(
                div().flex().justify_end().child(
                    skin::button("clear-activity", "Clear activity", Tone::Secondary)
                        .tab_index(0)
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.activity.0.clear();
                            app.dismiss_banner(cx);
                        })),
                ),
            );
        }
        for (when, kind, text) in &self.activity.0 {
            let (glyph, tone, label) = match kind {
                BannerKind::Error => (UiIcon::Warning, d::DANGER, "Error"),
                BannerKind::Success => (UiIcon::Check, d::SUCCESS, "Completed"),
                BannerKind::Info => (UiIcon::Info, d::SECONDARY, "Update"),
            };
            body = body.child(
                skin::panel()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .p(px(14.))
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_color(col(tone))
                            .text_size(px(12.))
                            .child(icon(glyph, 14., col(tone)))
                            .child(label)
                            .child(div().flex_1())
                            .child(chrome::relative_time(*when)),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .whitespace_normal()
                            .child(text.clone()),
                    ),
            );
        }
        content_page(
            "activity-page",
            "Activity",
            "Recent messages in this window. Closing Aero clears the list.",
            body,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Activity, BannerKind, Hub, Modifiers, shortcut};
    #[test]
    fn history_is_bounded_newest_first_and_handles_multibyte_text() {
        let mut history = Activity::default();
        for i in 0..100 {
            history.record(BannerKind::Info, &i.to_string());
        }
        history.record(BannerKind::Error, &"Å".repeat(2000));
        assert_eq!(history.0.len(), 48);
        assert_eq!(history.0[1].2, "99");
        assert_eq!(history.0[0].2.chars().count(), 1025);
        assert!(history.0[0].2.ends_with('…'));
    }

    #[test]
    fn shortcuts_leave_plain_keys_and_modified_chords_alone() {
        let mut m = Modifiers::default();
        assert_eq!(shortcut("k", m), None);
        assert_eq!(shortcut("f1", m), Some(Hub::Help));
        if cfg!(target_os = "macos") {
            m.platform = true;
        } else {
            m.control = true;
        }
        assert_eq!(shortcut("k", m), Some(Hub::Commands));
        assert_eq!(shortcut(",", m), Some(Hub::Settings));
        m.shift = true;
        assert_eq!(shortcut("k", m), None);
    }
}
