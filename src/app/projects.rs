//! Project tools share the native Home shell. All imports are staged until
//! the user adds copies. A workspace change drops every staged operation.
mod search;
use super::*;
use crate::icons::{UiIcon, icon};
use crate::skin::{self, Tone};
use gpui_component::input::Input;
use hub::{caption, section_panel};
use looseleaf::canvases::projects::{self, ProjectSettings, Revision, Transfer, Variables};
use search::{Destination, Hit};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Recovery,
    Transfer,
    Profiles,
    Search,
    Images,
}

#[derive(Default)]
pub(super) struct Projects {
    page: Page,
    fields: Option<[Entity<InputState>; 3]>,
    points: Vec<(String, Revision)>,
    hits: Vec<Hit>,
    additional: Option<PathBuf>,
    preview: Option<Arc<Transfer>>,
    message: String,
    remove: Option<usize>,
    job: Option<Task<()>>,
    _query: Option<Subscription>,
}

enum Work {
    List,
    Include,
    Snapshot,
    Remove(Revision),
    Recover(Revision),
    Find(String),
    Connect,
    Export,
    Import,
    Publish(PathBuf),
    Receive(PathBuf),
}

enum ResultPage {
    Points(Vec<(String, Revision)>, Option<PathBuf>),
    Hits(Vec<Hit>, String),
    Preview(Transfer),
    Connected(PathBuf),
    Done(String),
}

const MAX_FIELD_BYTES: usize = 256 * 1024;

fn parse_variables(text: &str) -> anyhow::Result<Variables> {
    // GPUI only supports per-keystroke validation on single-line fields.
    anyhow::ensure!(
        text.len() <= MAX_FIELD_BYTES,
        "Profile variables exceed 256 KiB."
    );
    let mut vars = Variables::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            anyhow::bail!("Use name=value on line {}.", index + 1)
        };
        anyhow::ensure!(
            vars.insert(key.trim().into(), value.into()).is_none(),
            "Duplicate variable on line {}.",
            index + 1
        );
    }
    Ok(vars)
}

fn fields(
    settings: &ProjectSettings,
    w: &mut Window,
    cx: &mut Context<LooseleafApp>,
) -> [Entity<InputState>; 3] {
    let vars = settings
        .variables()
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut field = |value: String, placeholder: &'static str, multi: bool| {
        cx.new(|cx| {
            let input = InputState::new(w, cx).placeholder(placeholder);
            if multi {
                input.multi_line(true)
            } else {
                input.validate(|s, _| s.len() <= MAX_FIELD_BYTES)
            }
            .default_value(value)
        })
    };
    [
        field(settings.active.clone(), "Profile name", false),
        field(vars, "days=7\ncity=Stockholm", true),
        field(
            String::new(),
            "Search saved projects, chats and functions",
            false,
        ),
    ]
}

fn line() -> Div {
    div()
        .flex()
        .w_full()
        .items_center()
        .flex_wrap()
        .gap(px(6.))
        .flex_none()
}
fn item(title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .min_w(px(120.))
        .overflow_hidden()
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .child(title.into()),
        )
        .child(caption(detail).truncate())
}
fn control(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tone: Tone,
    cx: &Context<LooseleafApp>,
    f: impl Fn(&mut LooseleafApp, &mut Window, &mut Context<LooseleafApp>) + 'static,
) -> Stateful<Div> {
    skin::button(id, label, tone)
        .tab_index(0)
        .on_click(cx.listener(move |app, _, w, cx| {
            if app.projects.job.is_none() && app.hub == Some(Hub::Projects) {
                f(app, w, cx);
                cx.notify();
            }
        }))
}

impl LooseleafApp {
    pub(super) fn prepare_projects(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let inputs = fields(&self.project_settings, w, cx);
        self.projects._query =
            Some(
                cx.subscribe_in(&inputs[2], w, |app, _, event: &InputEvent, w, cx| {
                    if app.projects.page == Page::Search {
                        match event {
                            InputEvent::PressEnter { secondary: false }
                                if app.projects.job.is_none() =>
                            {
                                app.find_projects(w, cx)
                            }
                            InputEvent::Change => {
                                app.projects.hits.clear();
                                app.projects.message.clear();
                            }
                            _ => return,
                        }
                        cx.notify();
                    }
                }),
            );
        self.projects.fields = Some(inputs);
        self.project_work(Work::List, w, cx);
    }

    fn save_profile(&mut self, next: ProjectSettings, w: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.workspace.book() else {
            return;
        };
        match book.save_project_settings(&self.project_settings, &next) {
            Ok(()) => {
                if next.variables() != self.project_settings.variables() {
                    self.editor
                        .update(cx, |e, _| e.set_run_variables(next.variables()));
                }
                self.projects.remove = None;
                if next.active != self.project_settings.active
                    || next.profiles != self.project_settings.profiles
                {
                    let [name, variables, _] = fields(&next, w, cx);
                    if let Some([old_name, old_vars, _]) = &mut self.projects.fields {
                        *old_name = name;
                        *old_vars = variables;
                    }
                }
                self.project_settings = next;
                self.projects.message = "Workspace settings saved.".into();
            }
            Err(e) => self.projects.message = e.to_string(),
        }
    }

    fn apply_profile_fields(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let [key, vars, _] = self.projects.fields.as_ref().unwrap();
        let key = key.read(cx).value().trim().to_owned();
        let mut next = self.project_settings.clone();
        if key != next.active && next.profiles.contains_key(&key) {
            self.projects.message =
                "This profile exists. Select it first to edit its values.".into();
            return;
        }
        match parse_variables(&vars.read(cx).value()) {
            Ok(values) => {
                next.profiles.insert(key.clone(), values);
                next.active = key;
                self.save_profile(next, w, cx);
            }
            Err(e) => self.projects.message = e.to_string(),
        }
    }

    fn remove_profile(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.projects.remove.is_none() {
            self.projects.remove = Some(0);
            return;
        }
        let mut next = self.project_settings.clone();
        next.profiles.remove(&next.active);
        let Some(first) = next.profiles.keys().next() else {
            return;
        };
        next.active = first.clone();
        self.save_profile(next, w, cx);
    }

    fn find_projects(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let text = self.projects.fields.as_ref().unwrap()[2]
            .read(cx)
            .value()
            .to_string();
        self.project_work(Work::Find(text), w, cx);
    }

    fn project_work(&mut self, work: Work, w: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let book = self.workspace.book().cloned();
        let mut paths = self.recents.clone();
        let mut additional = self.projects.additional.clone();
        let guard = self.document.copy_guard();
        let current = matches!(work, Work::Snapshot | Work::Export | Work::Publish(_))
            .then(|| self.editor.read(cx).graph().clone());
        self.projects.message = "Working…".into();
        self.projects.remove = None;
        self.projects.job = Some(cx.spawn_in(w, async move |weak, cx| {
            let dialog = rfd::AsyncFileDialog::new().add_filter("Looseleaf project", &["json"]);
            let file = match &work {
                Work::Import => dialog.pick_file().await,
                Work::Export => {
                    dialog
                        .set_file_name("looseleaf-project.json")
                        .save_file()
                        .await
                }
                Work::Connect | Work::Include => dialog.pick_folder().await,
                Work::Receive(dir) => dialog.set_directory(dir).pick_file().await,
                _ => None,
            }
            .map(|f| f.path().to_owned());
            let result: anyhow::Result<ResultPage> = cx
                .background_spawn(async move {
                    let workspace = || {
                        book.as_ref()
                            .ok_or_else(|| anyhow::anyhow!("Choose a workspace first."))
                    };
                    if matches!(work, Work::Include)
                        && let Some(path) = file.as_ref()
                    {
                        additional = Some(persist::validate_workspace_folder(path)?);
                    }
                    if let Some(path) = &additional
                        && !paths.contains(path)
                    {
                        paths.insert(0, path.clone());
                    }
                    match work {
                        Work::Find(query) => Ok(ResultPage::Hits(
                            search::find(&store, &paths, &query),
                            query,
                        )),
                        Work::Recover(point) => Ok(ResultPage::Preview(Transfer(vec![(
                            "Recovered canvas".into(),
                            point.read()?,
                        )]))),
                        Work::Snapshot | Work::Include | Work::List | Work::Remove(_) => {
                            match work {
                                Work::Remove(point) => point.delete()?,
                                Work::Snapshot => {
                                    workspace()?.snapshot(current.as_ref().unwrap())?
                                }
                                _ => (),
                            }
                            let mut points = vec![];
                            for path in &paths {
                                let name = persist::workspace_display_name(path);
                                let labels = projects::inventory(&store, path).unwrap_or_default();
                                for p in projects::revisions(&store, path).unwrap_or_default() {
                                    let title = labels
                                        .iter()
                                        .find(|(c, _)| c.id == p.canvas)
                                        .map(|(c, _)| c.name.clone())
                                        .unwrap_or_else(|| p.canvas.to_string()[..8].into());
                                    points.push((format!("{name}  /  {title}"), p));
                                }
                            }
                            points.sort_by_key(|(_, p)| std::cmp::Reverse(p.time_ms));
                            Ok(ResultPage::Points(points, additional))
                        }
                        Work::Import | Work::Receive(_) => match file {
                            Some(path) => Ok(ResultPage::Preview(Transfer::load(&path)?)),
                            None => Ok(ResultPage::Done(String::new())),
                        },
                        Work::Connect => match file {
                            Some(path) => {
                                anyhow::ensure!(
                                    !guard.is_managed_path(&path),
                                    "Choose a folder outside Looseleaf’s private store."
                                );
                                Ok(ResultPage::Connected(crate::disk::canonicalize(path)?))
                            }
                            None => Ok(ResultPage::Done(String::new())),
                        },
                        Work::Export | Work::Publish(_) => {
                            let path = match work {
                                Work::Publish(dir) => {
                                    anyhow::ensure!(
                                        dir.is_dir() && crate::disk::canonicalize(&dir)? == dir,
                                        "Reconnect the sync folder before publishing."
                                    );
                                    dir.join(format!(
                                        "looseleaf-{}-{}.json",
                                        chrono::Utc::now().format("%Y%m%d-%H%M%S"),
                                        Uuid::new_v4()
                                    ))
                                }
                                _ => match file {
                                    Some(path) => path,
                                    None => return Ok(ResultPage::Done(String::new())),
                                },
                            };
                            anyhow::ensure!(
                                !guard.is_managed_path(&path),
                                "Choose a location outside Looseleaf’s private store."
                            );
                            workspace()?.export_project(current.as_ref().unwrap(), &path)?;
                            Ok(ResultPage::Done(format!(
                                "Backup written to {}",
                                path.display()
                            )))
                        }
                    }
                })
                .await;
            let _ = weak.update_in(cx, |app, w, cx| {
                let p = &mut app.projects;
                p.job = None;
                p.message.clear();
                match result {
                    Ok(ResultPage::Points(points, additional)) => {
                        p.points = points;
                        if p.additional != additional {
                            p.hits.clear();
                        }
                        p.additional = additional;
                    }
                    Ok(ResultPage::Hits(hits, query)) => {
                        if p.fields
                            .as_ref()
                            .is_none_or(|f| f[2].read(cx).value().as_ref() != query)
                        {
                            cx.notify();
                            return;
                        }
                        p.message = match hits.len() {
                            0 => "No matches found.".into(),
                            1 => "1 result".into(),
                            100 => "Showing the first 100 matches.".into(),
                            n => format!("{n} results"),
                        };
                        p.hits = hits;
                    }
                    Ok(ResultPage::Preview(batch)) => p.preview = Some(Arc::new(batch)),
                    Ok(ResultPage::Done(message)) => p.message = message,
                    Ok(ResultPage::Connected(path)) => app.save_profile(
                        ProjectSettings {
                            sync_folder: Some(path),
                            ..app.project_settings.clone()
                        },
                        w,
                        cx,
                    ),
                    Err(e) => p.message = format!("Could not complete this operation. {e}"),
                }
                cx.notify();
            });
        }));
    }

    fn open_hit(&mut self, dest: &Destination, w: &mut Window, cx: &mut Context<Self>) {
        let active = |path: &PathBuf| self.workspace.active().is_some_and(|ws| &ws.path == path);
        match dest {
            Destination::Library => self.run_hub_action(HubAction::Library, w, cx),
            Destination::Chat(path, id) if active(path) => {
                self.run_hub_action(HubAction::Chat, w, cx);
                self.switch_chat(*id, w, cx);
            }
            Destination::Canvas(path, id) if active(path) => {
                self.run_hub_action(HubAction::Canvas(*id), w, cx)
            }
            Destination::Workspace(path)
            | Destination::Chat(path, _)
            | Destination::Canvas(path, _) => {
                self.close_hub(w, cx);
                self.choose_recent_workspace(path.clone(), w, cx);
            }
        }
    }

    pub(super) fn render_projects(&self, cx: &Context<Self>) -> AnyElement {
        let p = &self.projects;
        let settings = &self.project_settings;
        let mut tabs = line();
        for (label, page) in [
            ("Recovery", Page::Recovery),
            ("Transfer", Page::Transfer),
            ("Profiles", Page::Profiles),
            ("Search", Page::Search),
            ("Images", Page::Images),
        ] {
            tabs = tabs.child(control(
                label,
                label,
                if page == p.page {
                    Tone::Selected
                } else {
                    Tone::Quiet
                },
                cx,
                move |a, w, c| {
                    if page == Page::Search
                        && let Some([_, _, query]) = &a.projects.fields
                    {
                        query.update(c, |field, c| field.focus(w, c));
                    }
                    a.projects.page = page;
                    a.projects.remove = None;
                    a.projects.message.clear();
                    a.projects.preview = None;
                },
            ));
        }
        let mut body = div().flex().flex_col().w_full().gap(px(14.)).child(tabs);
        if !p.message.is_empty() {
            body = body.child(caption(p.message.clone()));
        }
        let mut panel = section_panel();
        let has_workspace = self.workspace.book().is_some();
        if let Some(transfer) = &p.preview {
            let warning = "This import adds new canvases and keeps existing canvases and permissions intact. Review Lua before running it.";
            panel = panel.child(caption(warning));
            let batch = transfer.clone();
            panel = panel.child(
                line()
                    .when(has_workspace, |l| {
                        l.child(control(
                            "restore-project",
                            "Add copies",
                            Tone::Primary,
                            cx,
                            move |a, w, c| {
                                a.run_hub_action(HubAction::Graph, w, c);
                                a.restore_transfer(batch.clone(), w, c);
                            },
                        ))
                    })
                    .child(control(
                        "cancel-import",
                        "Cancel",
                        Tone::Secondary,
                        cx,
                        |a, _, _| a.projects.preview = None,
                    )),
            );
            for (title, graph) in &transfer.0 {
                panel = panel.child(line().child(item(
                    title.clone(),
                    format!(
                            "{} nodes  ·  {} wires  ·  {} images  ·  {} Lua nodes",
                            graph.node_count(),
                            graph.edges().len(),
                            graph.images().len(),
                            graph
                                .nodes()
                                .iter()
                                .filter(|n| n.blueprint.is_some())
                                .count()
                        ),
                )));
            }
        } else if !has_workspace && !matches!(p.page, Page::Images | Page::Search) {
            let hint = "Open a workspace to continue. To recover a damaged workspace, open another folder and add copies from Recovery.";
            panel = panel.child(caption(hint)).child(line().child(control(
                "choose-project",
                "Open workspace",
                Tone::Primary,
                cx,
                |a, w, c| a.run_hub_action(HubAction::Workspace, w, c),
            )));
        } else {
            let [name, vars, query] = p.fields.as_ref().expect("prepared before rendering");
            match p.page {
                Page::Recovery => {
                    let label = if settings.rolling {
                        "Disable rolling saves"
                    } else {
                        "Enable rolling saves"
                    };
                    let actions = line()
                        .child(control(
                            "snapshot",
                            "Save snapshot",
                            Tone::Primary,
                            cx,
                            |a, w, c| a.project_work(Work::Snapshot, w, c),
                        ))
                        .child(control("rolling", label, Tone::Secondary, cx, |a, w, c| {
                            let mut next = a.project_settings.clone();
                            next.rolling = !next.rolling;
                            a.save_profile(next, w, c);
                        }))
                        .child(control(
                            "refresh-points",
                            "Refresh",
                            Tone::Quiet,
                            cx,
                            |a, w, c| a.project_work(Work::List, w, c),
                        ));
                    let limits = "Snapshots keep the current canvas, including inputs and images. Rolling saves keep up to 10 changed saves per workspace within 256 MiB. Turning them off leaves existing copies intact.";
                    panel = panel.child(actions).child(caption(limits)).child(
                        line()
                            .gap(px(d::SPACE_3))
                            .child(hub::section_title("Recovery points").line_height(px(18.)))
                            .child(caption("Restore a copy as a new canvas in this workspace.")),
                    );
                    if p.points.is_empty() {
                        panel = panel.child(caption("No recovery points yet."));
                    }
                    for (i, (label, r)) in p.points.iter().enumerate() {
                        let date = chrono::DateTime::from_timestamp_millis(r.time_ms)
                            .map(|d| {
                                d.with_timezone(&chrono::Local)
                                    .format("%b %d, %Y  %H:%M:%S")
                                    .to_string()
                            })
                            .unwrap_or_default();
                        let kind = if r.automatic { "Auto" } else { "Snapshot" };
                        let read = r.clone();
                        let delete = r.clone();
                        let confirm = p.remove == Some(i);
                        panel = panel.child(
                            line()
                                .child(item(
                                    label.clone(),
                                    format!("{kind}  ·  {date}  ·  {} KiB", r.bytes.div_ceil(1024)),
                                ))
                                .child(control(
                                    ("recover", i),
                                    "Review",
                                    Tone::Secondary,
                                    cx,
                                    move |a, w, c| {
                                        a.project_work(Work::Recover(read.clone()), w, c)
                                    },
                                ))
                                .child(control(
                                    ("remove", i),
                                    if confirm { "Confirm delete" } else { "Delete" },
                                    Tone::DangerOutline,
                                    cx,
                                    move |a, w, c| {
                                        if confirm {
                                            a.project_work(Work::Remove(delete.clone()), w, c)
                                        } else {
                                            a.projects.remove = Some(i);
                                        }
                                    },
                                )),
                        );
                    }
                }
                Page::Transfer => {
                    let scope = "Back up every canvas in this workspace, including code, saved inputs, images and ink. The JSON file is readable by anyone with access. Chats, profile values and pinned actions stay local.";
                    let sync = "Optional folder sync uses a shared or synced folder you control. Publish sends a new, separate backup there. Receive lets you review a file before adding copies. Nothing syncs in the background.";
                    panel = panel
                        .child(caption(scope))
                        .child(
                            line()
                                .child(control(
                                    "export-project",
                                    "Export backup…",
                                    Tone::Primary,
                                    cx,
                                    |a, w, c| a.project_work(Work::Export, w, c),
                                ))
                                .child(control(
                                    "import-project",
                                    "Review backup…",
                                    Tone::Secondary,
                                    cx,
                                    |a, w, c| a.project_work(Work::Import, w, c),
                                )),
                        )
                        .child(caption(sync));
                    if let Some(dir) = &settings.sync_folder {
                        let from = dir.clone();
                        let to = dir.clone();
                        panel = panel.child(caption(dir.display().to_string())).child(
                            line()
                                .child(control(
                                    "publish",
                                    "Publish copy",
                                    Tone::Secondary,
                                    cx,
                                    move |a, w, c| a.project_work(Work::Publish(to.clone()), w, c),
                                ))
                                .child(control(
                                    "receive",
                                    "Receive…",
                                    Tone::Secondary,
                                    cx,
                                    move |a, w, c| {
                                        a.project_work(Work::Receive(from.clone()), w, c)
                                    },
                                ))
                                .child(control(
                                    "disconnect",
                                    "Disconnect",
                                    Tone::Quiet,
                                    cx,
                                    |a, w, c| {
                                        a.save_profile(
                                            ProjectSettings {
                                                sync_folder: None,
                                                ..a.project_settings.clone()
                                            },
                                            w,
                                            c,
                                        )
                                    },
                                )),
                        );
                    } else {
                        panel = panel.child(line().child(control(
                            "connect",
                            "Choose sync folder…",
                            Tone::Secondary,
                            cx,
                            |a, w, c| a.project_work(Work::Connect, w, c),
                        )));
                    }
                }
                Page::Profiles => {
                    let mut controls = line();
                    for (i, key) in settings.profiles.keys().enumerate() {
                        let profile = key.clone();
                        controls = controls.child(control(
                            ("profile", i),
                            key.clone(),
                            if key == &settings.active {
                                Tone::Selected
                            } else {
                                Tone::Quiet
                            },
                            cx,
                            move |a, w, c| {
                                a.save_profile(
                                    ProjectSettings {
                                        active: profile.clone(),
                                        ..a.project_settings.clone()
                                    },
                                    w,
                                    c,
                                );
                            },
                        ));
                    }
                    let intro = "Select a profile to activate it. Use a new name to save a copy. Switching profiles discards unsaved fields.";
                    let help = "One name=value per line. Use ${days} as a whole input value. These values are stored locally in plain text and visible to Lua. Never enter secrets.";
                    let delete_label = if p.remove.is_some() {
                        "Confirm delete"
                    } else {
                        "Delete active"
                    };
                    let actions = line()
                        .child(control(
                            "save-profile",
                            "Save and activate",
                            Tone::Primary,
                            cx,
                            Self::apply_profile_fields,
                        ))
                        .when(settings.profiles.len() > 1, |l| {
                            l.child(control(
                                "delete-profile",
                                delete_label,
                                Tone::DangerOutline,
                                cx,
                                Self::remove_profile,
                            ))
                        });
                    panel = panel
                        .child(caption(intro))
                        .child(controls)
                        .child(Input::new(name).w_full())
                        .child(caption(help))
                        .child(Input::new(vars).w_full().h(px(128.)))
                        .child(actions);
                }
                Page::Search => {
                    let hint = "Find canvas names, node text and chat messages in recent workspaces, plus functions in the library. Other workspaces open at their last canvas. Unreadable files are skipped.";
                    panel = panel
                        .child(caption(hint))
                        .child(Input::new(query).w_full())
                        .child(line().child(control(
                            "find",
                            "Find",
                            Tone::Primary,
                            cx,
                            Self::find_projects,
                        )));
                    for (i, hit) in p.hits.iter().enumerate() {
                        let dest = hit.dest.clone();
                        panel = panel.child(
                            line()
                                .child(item(hit.label.clone(), hit.detail.clone()))
                                .child(control(
                                    ("hit", i),
                                    "Open",
                                    Tone::Secondary,
                                    cx,
                                    move |a, w, c| a.open_hit(&dest, w, c),
                                )),
                        );
                    }
                }
                Page::Images => {
                    let graph = self.editor.read(cx).graph();
                    let bytes: usize = graph.images().iter().map(|img| img.byte_len()).sum();
                    let inventory = format!(
                        "{} embedded images  ·  {} KiB on this canvas. Detach removes one reference and can be undone in the editor.",
                        graph.images().len(),
                        bytes.div_ceil(1024)
                    );
                    panel = panel.child(caption(inventory));
                    for node in graph.nodes() {
                        for &id in &node.image_ids {
                            let Some(img) = graph.image(id) else {
                                continue;
                            };
                            let node_id = node.id;
                            let name = img.file_name.as_deref().unwrap_or("Image");
                            panel = panel.child(
                                line()
                                    .child(item(
                                        format!("{name}  /  {}", node.title),
                                        format!(
                                            "{} × {}  ·  {} KiB",
                                            img.width,
                                            img.height,
                                            img.byte_len().div_ceil(1024)
                                        ),
                                    ))
                                    .child(control(
                                        SharedString::from(format!("show-{id}-{node_id}")),
                                        "Show node",
                                        Tone::Secondary,
                                        cx,
                                        move |a, w, c| {
                                            a.run_hub_action(HubAction::Node(node_id), w, c)
                                        },
                                    ))
                                    .child(control(
                                        SharedString::from(format!("detach-{id}-{node_id}")),
                                        "Detach",
                                        Tone::DangerOutline,
                                        cx,
                                        move |a, w, c| {
                                            a.run_hub_action(HubAction::Graph, w, c);
                                            a.editor.update(c, |e, c| {
                                                e.detach_image(node_id, id, w, c)
                                            });
                                        },
                                    )),
                            );
                        }
                    }
                }
            }
        }
        if p.preview.is_none()
            && (p.page == Page::Search || (has_workspace && p.page == Page::Recovery))
        {
            let description = p.additional.as_ref().map_or_else(
                || "Include an older workspace in search and recovery.".to_owned(),
                |dir| format!("Also including {}", dir.display()),
            );
            panel = panel.child(
                line()
                    .child(control(
                        "include-workspace",
                        "Include folder…",
                        Tone::Quiet,
                        cx,
                        |a, w, c| a.project_work(Work::Include, w, c),
                    ))
                    .child(caption(description)),
            );
        }
        body = body.child(panel);
        let title = self
            .workspace
            .active()
            .map_or("Local draft", |ws| ws.name.as_str());
        body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                line()
                    .child(icon(UiIcon::Folder, 16., chrome::col(d::SECONDARY)))
                    .child(
                        hub::section_title(title.to_owned())
                            .line_height(px(18.))
                            .flex_1()
                            .min_w_0()
                            .line_clamp(1)
                            .text_ellipsis()
                            .id("project-workspace")
                            .tooltip(chrome::hint(title.to_owned())),
                    )
                    .child(caption(format!("Active profile · {}", settings.active))),
            )
            .child(body);
        hub::content_page(
            "project-tools",
            "Project tools",
            "Manage saved work and run settings on this device.",
            body,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_FIELD_BYTES, parse_variables};

    #[test]
    fn multiline_variable_limit_counts_bytes_before_parsing() {
        let full = format!("a={}", "é".repeat(MAX_FIELD_BYTES / 2 - 1));
        assert!(parse_variables(&full).is_ok());
        assert!(parse_variables(&(full + "\n")).is_err());
    }

    #[test]
    fn profile_text_preserves_json_and_rejects_ambiguous_lines() {
        let vars = parse_variables("city=Paris\ntext=a=b\ndata=[1,2]").unwrap();
        assert_eq!(vars["text"], "a=b");
        assert!(parse_variables("city=a\n city=b").is_err());
        assert!(parse_variables("city").is_err());
    }
}
