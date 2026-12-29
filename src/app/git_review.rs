//! Review Git output and the working files observed during an approved
//! build. A file is selected and confirmed against one specific checkpoint.
use super::*;
use crate::skin::{self, Tone};
use aero::supervision_git::{History, Repository, Review};
use chrome::col;
use ui::AeroStyled as _;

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
    notice: String,
    _scan: Option<Task<()>>,
    restoring: bool,
}

impl GitReview {
    fn select(&mut self, view: View, review: Option<Uuid>) {
        self.view = view;
        self.selected = review;
        self.file = None;
        self.confirm = false;
        self.notice.clear();
        self.page = 0;
    }
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(13.))
        .line_height(px(19.))
        .whitespace_normal()
        .text_color(col(d::SECONDARY))
        .child(text.into())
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
    cx: &Context<AeroApp>,
    f: impl Fn(&mut AeroApp, &mut Context<AeroApp>) + 'static,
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

fn pager(page: usize, count: usize, cx: &Context<AeroApp>) -> Div {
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

fn document(mut panel: Div, text: &str, page: usize, cx: &Context<AeroApp>) -> Div {
    let count = text.len().div_ceil(BYTES_PER_PAGE).max(1);
    let page = page.min(count - 1);
    if count > 1 {
        panel = panel.child(pager(page, count, cx));
    }
    let start = text.floor_char_boundary(page * BYTES_PER_PAGE);
    let end = text.floor_char_boundary(((page + 1) * BYTES_PER_PAGE).min(text.len()));
    panel.child(
        div()
            .w_full()
            .flex_none()
            .mono(cx)
            .text_size(px(12.))
            .line_height(px(18.))
            .whitespace_normal()
            .child(safe_text(&text[start..end])),
    )
}

impl AeroApp {
    pub(super) fn prepare_git_review(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.git_review;
        state.workspace = self.workspace.as_ref().map(|w| w.path.clone());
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
        let state = &mut self.git_review;
        let Some(path) = state.workspace.clone() else {
            return;
        };
        if !state.confirm
            || state.selected != Some(id)
            || state.file.as_ref().map(|(i, _)| *i) != Some(index)
            || self.workspace.as_ref().map(|w| &w.path) != Some(&path)
            || self.run.is_some()
        {
            return;
        }
        state.confirm = false;
        state.restoring = true;
        state.notice = "Checking the workspace…".into();
        let history = state.history.clone();
        let guard = self.autosave_gate.save_copy_guard();
        cx.spawn(async move |weak, cx| {
            let root = path.clone();
            let result = cx.background_spawn(async move {
                if let Some(review) = history.reviews(&root).iter().find(|r| r.id == id)
                    && let Some(change) = review.changes.get(index)
                    && guard.is_managed_path(&root.join(change.path()))
                {
                    anyhow::bail!("Aero manages this path. Use Project tools for recovery.");
                }
                history.restore(&root, id, index)
            }).await;
            let _ = weak.update(cx, |app, cx| {
                app.git_review.restoring = false;
                if app.hub == Some(Hub::GitReview) && app.git_review.workspace.as_ref() == Some(&path) {
                    app.git_review.notice = match result {
                        Ok(()) => "Restored the selected path. Other files and the index are unchanged.".into(),
                        Err(e) => e.to_string(),
                    };
                    app.scan_repository(cx);
                } else if result.is_err() {
                    app.error("Could not restore the selected file. Reopen Git and checkpoints to review it.", cx);
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_git_review(&self, cx: &Context<Self>) -> AnyElement {
        let state = &self.git_review;
        let mut body = div().flex().flex_col().gap(px(12.)).w_full();
        let title = "Git and checkpoints";
        let Some(root) = state
            .workspace
            .as_deref()
            .filter(|p| self.workspace.as_ref().is_some_and(|w| &w.path == p))
        else {
            return hub::content_page(
                "git-review",
                title,
                "Open a trusted workspace to inspect files and builds.",
                body,
            );
        };
        let mut tabs = row();
        for (label, view) in [
            ("Builds", View::Builds),
            ("Status", View::Status),
            ("Branches", View::Branches),
            ("Commits", View::Commits),
            ("Unstaged", View::Unstaged),
            ("Staged", View::Staged),
        ] {
            tabs = tabs.child(control(
                label,
                label,
                active(view == state.view),
                cx,
                move |a, _| a.git_review.select(view, a.git_review.selected),
            ));
        }
        body = body.child(tabs.child(control(
            "git-refresh",
            "Refresh",
            Tone::Secondary,
            cx,
            |a, cx| {
                a.git_review.confirm = false;
                a.git_review.notice.clear();
                a.git_review.page = 0;
                a.scan_repository(cx);
            },
        )));
        let mut panel = skin::panel()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(12.))
            .p(px(14.))
            .w_full();
        if !state.notice.is_empty() {
            panel = panel.child(note(state.notice.clone()));
        }
        panel = if state.view == View::Builds {
            let reviews = state.history.reviews(root);
            self.build_reviews(panel, &reviews, cx)
        } else {
            match &state.repo {
                None => panel.child(note("Reading local Git data…")),
                Some(Err(e)) => panel.child(note(e.clone())),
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
                    document(
                        panel.child(note(heading)),
                        if text.is_empty() { empty } else { text },
                        state.page,
                        cx,
                    )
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
            panel = panel.child(note(warning));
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
            panel = panel.child(note(format!("{:?}  ·  {summary}", change.path())));
            if change.restored() {
                controls = controls.child(note("Restored"));
            } else if review.warning.is_none() && self.run.is_none() && !state.restoring {
                let remove = change.created();
                if state.confirm {
                    panel = panel
                        .child(note(format!("Workspace  ·  {:?}", state.workspace.as_deref().unwrap())))
                        .child(note(if remove {
                            "Remove this new file? It may contain work added by someone else during the build."
                        } else {
                            "Restore the entire file to its pre-build contents? This also reverses concurrent edits made during the build."
                        }));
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
            return document(panel.child(controls), preview, state.page, cx);
        }
        panel = panel.child(note(format!(
            "Files listed  ·  {}     Skipped entries or folders  ·  {}\nAero keeps the last three builds in memory until exit. Review concurrent edits carefully.",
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
                    .child(
                        note(format!("{label}   {:?}", change.path()))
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
