//! First-run and utility pages share one window with the active document.
//! They never own or replace the editor, chat draft or workspace.
use super::*;
use crate::icons::{UiIcon, icon};
use crate::skin::{self, Appearance, Tone};
use chrome::{button, col, hint};
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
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

impl Hub {
    fn section(self) -> Self {
        match self {
            Self::GitReview => Self::Supervision,
            Self::Diagnostics | Self::Updates | Self::Routing => Self::Settings,
            Self::Shortcuts => Self::Help,
            other => other,
        }
    }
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

impl LooseleafApp {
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
        // Transient feedback from the previous view remains in Activity.
        // Keep persistent errors visible until they are acknowledged.
        if self
            .banner
            .as_ref()
            .is_some_and(|b| b.kind != BannerKind::Error)
        {
            self.banner = None;
        }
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
                        if self.workspace.active().is_none()
                            && !self.document.local_draft_loaded()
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
        let width = w.viewport_size().width;
        let compact = width < px(780.);
        let mut nav = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(d::SPACE_1))
            .px(px(d::SPACE_4))
            .h(px(48.))
            .border_b_1()
            .border_color(col(d::LINE))
            .bg(col(d::SHELL))
            .child(chrome::brand_mark())
            .when(!compact || page == Hub::Setup, |s| {
                s.child(section_title("Looseleaf"))
            });
        if page != Hub::Setup {
            let divider = || {
                div()
                    .flex_none()
                    .mx(px(d::SPACE_2))
                    .w(px(1.))
                    .h(px(20.))
                    .bg(col(d::LINE))
            };
            nav = nav.child(divider());
            for (label, glyph, target) in [
                ("Home", UiIcon::Home, Hub::Home),
                ("Project tools", UiIcon::Folder, Hub::Projects),
                ("Automation", UiIcon::Code, Hub::Automation),
                ("Agent tasks", UiIcon::Terminal, Hub::Supervision),
                ("Commands", UiIcon::Search, Hub::Commands),
                ("Settings", UiIcon::Settings, Hub::Settings),
                ("Activity", UiIcon::History, Hub::Activity),
                ("Help", UiIcon::Info, Hub::Help),
            ] {
                if target == Hub::Commands {
                    nav = nav.child(div().flex_1());
                }
                let tone = if target == page.section() {
                    Tone::Selected
                } else {
                    Tone::Quiet
                };
                let utility = matches!(
                    target,
                    Hub::Commands | Hub::Settings | Hub::Activity | Hub::Help
                );
                let id = ("hub-nav", target as usize);
                let btn = if compact || (utility && width < px(d::COMPACT_WIDTH)) {
                    skin::icon_button(id, glyph, tone, true)
                        .size(px(d::BUTTON_HEIGHT))
                        .tooltip(hint(label))
                } else {
                    button(
                        id,
                        label,
                        Some((glyph, false)),
                        tone,
                        true,
                        d::BUTTON_HEIGHT,
                    )
                };
                nav = nav.child(btn.tab_index(0).on_click(cx.listener(move |app, _, w, cx| {
                    if app.hub != Some(target) {
                        app.open_hub(target, w, cx)
                    }
                })));
            }
            nav = nav.child(divider());
        } else {
            nav = nav.child(div().flex_1());
        }
        let close = if page == Hub::Setup {
            skin::button("close-hub", "Skip setup", Tone::Secondary)
        } else {
            skin::icon_button("close-hub", UiIcon::Close, Tone::Quiet, true)
                .size(px(d::BUTTON_HEIGHT))
        };
        nav = nav.child(
            close
                .tab_index(0)
                .tooltip(hint("Return to your work  ·  Esc"))
                .on_click(cx.listener(|app, _, w, cx| app.dismiss_hub(w, cx))),
        );
        let body = match page {
            Hub::Home => self.render_home(w, cx),
            Hub::Projects => self.render_projects(cx),
            Hub::Automation => self.render_automation(cx),
            Hub::GitReview => self.render_git_review(w, cx),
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
            Hub::Settings => self.settings_page(cx),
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

pub(super) fn section_title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(col(d::TEXT))
        .child(text.into())
}

pub(super) fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(d::FONT_SECONDARY))
        .line_height(px(18.))
        .text_color(col(d::SECONDARY))
        .whitespace_normal()
        .child(text.into())
}

pub(super) fn section_panel() -> Div {
    skin::panel()
        .flex()
        .flex_col()
        .flex_none()
        .w_full()
        .p(px(d::SPACE_4))
        .gap(px(d::SPACE_3))
}

#[derive(IntoElement)]
struct ContentPage {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    body: Div,
}

impl RenderOnce for ContentPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = skin::pane_scroll(self.id, 0, window, cx);
        let compact =
            window.viewport_size().width < px(650.) || window.viewport_size().height < px(560.);
        let content = div()
            .flex()
            .flex_col()
            .flex_none()
            // A definite width lets GPUI wrap long text on the first layout pass,
            // including when the page is narrower than the window.
            .w(window.viewport_size().width.min(px(810.)))
            .px(px(if compact { d::SPACE_4 } else { d::SPACE_5 }))
            .pt(px(if compact { d::SPACE_4 } else { 28. }))
            .pb(px(d::SPACE_5))
            .gap(px(if compact { d::SPACE_3 } else { d::SPACE_5 }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(d::SPACE_1_5))
                    .child(
                        div()
                            .text_size(px(if compact { 20. } else { 24. }))
                            .line_height(px(if compact { 26. } else { 34. }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.title),
                    )
                    .child(
                        div()
                            .text_size(px(d::FONT_BODY))
                            .line_height(px(20.))
                            .whitespace_normal()
                            .text_color(col(d::SECONDARY))
                            .child(self.subtitle),
                    ),
            )
            .child(self.body);
        div()
            .relative()
            .size_full()
            .min_h_0()
            .child(
                div()
                    .id(self.id)
                    .size_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .track_scroll(&scroll)
                    .child(content),
            )
            .child(Scrollbar::vertical(&scroll).scrollbar_show(ScrollbarShow::Scrolling))
    }
}

pub(super) fn content_page(
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    body: Div,
) -> AnyElement {
    ContentPage {
        id,
        title,
        subtitle,
        body,
    }
    .into_any_element()
}

pub(super) fn navigation_row(
    id: impl Into<ElementId>,
    glyph: UiIcon,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    end: UiIcon,
) -> Stateful<Div> {
    div()
        .id(id)
        .tab_index(0)
        .flex_none()
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .gap(px(12.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(d::RADIUS_CONTROL))
        .cursor_pointer()
        .border_1()
        .border_color(transparent_black())
        .hover(|s| s.bg(col(d::HOVER)))
        .active(|s| s.bg(col(d::RAISED)))
        .focus(|s| s.border_color(col(d::FOCUS)).shadow(skin::focus_ring()))
        .child(icon(glyph, 17., col(d::TEXT)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(title.into()),
                )
                .child(caption(detail).w_full().truncate()),
        )
        .child(icon(end, 15., col(d::TERTIARY)))
}

fn preference(label: &'static str, control: Div) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .gap(px(d::SPACE_3))
        .py(px(10.))
        .px(px(d::SPACE_4))
        .child(
            div()
                .text_size(px(d::FONT_BODY))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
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
            Tone::Secondary
        },
    )
    .tab_index(0)
}

impl LooseleafApp {
    fn settings_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let panel = || {
            skin::panel()
                .flex()
                .flex_none()
                .flex_col()
                .w_full()
                .p(px(d::SPACE_1))
        };
        let mut modes = div().flex().flex_none().gap(px(d::SPACE_1));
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
        let mut start = div().flex().flex_none().gap(px(d::SPACE_1));
        for (id, label, home) in [
            ("start-graph", "Canvas", false),
            ("start-home", "Home", true),
        ] {
            start = start.child(
                choice(id, label, self.start_home() == home)
                    .on_click(cx.listener(move |app, _, _, cx| app.set_start_home(home, cx))),
            );
        }
        let link = |glyph, label: &'static str, detail: &str, action| {
            navigation_row(label, glyph, label, detail.to_owned(), UiIcon::ChevronRight)
                .on_click(cx.listener(move |app, _, w, cx| app.run_hub_action(action, w, cx)))
        };
        let model = if self.models.model.id.trim().is_empty() {
            "Choose a provider and default model.".to_owned()
        } else {
            chrome::model_description(
                source_title(&self.models.model.source),
                &model_display_label(&self.models.model),
            )
        };
        let work = if self.workspace.active().is_some() {
            panel()
                .child(link(
                    UiIcon::History,
                    "Git and checkpoints",
                    "Inspect files and review changes from builds.",
                    HubAction::GitReview,
                ))
                .child(link(
                    UiIcon::Code,
                    "Automation",
                    "Review permissions and manage jobs for this canvas.",
                    HubAction::Automation,
                ))
                .child(link(
                    UiIcon::Note,
                    "Workspace memory",
                    "Edit the context sent with requests for this project.",
                    HubAction::Memory,
                ))
        } else {
            panel().child(link(
                UiIcon::FolderOpen,
                "Open workspace",
                "Choose a trusted folder for project memory, chat and builds.",
                HubAction::Workspace,
            ))
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(d::SPACE_3))
            .child(
                skin::panel()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .child(preference("Appearance", modes))
                    .child(chrome::hairline())
                    .child(preference("Open on launch", start)),
            )
            .child(
                panel()
                    .child(link(
                        UiIcon::Model,
                        "Choose model",
                        &model,
                        HubAction::Models,
                    ))
                    .child(link(
                        UiIcon::Graph,
                        "Model routing",
                        "Assign models to roles or test a local server.",
                        HubAction::Routing,
                    ))
                    .child(link(
                        UiIcon::Mic,
                        "Speech recognition",
                        "Manage speech models and device preferences in Dictate.",
                        HubAction::Dictate,
                    )),
            )
            .child(work)
            .child(
                panel()
                    .child(link(
                        UiIcon::Info,
                        "Diagnostics",
                        "Check storage, speech and installed providers.",
                        HubAction::Diagnostics,
                    ))
                    .child(link(
                        UiIcon::Refresh,
                        "Looseleaf updates",
                        "Check for a stable release and read the changelog.",
                        HubAction::Updates,
                    ))
                    .child(link(
                        UiIcon::Keyboard,
                        "Keyboard shortcuts",
                        "Change canvas keys or restore their defaults.",
                        HubAction::Shortcuts,
                    ))
                    .child(link(
                        UiIcon::Lock,
                        "Replay setup",
                        "Review privacy, tools and first steps.",
                        HubAction::Setup,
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
        let mut body = section_panel().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title("This session"))
                .when(!self.activity.0.is_empty(), |s| {
                    s.child(
                        skin::button("clear-activity", "Clear activity", Tone::Secondary)
                            .tab_index(0)
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.activity.0.clear();
                                app.dismiss_banner(cx);
                            })),
                    )
                }),
        );
        if self.activity.0.is_empty() {
            body = body.child(caption("No messages yet."));
        }
        for (when, kind, text) in &self.activity.0 {
            let (glyph, tone, label) = match kind {
                BannerKind::Error => (UiIcon::Warning, d::DANGER, "Error"),
                BannerKind::Success => (UiIcon::Check, d::SUCCESS, "Completed"),
                BannerKind::Info => (UiIcon::Info, d::SECONDARY, "Update"),
            };
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .border_t_1()
                    .border_color(col(d::LINE_SUBTLE))
                    .pt(px(d::SPACE_3))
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
            "Looseleaf clears these messages when you close the window.",
            div()
                .flex()
                .flex_col()
                .gap(px(d::SPACE_3))
                .child(body)
                .child(
                    skin::panel()
                        .flex()
                        .flex_col()
                        .w_full()
                        .p(px(d::SPACE_1))
                        .child(
                            navigation_row(
                                "activity-tasks",
                                UiIcon::Terminal,
                                "Agent tasks",
                                "View tool events, usage and the session log.",
                                UiIcon::ChevronRight,
                            )
                            .on_click(
                                cx.listener(|app, _, w, cx| app.open_hub(Hub::Supervision, w, cx)),
                            ),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Activity, BannerKind, Hub, Modifiers, shortcut};
    #[test]
    fn nested_tools_keep_their_navigation_section_selected() {
        for (page, section) in [
            (Hub::GitReview, Hub::Supervision),
            (Hub::Routing, Hub::Settings),
            (Hub::Diagnostics, Hub::Settings),
            (Hub::Updates, Hub::Settings),
            (Hub::Shortcuts, Hub::Help),
        ] {
            assert_eq!(page.section(), section);
            assert_eq!(section.section(), section);
        }
    }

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
