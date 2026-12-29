//! Local start page. Reading metadata never opens a folder or runs its graph.
use super::*;
use crate::icons::{UiIcon, icon};
use crate::skin::{self, Tone};
use chrome::{button, col, hint};
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
use ui::AeroStyled as _;

fn heading(label: &'static str) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

fn secondary(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(col(d::SECONDARY))
        .child(text.into())
}

fn action(
    id: &'static str,
    name: &'static str,
    glyph: UiIcon,
    tone: Tone,
    target: HubAction,
    cx: &Context<AeroApp>,
) -> Stateful<Div> {
    button(id, name, Some((glyph, false)), tone, true, 32.)
        .tab_index(0)
        .on_click(cx.listener(move |app, _, w, cx| app.run_hub_action(target, w, cx)))
}

fn row(
    id: impl Into<ElementId>,
    glyph: UiIcon,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    end: UiIcon,
) -> Stateful<Div> {
    div()
        .id(id)
        .tab_index(0)
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .gap(px(12.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(7.))
        .cursor_pointer()
        .border_1()
        .border_color(transparent_black())
        .hover(|s| s.bg(col(d::HOVER)))
        .focus(|s| s.border_color(col(d::FOCUS)))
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
                .child(secondary(detail).truncate()),
        )
        .child(icon(end, 15., col(d::TERTIARY)))
}

fn counts(graph: &Graph) -> String {
    let n = graph.nodes().len();
    let e = graph.edges().len();
    let ink = graph.strokes().len();
    let mut text = format!(
        "{n} node{}   ·   {e} wire{}",
        if n == 1 { "" } else { "s" },
        if e == 1 { "" } else { "s" }
    );
    if ink > 0 {
        text.push_str(&format!(
            "   ·   {ink} stroke{}",
            if ink == 1 { "" } else { "s" }
        ));
    }
    text
}

// A small, bounded schematic of the actual graph. Only copy positions and
// pin relationships. Home never loads attachments or retains the graph.
fn schematic(graph: &Graph) -> impl IntoElement {
    let mut centers = HashMap::new();
    let mut min = (f32::MAX, f32::MAX);
    let mut max = (f32::MIN, f32::MIN);
    let nodes = graph
        .nodes()
        .iter()
        .take(128)
        .map(|node| {
            min = (min.0.min(node.x), min.1.min(node.y));
            max = (max.0.max(node.x), max.1.max(node.y));
            centers.insert(node.id, (node.x, node.y));
            (node.x, node.y, node.kind)
        })
        .collect::<Vec<_>>();
    let edges = graph
        .edges()
        .iter()
        .take(256)
        .filter_map(|edge| Some((*centers.get(&edge.from)?, *centers.get(&edge.to)?)))
        .collect::<Vec<_>>();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            if nodes.is_empty() || width < 48. || height < 32. {
                return;
            }
            let scale = ((width - 44.) / (max.0 - min.0 + 260.))
                .min((height - 24.) / (max.1 - min.1 + 132.))
                .min(0.25);
            // Old graphs allow all finite f32 coordinates. An extreme
            // span can overflow subtraction even though both ends are finite.
            if scale <= 0. {
                return;
            }
            let card = size(px((scale * 224.).max(5.)), px((scale * 108.).max(3.)));
            let center = |(x, y): (f32, f32)| {
                bounds.center()
                    + point(
                        px((x - (max.0 * 0.5 + min.0 * 0.5)) * scale),
                        px((y - (max.1 * 0.5 + min.1 * 0.5)) * scale),
                    )
            };
            let mut wires = PathBuilder::stroke(px(1.25));
            for &(from, to) in &edges {
                let (start, end) = (center(from), center(to));
                let middle = (start.x + end.x) * 0.5;
                wires.move_to(start);
                wires.cubic_bezier_to(end, point(middle, start.y), point(middle, end.y));
            }
            if let Ok(path) = wires.build() {
                window.paint_path(path, col(d::LINE_STRONG));
            }
            for &(x, y, kind) in &nodes {
                let origin = center((x, y)) - point(card.width * 0.5, card.height * 0.5);
                window.paint_quad(quad(
                    Bounds::new(origin, card),
                    px(4.).min(card.height * 0.3),
                    col(d::kind_soft(kind)),
                    px(1.),
                    col(d::kind_color(kind)),
                    BorderStyle::Solid,
                ));
                if card.width >= px(22.) {
                    let mark = origin + point(card.width * 0.16, card.height * 0.4);
                    window.paint_quad(fill(
                        Bounds::new(mark, size(card.width * 0.43, px(2.))),
                        col(d::kind_color(kind)),
                    ));
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

impl AeroApp {
    pub(super) fn render_home(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let narrow = window.viewport_size().width < px(810.);
        let scroll = skin::pane_scroll("home-position", 0, window, cx);
        let graph = self.editor.read(cx).graph();
        let title = self
            .canvas_book
            .as_ref()
            .map_or(self.graph_doc.title.as_str(), |b| b.active().name.as_str());
        let workspace = self
            .workspace
            .as_ref()
            .map_or("On this device", |ws| ws.name.as_str());
        let mut top = div().flex().items_center().gap(px(8.)).child(
            div()
                .flex_1()
                .text_size(px(if narrow { 21. } else { 26. }))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Home"),
        );
        if self.workspace.is_some() {
            top = top
                .child(
                    action(
                        "home-new",
                        "New graph",
                        UiIcon::FilePlus,
                        Tone::Secondary,
                        HubAction::NewGraph,
                        cx,
                    )
                    .tooltip(hint("Start over in the current canvas")),
                )
                .child(
                    action(
                        "home-open",
                        "Open graph…",
                        UiIcon::FolderOpen,
                        Tone::Secondary,
                        HubAction::OpenGraph,
                        cx,
                    )
                    .tooltip(hint("Load a graph file into the current canvas")),
                );
        }
        let mut resume = div().flex().items_center().gap(px(8.)).child(action(
            "home-graph",
            "Resume canvas",
            UiIcon::ArrowRight,
            Tone::Primary,
            HubAction::Graph,
            cx,
        ));
        if self.view == MainView::Tab(Tab::Chat) {
            resume = resume.child(action(
                "home-resume",
                "Resume chat",
                UiIcon::Chat,
                Tone::Secondary,
                HubAction::Resume,
                cx,
            ));
        }
        if self.graph_doc.error.is_some() {
            resume = resume.child(action(
                "home-rescue",
                "Save as…",
                UiIcon::Save,
                Tone::Secondary,
                HubAction::SaveAs,
                cx,
            ));
        }
        let document = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(
                div()
                    .mono(cx)
                    .text_size(px(11.5))
                    .text_color(col(d::SECONDARY))
                    .truncate()
                    .child(workspace.to_owned()),
            )
            .child(
                div()
                    .text_size(px(if narrow { 18. } else { 23. }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(title.to_owned()),
            )
            .child(secondary(counts(graph)))
            .when(self.graph_doc.error.is_some(), |s| {
                s.child(
                    secondary("Autosave failed. Save a copy to protect your work.")
                        .text_color(col(d::DANGER)),
                )
            })
            .child(resume.mt(px(10.)));
        let current = skin::panel()
            .p(px(if narrow { 14. } else { 22. }))
            .flex()
            .gap(px(18.))
            .items_center()
            .child(document)
            .when(!narrow && !graph.nodes().is_empty(), |s| {
                s.child(
                    div()
                        .relative()
                        .w(relative(0.39))
                        .h(px(128.))
                        .flex_none()
                        .bg(col(d::GRAPH))
                        .rounded(px(8.))
                        .child(schematic(graph)),
                )
            });

        let mut examples = skin::panel().flex().flex_col().p(px(4.));
        for (id, glyph, label, detail, target, end) in [
            (
                "home-clamp",
                UiIcon::Code,
                "Clamp value",
                "Try a numeric function offline.",
                HubAction::Clamp,
                UiIcon::Plus,
            ),
            (
                "home-reading",
                UiIcon::Note,
                "Daily reading plan",
                "Fetch news and papers when you run it.",
                HubAction::Reading,
                UiIcon::Plus,
            ),
            (
                "home-library",
                UiIcon::Box,
                "Browse library",
                "Choose a reusable node or function.",
                HubAction::Library,
                UiIcon::ChevronRight,
            ),
            (
                "home-dictate",
                UiIcon::Mic,
                "Dictate a workflow",
                "Record or type a plan and review the proposed graph.",
                HubAction::Dictate,
                UiIcon::ChevronRight,
            ),
        ] {
            examples = examples.child(
                row(id, glyph, label, detail, end)
                    .on_click(cx.listener(move |app, _, w, cx| app.run_hub_action(target, w, cx))),
            );
        }
        let column = || {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(8.))
                .when(!narrow, |s| s.flex_1())
        };
        let titles = || div().h(px(32.)).flex().items_center().justify_between();
        let quick = column()
            .child(titles().child(heading("Add to current canvas")))
            .child(examples);
        let mut recent = skin::panel().w_full().min_w_0().flex().flex_col().p(px(4.));
        if self.recents.is_empty() {
            recent = recent.child(div().w_full().p(px(14.)).child(secondary("Open a trusted folder for chats and named canvases. Your recent folders will appear here.").whitespace_normal()));
        }
        for (index, path) in self.recents.iter().take(8).enumerate() {
            let active = self.workspace.as_ref().is_some_and(|ws| ws.path == *path);
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            let path = path.clone();
            let item = row(
                ("home-recent", index),
                if active {
                    UiIcon::FolderOpen
                } else {
                    UiIcon::Folder
                },
                name.into_owned(),
                path.display().to_string(),
                if active {
                    UiIcon::Check
                } else {
                    UiIcon::ChevronRight
                },
            )
            .tooltip(hint(path.display().to_string()))
            .on_click(cx.listener(move |app, _, w, cx| {
                if active {
                    app.run_hub_action(HubAction::Graph, w, cx);
                } else {
                    app.close_hub(w, cx);
                    app.choose_recent_workspace(path.clone(), w, cx);
                }
            }));
            recent = recent.child(item);
        }
        let projects = column()
            .child(titles().child(heading("Recent workspaces")).child(action(
                "home-workspace",
                "Open folder…",
                UiIcon::FolderOpen,
                Tone::Secondary,
                HubAction::Workspace,
                cx,
            )))
            .child(recent)
            .child(
                action(
                    "home-projects",
                    "Project tools",
                    UiIcon::History,
                    Tone::Secondary,
                    HubAction::Projects,
                    cx,
                )
                .justify_start(),
            )
            .child(
                action(
                    "home-models",
                    "Choose agent model",
                    UiIcon::Model,
                    Tone::Quiet,
                    HubAction::Models,
                    cx,
                )
                .justify_start(),
            );
        let content = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .max_w(px(1000.))
            .gap(px(if narrow { 14. } else { 22. }))
            .py(px(if narrow { 14. } else { 32. }))
            .child(top)
            .child(current)
            .child(
                div()
                    .flex()
                    .gap(px(20.))
                    .when(narrow, |s| s.flex_col())
                    .child(projects)
                    .child(quick),
            );
        skin::shell()
            .relative()
            .size_full()
            .min_h_0()
            .child(
                div()
                    .id("home-scroll")
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .px(px(if narrow { 16. } else { 30. }))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(content),
            )
            .child(Scrollbar::vertical(&scroll).scrollbar_show(ScrollbarShow::Scrolling))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Graph, counts};
    #[test]
    fn home_counts_all_nodes_and_edges_without_running_a_graph() {
        assert_eq!(counts(&Graph::new()), "0 nodes   ·   0 wires");
        let starter = Graph::starter();
        assert_eq!(
            counts(&starter),
            format!(
                "{} nodes   ·   {} wires",
                starter.nodes().len(),
                starter.edges().len()
            )
        );
    }
}
