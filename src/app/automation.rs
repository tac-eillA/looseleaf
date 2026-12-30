//! Review, run and monitor the private automation attached to this canvas.
use super::*;
use crate::automation::{Credentials, Job, Journal, Pending, Status, tray, triggers::Trigger};
use crate::icons::{UiIcon, icon};
use crate::skin::{self, Tone};
use gpui_component::input::Input;
use hub::{section_panel as panel, section_title as title};
use serde_json::json;
use ui::LooseleafStyled;
use zeroize::Zeroizing;

const SAMPLE: &str = r#"{
  "input": "name,minutes\nReading,15\nSketching,10",
  "steps": [
    {"call": {"op": "parse_csv"}},
    {"pick": "/0/name"}
  ]
}"#;

#[derive(Default)]
pub(super) struct Panel {
    data_folder: &'static str,
    journal: Option<Arc<Journal>>,
    draft: Option<Entity<InputState>>,
    pending: Option<Pending>,
    credentials: Vec<(String, Entity<InputState>)>,
    job: Option<Job>,
    tray: Option<tray::Tray>,
    pump: Option<Task<()>>,
    examples: bool,
    message: String,
    output: String,
}

impl Panel {
    pub(super) fn dismiss_review(&mut self) {
        self.pending = None;
        self.credentials.clear();
        self.examples = false;
    }

    pub(super) fn stop_for_exit(&mut self) {
        if let Some(job) = &self.job {
            job.stop();
            let end = Instant::now() + Duration::from_millis(400);
            while !job.finished() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn example(&mut self, text: String, w: &mut Window, cx: &mut Context<LooseleafApp>) {
        if let Some(input) = &self.draft {
            input.update(cx, |input, cx| input.set_value(text, w, cx));
            self.message = "Example loaded. Edit the draft and review its access.".into();
            self.output.clear();
            self.examples = false;
        }
    }
}

fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tone: Tone,
    cx: &Context<LooseleafApp>,
    f: impl Fn(&mut LooseleafApp, &mut Window, &mut Context<LooseleafApp>) + 'static,
) -> Stateful<Div> {
    skin::button(id, label, tone)
        .tab_index(0)
        .on_click(cx.listener(move |app, _, w, cx| {
            if app.hub == Some(Hub::Automation) {
                f(app, w, cx);
                cx.notify();
            }
        }))
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(chrome::col(d::SECONDARY))
        .whitespace_normal()
        .child(text.into())
}

fn row() -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .flex_wrap()
        .flex_none()
        .gap(px(8.))
}

impl LooseleafApp {
    pub(super) fn prepare_automation(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.automation.journal.is_some() {
            return;
        }
        let (Some(book), Some(workspace), Some(store)) =
            (self.workspace.book(), self.workspace.active(), &self.store)
        else {
            return;
        };
        let open = store.graph_path(&workspace.path).and_then(|path| {
            Journal::open(path.with_file_name(format!("automation-{}.json", book.active_id())))
        });
        let Ok((journal, saved)) = open else {
            self.automation.message = "Could not open this recipe. Check for another open window or damaged local data. The file was left intact.".into();
            return;
        };
        let (text, message) = match saved {
            Some(record) => (record.text, record.status.recovered()),
            None => (
                SAMPLE.to_string(),
                "Try this offline example or choose another starting point.",
            ),
        };
        self.automation.message = message.into();
        self.automation.data_folder = crate::automation::data_folder(&workspace.path);
        self.automation.journal = Some(journal);
        self.automation.draft = Some(cx.new(|cx| {
            InputState::new(w, cx)
                .auto_grow(8, 8)
                .soft_wrap(true)
                .default_value(text)
        }));
    }

    fn prepare_access(&mut self, save_only: bool, w: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.automation;
        let (Some(field), Some(journal), Some(ws)) =
            (&a.draft, &a.journal, self.workspace.active())
        else {
            return;
        };
        if a.job.is_some() || a.pending.is_some() {
            return;
        }
        let text = field.read(cx).value().to_string();
        let pending = match Pending::prepare(text, self.editor.read(cx).graph(), &ws.path) {
            Ok(p) => p,
            Err(e) => {
                a.message = e.to_string();
                return;
            }
        };
        a.data_folder = pending.review.folder;
        if save_only {
            a.message = if journal.save(&pending.text, Status::Saved).is_ok() {
                Status::Saved.recovered()
            } else {
                "Could not save the draft. Check free space and permissions."
            }
            .into();
            return;
        }
        a.credentials = pending
            .review
            .credentials
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    cx.new(|cx| {
                        InputState::new(w, cx)
                            .masked(true)
                            .placeholder("Token for this approval only")
                            .validate(|s, _| s.len() <= 4096)
                    }),
                )
            })
            .collect();
        a.pending = Some(pending);
        a.message.clear();
        a.output.clear();
        self.focus_handle.focus(w);
    }

    fn approve_access(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.automation;
        if a.job.is_some() {
            return;
        }
        let (Some(pending), Some(journal)) = (a.pending.take(), a.journal.clone()) else {
            return;
        };
        let secrets: Credentials = a
            .credentials
            .drain(..)
            .map(|(key, field)| (key, Zeroizing::new(field.read(cx).value().to_string())))
            .collect();
        let job = match pending.approve(journal, secrets) {
            Ok(job) => job,
            Err(err) => {
                a.message = format!("Could not start. {err}");
                return;
            }
        };
        let id = job.id;
        a.job = Some(job);
        a.message = "Starting…".into();
        a.tray = Some(tray::Tray::start());
        a.pump = Some(cx.spawn_in(w, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if !weak
                    .update_in(cx, |app, w, cx| app.pump_automation(id, w, cx))
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }));
    }

    fn pump_automation(
        &mut self,
        id: crate::lifecycle::RunId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let a = &mut self.automation;
        let Some(job) = a.job.as_ref().filter(|job| job.id == id) else {
            return false;
        };
        let mut show = false;
        if let Some(action) = a.tray.as_ref().and_then(|tray| tray.poll()) {
            match action {
                tray::Action::Show => show = true,
                tray::Action::Pause => job.pause(true),
                tray::Action::Resume => job.pause(false),
                tray::Action::Cancel => job.stop(),
            }
            cx.notify();
        }
        let terminal = job.terminal();
        if let Some(progress) = job.progress() {
            a.message = progress.message;
            a.output = progress.output;
            cx.notify();
        }
        if let Some(outcome) = terminal {
            a.job = None;
            a.tray = None;
            let (kind, message) = match outcome {
                Terminal::Completed => (BannerKind::Success, "Automation completed."),
                Terminal::Failed => (
                    BannerKind::Error,
                    "Automation failed. Open Automation to check the result.",
                ),
                Terminal::Expired => (
                    BannerKind::Info,
                    "Automation expired. Review access before restarting.",
                ),
                _ => (
                    BannerKind::Info,
                    "Automation stopped. Open Automation to see the result.",
                ),
            };
            self.activity.record(kind, message);
            cx.notify();
        }
        if show {
            cx.activate(true);
            w.activate_window();
            if !matches!(self.hub, Some(Hub::Automation | Hub::Setup)) {
                self.open_hub(Hub::Automation, w, cx);
            }
        }
        terminal.is_none()
    }

    pub(super) fn automation_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "f9"
            && !event.keystroke.modifiers.modified()
            && !event.is_held
            && w.is_window_active()
            && self.hub.is_none_or(|p| p == Hub::Automation)
            && self.modal.is_none()
            && !self.build_preview_pending
            && !self.workspace_menu_open
            && !self.canvas_menu_open
            && !self.is_transition_busy()
            && !self.is_canvas_op_busy()
            && !self.rail_dialog_open(cx)
            && matches!(self.view, MainView::Tab(_))
            && let Some(job) = &self.automation.job
            && job.shortcut
        {
            job.fire();
            cx.stop_propagation();
        }
    }

    pub(super) fn render_automation(&self, cx: &Context<Self>) -> AnyElement {
        let a = &self.automation;
        let mut body = div().w_full().flex().flex_col().gap(px(12.));
        let mut page = "job-editor";
        let mut content = panel();
        if let Some(book) = self.workspace.book() {
            let name = book.active().name.clone();
            body = body.child(
                row()
                    .h(px(d::BUTTON_HEIGHT))
                    .child(icon(UiIcon::Graph, 16., chrome::col(d::SECONDARY)))
                    .child(
                        title(name.clone())
                            .flex_1()
                            .min_w_0()
                            .line_clamp(1)
                            .text_ellipsis()
                            .id("job-canvas")
                            .tooltip(chrome::hint(name)),
                    ),
            );
        }
        if !a.message.is_empty() {
            body = body.child(note(a.message.clone()));
        }
        if self.workspace.active().is_none() {
            content = content
                .child(note("Open a workspace for private, per-canvas automation."))
                .child(row().child(button(
                    "job-workspace",
                    "Open workspace",
                    Tone::Primary,
                    cx,
                    |app, w, cx| app.run_hub_action(HubAction::Workspace, w, cx),
                )));
        } else if let Some(pending) = &a.pending {
            page = "job-review";
            let once = matches!(pending.trigger(), Trigger::Manual);
            content = content
                .child(title("Review access"))
                .child(note(format!(
                    "{}  ·  up to {} steps per run  ·  60 seconds",
                    pending.trigger_label(),
                    pending.review.limit
                )))
                .child(note(format!(
                    "Files are confined to {}",
                    pending.directory.display()
                )));
            if !once {
                content = content.child(note("Arm this snapshot for up to 100 runs or 30 days. The first error, a canvas switch or closing Looseleaf ends access."));
            }
            if pending.review.uses_graph {
                content = content.child(note("The frozen branch can read its saved inputs. Later steps can send the result outside Looseleaf. Only the automation variable is supplied."));
            }
            if let Some(input) = pending.initial_input() {
                content = content.child(note(format!("Starting value  ·  {input}")).mono(cx));
            }
            for (i, scope) in pending.review.scopes.iter().enumerate() {
                content = content
                    .child(note(format!("{}   {scope}", i + 1)).text_color(chrome::col(d::TEXT)));
            }
            if pending.notifications() {
                content = content.child(note(
                    "Show a desktop notification after success or failure.",
                ));
            }
            for (name, input) in &a.credentials {
                content = content
                    .child(title(format!("Credential · {name}")))
                    .child(Input::new(input).w_full());
            }
            content = content.child(note("Approval saves this recipe locally. Tokens stay in memory. Stopping cannot reverse completed actions."))
                .child(row().child(button("job-back","Back to draft",Tone::Secondary,cx,|app,_,_| app.automation.dismiss_review()))
                .child(button("job-approve",if once {"Approve & run"} else {"Approve & arm"},Tone::Primary,cx,Self::approve_access)));
        } else if let Some(job) = &a.job {
            page = "job-monitor";
            let mut controls = row();
            if !job.manual {
                controls = controls.child(button(
                    "job-pause",
                    if job.paused() {
                        "Resume triggers"
                    } else {
                        "Pause triggers"
                    },
                    Tone::Secondary,
                    cx,
                    |app, _, _| {
                        if let Some(job) = &app.automation.job {
                            job.pause(!job.paused());
                        }
                    },
                ));
            }
            content = content
                .child(
                    row()
                        .child(skin::led(if job.paused() {
                            d::WARNING
                        } else {
                            d::SUCCESS
                        }))
                        .child(title(if job.paused() {
                            "Triggers paused"
                        } else {
                            "Background job"
                        })),
                )
                .child(note(job.label.clone()))
                .child(
                    controls
                        .child(button(
                            "job-stop",
                            "Stop & revoke",
                            Tone::Destructive,
                            cx,
                            |app, _, _| {
                                if let Some(job) = &app.automation.job {
                                    job.stop();
                                }
                            },
                        ))
                        .child(button(
                            "job-minimize",
                            "Minimize",
                            Tone::Quiet,
                            cx,
                            |_, w, _| w.minimize_window(),
                        )),
                )
                .child(note(
                    if a.tray.as_ref().is_some_and(tray::Tray::available) {
                        "Tray controls available. Closing this page keeps the job active."
                    } else {
                        "Return here to manage the job. Closing this page keeps it active."
                    },
                ));
        } else if a.examples {
            page = "job-examples";
            content = content.child(title("Start from an example"))
                .child(note("Each choice replaces the draft in this editor. Check the input, file and destination before approval."))
                .child(examples(self.editor.read(cx).graph(),cx))
                .child(row().child(button("job-back","Back to draft",Tone::Quiet,cx,|app,_,_|app.automation.examples=false)));
        } else if let Some(field) = &a.draft {
            content = content.child(row().child(title("Recipe")).child(div().flex_1())
                .child(button("job-examples","Examples",Tone::Secondary,cx,|app,_,_|app.automation.examples=true)))
                .child(note("Use credential names only. Never paste tokens into the JSON."))
                .child(Input::new(field).w_full().h(px(195.)).flex_none().mono(cx).text_size(px(13.)).line_height(px(20.)))
                .child(row()
                    .child(button("job-review","Review access",Tone::Primary,cx,|app,w,cx|app.prepare_access(false,w,cx)))
                    .child(button("job-save","Save recipe",Tone::Secondary,cx,|app,w,cx|app.prepare_access(true,w,cx))))
                .child(note(format!("Use the {} folder in this workspace for file steps. Set an unwired Lua input to ${{automation}} to receive the previous result.", a.data_folder)));
        }
        if !a.output.is_empty() {
            let mut preview = a.output.chars().take(2048).collect::<String>();
            if preview.len() < a.output.len() {
                preview.push('…');
            }
            body = body.child(
                panel()
                    .child(
                        row()
                            .child(title("Latest result"))
                            .child(div().flex_1())
                            .child(button(
                                "job-copy",
                                "Copy JSON",
                                Tone::Quiet,
                                cx,
                                |app, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        app.automation.output.clone(),
                                    ))
                                },
                            ))
                            .child(button(
                                "job-clear",
                                "Clear",
                                Tone::Quiet,
                                cx,
                                |app, _, _| app.automation.output.clear(),
                            )),
                    )
                    .child(note(preview).mono(cx)),
            );
        }
        hub::content_page(
            page,
            "Automation",
            "Review each run or authorize a temporary trigger. Recipes stay out of project exports.",
            body.child(content),
        )
    }
}

type ExampleGroup = (&'static str, Vec<(&'static str, serde_json::Value)>);

fn starter_recipes() -> Vec<ExampleGroup> {
    vec![
        (
            "Files and data",
            vec![
                ("Read CSV", serde_json::from_str(SAMPLE).unwrap()),
                (
                    "File → JSON",
                    json!({"steps":[{"call":{"op":"read_file","path":"input.json"}},{"call":{"op":"parse_json"}}]}),
                ),
                (
                    "Save file",
                    json!({"input":"Hello","steps":[{"call":{"op":"create_file","path":"hello.txt"}}]}),
                ),
                (
                    "SQLite → CSV",
                    json!({"steps":[{"call":{"op":"sqlite_rows","path":"data.db","table":"items"}},{"call":{"op":"format_csv"}}]}),
                ),
            ],
        ),
        (
            "Web services",
            vec![
                (
                    "RSS",
                    json!({"steps":[{"call":{"op":"rss","url":"https://example.org/feed.xml"}}]}),
                ),
                (
                    "HTTPS",
                    json!({"steps":[{"call":{"op":"http_get","url":"https://example.org/data"}}]}),
                ),
                (
                    "Post JSON",
                    json!({"input":{"ready":true},"steps":[{"call":{"op":"http_post","url":"https://example.org/submit"}}]}),
                ),
                (
                    "GitHub",
                    json!({"steps":[{"call":{"op":"github_issues","owner":"example","repo":"demo","credential":"issues"}}]}),
                ),
            ],
        ),
        (
            "Desktop apps",
            vec![
                (
                    "Mail draft",
                    json!({"input":{"subject":"Update","body":"Ready for review"},"steps":[{"call":{"op":"mail_draft","to":"team@example.org"}}]}),
                ),
                (
                    "Calendar",
                    json!({"input":{"summary":"Review","start":"2027-01-04T10:00:00Z","end":"2027-01-04T10:30:00Z"},"steps":[{"call":{"op":"calendar_event","path":"review.ics"}}]}),
                ),
                (
                    "Browser",
                    json!({"steps":[{"call":{"op":"open_browser","url":"https://example.org"}}]}),
                ),
            ],
        ),
        (
            "Logic and triggers",
            vec![
                (
                    "Condition & loop",
                    json!({"input":true,"steps":[{"branch":{"pointer":"","equals":true,"then":[{"repeat":{"times":3,"steps":[{"delay_ms":250}]}}],"otherwise":[{"call":{"op":"format_json"}}]}}]}),
                ),
                (
                    "Watch file",
                    json!({"trigger":{"kind":"file","path":"notes.txt"},"steps":[{"retry":{"attempts":3,"wait_ms":250,"steps":[{"call":{"op":"read_file","path":"notes.txt"}}]}}]}),
                ),
                (
                    "Schedule",
                    json!({"trigger":{"kind":"schedule","seconds":60},"notify":true,"steps":[{"delay_ms":100}]}),
                ),
                (
                    "Webhook",
                    json!({"trigger":{"kind":"webhook","port":8025,"credential":"local-hook"},"steps":[{"delay_ms":100}]}),
                ),
                (
                    "F9 shortcut",
                    json!({"trigger":{"kind":"shortcut"},"input":{"ready":true},"steps":[{"pick":"/ready"}]}),
                ),
            ],
        ),
    ]
}

fn examples(graph: &Graph, cx: &Context<LooseleafApp>) -> Div {
    let mut list = div().w_full().flex().flex_col().gap(px(d::SPACE_4));
    for (group, recipes) in starter_recipes() {
        let mut choices = row();
        for (label, value) in recipes {
            choices = choices.child(button(
                label,
                label,
                Tone::Secondary,
                cx,
                move |app, w, cx| {
                    app.automation
                        .example(serde_json::to_string_pretty(&value).unwrap(), w, cx)
                },
            ));
        }
        list = list.child(
            div()
                .flex()
                .flex_col()
                .gap(px(d::SPACE_2))
                .child(hub::caption(group).font_weight(FontWeight::MEDIUM))
                .child(choices),
        );
    }
    list = list.child(title("Run a canvas branch"));
    let mut branches = row();
    let mut count = 0;
    for (i, (node, output)) in graph
        .nodes()
        .iter()
        .filter_map(|n| n.blueprint.as_ref().map(|b| (n, b)))
        .flat_map(|(n, b)| b.outputs.iter().map(move |o| (n, o)))
        .take(32)
        .enumerate()
    {
        let text = serde_json::to_string_pretty(
            &json!({"input":1,"steps":[{"canvas":{"node":node.id,"output":output}}]}),
        )
        .unwrap();
        let label = format!(
            "{} · {}",
            node.title.chars().take(32).collect::<String>(),
            output
        );
        branches = branches.child(button(
            ("job-branch", i),
            label,
            Tone::Secondary,
            cx,
            move |app, w, cx| app.automation.example(text.clone(), w, cx),
        ));
        count += 1;
    }
    list = list.child(note(if count == 0 {
        "Add a LuaJIT function with outputs to this canvas first."
    } else {
        "Use one of the first 32 outputs. The branch includes its prerequisites."
    }));
    list.child(branches)
}

#[cfg(test)]
mod tests {
    use super::{Graph, starter_recipes};
    #[test]
    fn every_starter_recipe_can_be_reviewed_without_an_account_or_network() {
        for (name, value) in starter_recipes().into_iter().flat_map(|(_, group)| group) {
            crate::automation::flow::Recipe::parse(
                &value.to_string(),
                &Graph::new(),
                crate::automation::DATA_FOLDER,
            )
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
