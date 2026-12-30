//! Review Git output and the working files observed during an approved
//! build. A file is selected and confirmed against one specific checkpoint.
use super::*;
use crate::icons::UiIcon;
use crate::skin::{self, Tone};
use chrome::col;
use hub::{caption as note, section_panel};
use looseleaf::supervision_git::{History, Repository, Review};
use ui::LooseleafStyled as _;

const FILES_PER_PAGE: usize = 20;
const BYTES_PER_PAGE: usize = 6000;

#[derive(Copy, Clone, Default, Eq, PartialEq)]
enum View {
    Builds,
    #[default]
    Status,
    Branches,
    Commits,
    Unstaged,
    Staged,
}

#[derive(Default)]
pub(super) struct GitReview {
    pub(super) history: History,
    repo: Option<Result<Repository, String>>,
    workspace: Option<PathBuf>,
    view: View,
    selected: Option<Uuid>,
    file: Option<(usize, String)>,
    confirm: bool,
    page: usize,
    notice: Option<(String, u32)>,
    _scan: Option<Task<()>>,
    restoring: bool,
}

impl GitReview {
    fn select(&mut self, view: View, review: Option<Uuid>) {
        self.view = view;
        self.selected = review;
        self.file = None;
        self.confirm = false;
        self.notice = None;
        self.page = 0;
    }
}

fn row() -> Div {
    div()
        .flex()
        .flex_none()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
}

fn control(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tone: Tone,
    cx: &Context<LooseleafApp>,
    f: impl Fn(&mut LooseleafApp, &mut Context<LooseleafApp>) + 'static,
) -> Stateful<Div> {
    skin::button(id, label, tone)
        .tab_index(0)
        .on_click(cx.listener(move |app, _, _, cx| {
            if app.hub == Some(Hub::GitReview) && !app.git_review.restoring {
                f(app, cx);
                cx.notify();
            }
        }))
}

fn active(yes: bool) -> Tone {
    if yes { Tone::Selected } else { Tone::Quiet }
}

fn pager(page: usize, count: usize, cx: &Context<LooseleafApp>) -> Div {
    row()
        .when(page > 0, |r| {
            r.child(control(
                "git-prev",
                "Previous",
                Tone::Secondary,
                cx,
                move |a, _| a.git_review.page = page - 1,
            ))
        })
        .child(note(format!("Page {} of {count}", page + 1)))
        .when(page + 1 < count, |r| {
            r.child(control(
                "git-next",
                "Next",
                Tone::Secondary,
                cx,
                move |a, _| a.git_review.page = page + 1,
            ))
        })
}

fn safe_text(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\n' => out.push(c),
            '\t' => out.push_str("    "),
            _ if c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') =>
            {
                out.extend(c.escape_default())
            }
            _ => out.push(c),
        }
    }
    out
}

fn diff_color(line: &str) -> Option<u32> {
    if line.starts_with("--- ") || line.starts_with("+++ ") || line.starts_with("@@ ") {
        Some(d::TERTIARY)
    } else if line.starts_with('+') {
        Some(d::SUCCESS)
    } else if line.starts_with('-') {
        Some(d::DANGER)
    } else {
        None
    }
}

// Match only true line starts. Byte pagination can split a line, and
// escaping controls can change offsets in the rendered text.
fn diff_highlights(
    display: &str,
    starts_line: bool,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut highlights = Vec::new();
    let mut offset = 0;
    for line in display.split_inclusive('\n') {
        let next = offset + line.len();
        if (offset != 0 || starts_line)
            && let Some(color) = diff_color(line)
        {
            highlights.push((offset..next, HighlightStyle::color(col(color))));
        }
        offset = next;
    }
    highlights
}

fn document(mut panel: Div, text: &str, state: &GitReview, cx: &Context<LooseleafApp>) -> Div {
    let count = text.len().div_ceil(BYTES_PER_PAGE).max(1);
    let page = state.page.min(count - 1);
    if count > 1 {
        panel = panel.child(pager(page, count, cx));
    }
    let start = text.floor_char_boundary(page * BYTES_PER_PAGE);
    let end = text.floor_char_boundary(((page + 1) * BYTES_PER_PAGE).min(text.len()));
    let slice = &text[start..end];
    let display = safe_text(slice.strip_suffix('\n').unwrap_or(slice));
    let highlights = if matches!(state.view, View::Builds | View::Staged | View::Unstaged) {
        diff_highlights(&display, start == 0 || text.as_bytes()[start - 1] == b'\n')
    } else {
        Vec::new()
    };
    panel.child(
        skin::well()
            .w_full()
            .flex_none()
            .p(px(d::SPACE_2))
            .mono(cx)
            .text_size(px(d::FONT_SECONDARY))
            .line_height(px(18.))
            .whitespace_normal()
            .child(StyledText::new(display).with_highlights(highlights)),
    )
}

impl LooseleafApp {
    pub(super) fn prepare_git_review(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.git_review;
        state.workspace = self.workspace.active().map(|w| w.path.clone());
        let current = state
            .workspace
            .as_deref()
            .and_then(|p| state.history.reviews(p).first().map(|r| r.id));
        state.select(
            if current.is_some() {
                View::Builds
            } else {
                View::Status
            },
            current,
        );
        self.scan_repository(cx);
    }

    fn scan_repository(&mut self, cx: &mut Context<Self>) {
        self.git_review.repo = None;
        let Some(path) = self.git_review.workspace.clone() else {
            return;
        };
        self.git_review._scan = Some(cx.spawn(async move |weak, cx| {
            let result = cx
                .background_spawn(
                    async move { Repository::inspect(&path).map_err(|e| e.to_string()) },
                )
                .await;
            let _ = weak.update(cx, |app, cx| {
                app.git_review.repo = Some(result);
                cx.notify();
            });
        }));
    }

    fn restore_build_file(&mut self, id: Uuid, index: usize, cx: &mut Context<Self>) {
        let running = self.is_running();
        let state = &mut self.git_review;
        let Some(path) = state.workspace.clone() else {
            return;
        };
        if !state.confirm
            || state.selected != Some(id)
            || state.file.as_ref().map(|(i, _)| *i) != Some(index)
            || self.workspace.active().map(|w| &w.path) != Some(&path)
            || running
        {
            return;
        }
        state.confirm = false;
        state.restoring = true;
        state.notice = Some(("Checking the workspace…".into(), d::SECONDARY));
        let history = state.history.clone();
        let guard = self.document.copy_guard();
        cx.spawn(async move |weak, cx| {
            let root = path.clone();
            let result = cx.background_spawn(async move {
                if let Some(review) = history.reviews(&root).iter().find(|r| r.id == id)
                    && let Some(change) = review.changes.get(index)
                    && guard.is_managed_path(&root.join(change.path()))
                {
                    anyhow::bail!("Looseleaf manages this path. Use Project tools for recovery.");
                }
                history.restore(&root, id, index)
            }).await;
            let _ = weak.update(cx, |app, cx| {
                app.git_review.restoring = false;
                if app.hub == Some(Hub::GitReview) && app.git_review.workspace.as_ref() == Some(&path) {
                    app.git_review.notice = Some(match result {
                        Ok(()) => ("Restored the selected path. Other files and the index are unchanged.".into(), d::SUCCESS),
                        Err(e) => (e.to_string(), d::DANGER),
                    });
                    app.scan_repository(cx);
                } else if result.is_err() {
                    app.error("Could not restore the selected file. Reopen Git and checkpoints to review it.", cx);
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_git_review(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let state = &self.git_review;
        let mut body = div().flex().flex_col().gap(px(12.)).w_full();
        let title = "Git and checkpoints";
        let Some(root) = state
            .workspace
            .as_deref()
            .filter(|p| self.workspace.active().is_some_and(|w| &w.path == p))
        else {
            return hub::content_page(
                "git-review",
                title,
                "Open a trusted workspace to inspect files and builds.",
                body,
            );
        };
        let compact = window.viewport_size().width < px(620.);
        let mut tabs = row();
        for (label, view) in [
            ("Builds", View::Builds),
            ("Status", View::Status),
            ("Branches", View::Branches),
            ("Commits", View::Commits),
            ("Unstaged", View::Unstaged),
            ("Staged", View::Staged),
        ] {
            tabs = tabs.child(
                control(label, label, active(view == state.view), cx, move |a, _| {
                    a.git_review.select(view, a.git_review.selected)
                })
                .when(compact, |button| button.px(px(d::SPACE_2))),
            );
        }
        let refresh = if compact {
            skin::icon_button(
                "git-refresh",
                UiIcon::Refresh,
                Tone::Secondary,
                !state.restoring,
            )
            .size(px(d::BUTTON_HEIGHT))
            .tooltip(chrome::hint("Refresh repository"))
        } else {
            chrome::button(
                "git-refresh",
                "Refresh",
                Some((UiIcon::Refresh, false)),
                Tone::Secondary,
                !state.restoring,
                d::BUTTON_HEIGHT,
            )
        };
        body = body.child(tabs.child(div().flex_1()).child(refresh.when(
            !state.restoring,
            |button| {
                button.tab_index(0).on_click(cx.listener(|app, _, _, cx| {
                    if app.hub == Some(Hub::GitReview) && !app.git_review.restoring {
                        app.git_review.confirm = false;
                        app.git_review.notice = None;
                        app.git_review.page = 0;
                        app.scan_repository(cx);
                        cx.notify();
                    }
                }))
            },
        )));
        let mut panel = section_panel();
        if let Some((notice, color)) = &state.notice {
            panel = panel.child(note(notice.clone()).text_color(col(*color)));
        }
        panel = if state.view == View::Builds {
            let reviews = state.history.reviews(root);
            self.build_reviews(panel, &reviews, cx)
        } else {
            match &state.repo {
                None => panel.child(note("Reading local Git data…")),
                Some(Err(e)) => panel.child(note(e.clone()).text_color(col(d::WARNING))),
                Some(Ok(repo)) => {
                    let (heading, text, empty) = match state.view {
                        View::Status => (
                            "Index and working tree · ?? marks untracked paths",
                            &repo.status,
                            "No changes.",
                        ),
                        View::Branches => (
                            "Local branches and remote references · * marks the current branch",
                            &repo.branches,
                            "No branches yet.",
                        ),
                        View::Commits => (
                            "Latest 30 commits affecting this folder",
                            &repo.commits,
                            "No commits for this folder.",
                        ),
                        View::Unstaged => (
                            "Working tree compared with the index",
                            &repo.unstaged,
                            "No unstaged diff.",
                        ),
                        View::Staged => {
                            ("Index compared with HEAD", &repo.staged, "No staged diff.")
                        }
                        View::Builds => unreachable!(),
                    };
                    let panel = panel.child(hub::section_title(heading));
                    if text.is_empty() {
                        panel.child(note(empty))
                    } else {
                        document(panel, text, state, cx)
                    }
                }
            }
        };
        hub::content_page(
            "git-review",
            title,
            "Inspect local Git data or restore an individual build change. No fetch, reset or checkout.",
            body.child(panel),
        )
    }

    fn build_reviews(&self, mut panel: Div, reviews: &[Arc<Review>], cx: &Context<Self>) -> Div {
        let state = &self.git_review;
        let Some(review) = reviews
            .iter()
            .find(|r| Some(r.id) == state.selected)
            .or_else(|| reviews.first())
        else {
            return panel.child(note("No completed builds here this session. Each approved build starts with a file checkpoint."));
        };
        let mut builds = row();
        for (i, r) in reviews.iter().enumerate() {
            let id = r.id;
            builds = builds.child(control(
                ("git-build", i),
                format!("{} · {}", r.time.format("%H:%M:%S"), r.changes.len()),
                active(id == review.id),
                cx,
                move |a, _| a.git_review.select(View::Builds, Some(id)),
            ));
        }
        let id = review.id;
        panel = panel.child(builds);
        if let Some(warning) = review.warning {
            panel = panel.child(note(warning).text_color(col(d::WARNING)));
        }
        if state.selected == Some(id)
            && let Some((index, preview)) = &state.file
        {
            let index = *index;
            let change = &review.changes[index];
            let mut controls = row().child(control(
                "git-back",
                "All files",
                Tone::Secondary,
                cx,
                move |app, _| {
                    app.git_review.select(View::Builds, Some(id));
                    app.git_review.page = index / FILES_PER_PAGE;
                },
            ));
            let summary = if review.originals_only {
                "Original only".to_owned()
            } else {
                change.description()
            };
            panel = panel.child(
                note(format!("{:?}  ·  {summary}", change.path()))
                    .mono(cx)
                    .text_color(col(d::TEXT)),
            );
            if change.restored() {
                controls = controls.child(note("Restored").text_color(col(d::SUCCESS)));
            } else if review.warning.is_none() && self.active_run().is_none() && !state.restoring {
                let remove = change.created();
                if state.confirm {
                    panel = panel
                        .child(note(format!("Workspace  ·  {:?}", state.workspace.as_deref().unwrap())))
                        .child(note(if remove {
                            "Remove this new file? It may contain work added by someone else during the build."
                        } else {
                            "Restore the entire file to its pre-build contents? This also reverses concurrent edits made during the build."
                        }).text_color(col(d::WARNING)));
                    controls = controls
                        .child(control(
                            "git-cancel",
                            "Cancel",
                            Tone::Secondary,
                            cx,
                            |a, _| a.git_review.confirm = false,
                        ))
                        .child(control(
                            "git-confirm",
                            if remove {
                                "Confirm removal"
                            } else {
                                "Confirm restore"
                            },
                            Tone::Destructive,
                            cx,
                            move |a, cx| a.restore_build_file(id, index, cx),
                        ));
                } else {
                    controls = controls.child(control(
                        "git-restore",
                        if remove {
                            "Remove file"
                        } else {
                            "Restore file"
                        },
                        Tone::DangerOutline,
                        cx,
                        |a, _| a.git_review.confirm = true,
                    ));
                }
            }
            return document(panel.child(controls), preview, state, cx);
        }
        panel = panel.child(note(format!(
            "Files listed  ·  {}     Skipped entries or folders  ·  {}\nLooseleaf keeps the last three builds in memory until exit. Review concurrent edits carefully.",
            review.changes.len(), review.skipped
        )));
        let count = review.changes.len().div_ceil(FILES_PER_PAGE).max(1);
        let page = state.page.min(count - 1);
        if count > 1 {
            panel = panel.child(pager(page, count, cx));
        }
        for (index, change) in review
            .changes
            .iter()
            .enumerate()
            .skip(page * FILES_PER_PAGE)
            .take(FILES_PER_PAGE)
        {
            let label = if review.originals_only {
                "Original"
            } else if change.restored() {
                "Restored"
            } else {
                change.kind()
            };
            let selected = Arc::clone(review);
            panel = panel.child(
                row()
                    .border_t_1()
                    .border_color(col(d::LINE_SUBTLE))
                    .pt(px(d::SPACE_2))
                    .child(note(label).w(px(68.)))
                    .child(
                        note(format!("{:?}", change.path()))
                            .mono(cx)
                            .text_color(col(d::TEXT))
                            .flex_1()
                            .min_w(px(170.)),
                    )
                    .child(control(
                        ("review-change", index),
                        "Review",
                        Tone::Secondary,
                        cx,
                        move |a, _| {
                            a.git_review.select(View::Builds, Some(id));
                            a.git_review.file = Some((index, selected.changes[index].preview()));
                        },
                    )),
            );
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{d, diff_color, diff_highlights, safe_text};

    #[test]
    fn diff_highlights_follow_escaped_text_and_skip_partial_lines() {
        let text = safe_text("+continued\n--- a/á\n+++ b/á\n-\t☃\n+\u{202e}é\n unchanged");
        let spans = diff_highlights(&text, false);
        let lines: Vec<_> = spans
            .iter()
            .map(|(range, _)| &text[range.clone()])
            .collect();
        assert_eq!(
            lines,
            ["--- a/á\n", "+++ b/á\n", "-    ☃\n", "+\\u{202e}é\n"]
        );
        assert_eq!(diff_color(lines[0]), Some(d::TERTIARY));
        assert_eq!(diff_color(lines[1]), Some(d::TERTIARY));
        assert_eq!(diff_color(lines[2]), Some(d::DANGER));
        assert_eq!(diff_color(lines[3]), Some(d::SUCCESS));
    }
}
