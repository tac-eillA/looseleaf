//! Model pins are independent of the picker. Local discovery never changes a
//! destination. Each assignment is an explicit, per-role action.
use super::*;
use crate::routing::{Role, Routes, Target, discover, probe_bases, test_inference};
use crate::skin::{self, Tone};
use chrome::{button, col, hint};

const PAGE_SIZE: usize = 6;
const LOAD_ERROR: &str = "Model routing is unavailable. Repair or move model-routes.json in Aero’s data folder and restart. Agent requests are blocked to prevent sending data to another model.";

#[derive(Default)]
pub(super) struct Routing {
    routes: Routes,
    blocked: bool,
    message: String,
    job: Option<Task<()>>,
    results: Vec<Target>,
    page: usize,
    status: String,
    test: Option<(usize, String)>,
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(col(d::SECONDARY))
        .whitespace_normal()
        .child(text.into())
}

fn caption(id: impl Into<ElementId>, text: String) -> Stateful<Div> {
    note(text.clone()).truncate().id(id).tooltip(hint(text))
}

fn row() -> Div {
    div().flex().flex_none().items_center().gap(px(8.)).w_full()
}

fn column() -> Div {
    div().flex().flex_col().min_w_0().gap(px(4.))
}

fn panel() -> Div {
    skin::panel()
        .flex()
        .flex_col()
        .flex_none()
        .w_full()
        .p(px(14.))
        .gap(px(10.))
}

impl AeroApp {
    pub(super) fn load_routes(&mut self, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        match Routes::load(store) {
            Ok(routes) => {
                self.routing.routes = routes;
                self.routing.blocked = false;
            }
            Err(_) => {
                self.routing.blocked = true;
                self.error(LOAD_ERROR, cx);
            }
        }
    }

    pub(super) fn role_is_fixed(&self, role: Role) -> bool {
        self.routing.blocked || self.routing.routes.pins.contains_key(&role)
    }

    pub(super) fn routed(&self, role: Role) -> (Model, LocalConfig) {
        if self.routing.blocked {
            // The common agent preflight rejects an empty model before launch.
            return (persist::first_launch_model(), self.local.clone());
        }
        self.routing.routes.resolve(role, &self.model, &self.local)
    }

    fn set_pin(&mut self, role: Role, target: Option<Target>, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        if self.hub != Some(Hub::Routing) || self.routing.blocked || self.is_running() {
            return;
        }
        let mut next = self.routing.routes.clone();
        let confirmation = if let Some(target) = target {
            next.pins.insert(role, target);
            format!("{} model pinned.", role.label())
        } else {
            next.pins.remove(&role);
            format!("{} now follows the picker.", role.label())
        };
        if next.save(store, &self.routing.routes).is_ok() {
            self.routing.routes = next;
            self.routing.message = confirmation;
        } else {
            self.routing.message = "Could not save model routes. Check file permissions or restart to load changes from another window.".into();
        }
        cx.notify();
    }

    fn scan_local_models(&mut self, cx: &mut Context<Self>) {
        if self.hub != Some(Hub::Routing) || self.routing.job.is_some() {
            return;
        }
        let bases = probe_bases(&self.local);
        self.routing.results.clear();
        self.routing.page = 0;
        self.routing.test = None;
        self.routing.status = "Looking for local models…".into();
        self.routing.job = Some(cx.spawn(async move |app, cx| {
            let found = cx.background_spawn(async move { discover(&bases) }).await;
            let _ = app.update(cx, |app, cx| {
                app.routing.status = if found.is_empty() {
                    "No models found. Start a local server or use the picker for authenticated endpoints.".into()
                } else {
                    format!("{} model entries found. Pin a result to a role below.", found.len())
                };
                app.routing.results = found;
                app.routing.job = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn test_local_model(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.hub != Some(Hub::Routing) || self.routing.job.is_some() {
            return;
        }
        let Some(model) = self.routing.results.get(index).cloned() else {
            return;
        };
        self.routing.test = Some((index, "Waiting for a reply…".into()));
        self.routing.job = Some(cx.spawn(async move |app, cx| {
            let latency = cx
                .background_spawn(async move { test_inference(&model) })
                .await;
            let _ = app.update(cx, |app, cx| {
                let result = match latency {
                    Some(time) => format!("Received text in {} ms.", time.as_millis()),
                    None => "No usable reply. Check the loaded model and server.".into(),
                };
                app.routing.test = Some((index, result));
                app.routing.job = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn routing_page(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.routing;
        if state.blocked {
            return panel().child(note(LOAD_ERROR));
        }
        let unlocked = !self.is_running();
        let picker = Target::new(&self.model, &self.local).ok();
        let current = picker
            .as_ref()
            .map_or_else(|| "Choose a model to pin it.".into(), Target::description);
        let mut roles = panel()
            .child(row()
                .child(column().flex_1().child("Picker default").child(caption("picker-current", current)))
                .child(button("route-choose", "Choose model", None, Tone::Secondary, unlocked, 30.)
                    .when(unlocked, |b| b.tab_index(0).on_click(cx.listener(|app, _, w, cx| app.run_hub_action(HubAction::Models, w, cx))))))
            .child(note("Capture and dictation use Proposals. Generation writes Lua drafts. Each build still requires separate approval."));
        for (index, role) in Role::ALL.into_iter().enumerate() {
            let assigned = state.routes.pins.get(&role);
            let can_pin = unlocked && picker.is_some() && picker.as_ref() != assigned;
            let can_remove = unlocked && assigned.is_some();
            let description = assigned.map_or_else(|| "Follows picker".into(), Target::description);
            let candidate = picker.clone();
            roles = roles.child(
                row()
                    .border_t_1()
                    .border_color(col(d::LINE_SUBTLE))
                    .pt(px(9.))
                    .child(
                        column()
                            .flex_1()
                            .child(role.label())
                            .child(caption(("route-id", index), description)),
                    )
                    .child(
                        button(
                            ("pin", index),
                            "Pin picker",
                            None,
                            Tone::Secondary,
                            can_pin,
                            28.,
                        )
                        .when(can_pin, |b| {
                            b.tab_index(0).on_click(cx.listener(move |app, _, _, cx| {
                                app.set_pin(role, candidate.clone(), cx)
                            }))
                        }),
                    )
                    .child(
                        button(
                            ("unpin", index),
                            "Unpin",
                            None,
                            Tone::Quiet,
                            can_remove,
                            28.,
                        )
                        .when(can_remove, |b| {
                            b.tab_index(0).on_click(
                                cx.listener(move |app, _, _, cx| app.set_pin(role, None, cx)),
                            )
                        }),
                    ),
            );
        }
        if !unlocked {
            roles = roles.child(note(
                "Wait for the current run to finish before changing models.",
            ));
        } else if !state.message.is_empty() {
            roles = roles.child(note(state.message.clone()));
        }
        let idle = state.job.is_none();
        let mut local = panel()
            .child(row().justify_between().child("Local inference")
                .child(button("scan-loopback", "Discover", None, Tone::Primary, idle, 30.)
                    .when(idle, |b| b.tab_index(0).on_click(cx.listener(|app, _, _, cx| app.scan_local_models(cx))))))
            .child(note("Discover checks loopback ports 11434, 1234, 8080, 8000 and a configured loopback /v1 endpoint. Test sends “Reply with OK.” directly to that model. Neither sends credentials or workspace data. Agent requests to local models require Pi."))
            .when(!state.status.is_empty(), |view| view.child(note(state.status.clone())));
        let pages = state.results.len().div_ceil(PAGE_SIZE);
        if pages > 1 {
            let previous = state.page > 0;
            let next = state.page + 1 < pages;
            local =
                local.child(
                    row()
                        .child(
                            button("local-prev", "Previous", None, Tone::Quiet, previous, 28.)
                                .when(previous, |b| {
                                    b.tab_index(0).on_click(cx.listener(|app, _, _, cx| {
                                        app.routing.page = app.routing.page.saturating_sub(1);
                                        cx.notify();
                                    }))
                                }),
                        )
                        .child(note(format!("{} / {pages}", state.page + 1)))
                        .child(
                            button("local-next", "Next", None, Tone::Quiet, next, 28.).when(
                                next,
                                |b| {
                                    b.tab_index(0).on_click(cx.listener(|app, _, _, cx| {
                                        app.routing.page += 1;
                                        cx.notify();
                                    }))
                                },
                            ),
                        ),
                );
        }
        for (index, target) in state
            .results
            .iter()
            .enumerate()
            .skip(state.page * PAGE_SIZE)
            .take(PAGE_SIZE)
        {
            let mut controls = row().flex_wrap().child(note("Pin to"));
            for (slot, role) in Role::ALL.into_iter().enumerate() {
                let candidate = target.clone();
                let selected = state.routes.pins.get(&role) == Some(target);
                let tone = if selected {
                    Tone::Selected
                } else {
                    Tone::Secondary
                };
                controls = controls.child(
                    button(
                        ("pin-found", index * Role::ALL.len() + slot),
                        role.label(),
                        None,
                        tone,
                        unlocked,
                        26.,
                    )
                    .when(unlocked && !selected, |b| {
                        b.tab_index(0).on_click(cx.listener(move |app, _, _, cx| {
                            app.set_pin(role, Some(candidate.clone()), cx)
                        }))
                    }),
                );
            }
            local = local.child(
                row()
                    .border_t_1()
                    .border_color(col(d::LINE_SUBTLE))
                    .pt(px(9.))
                    .child(
                        caption(("local-model", index), target.description())
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        button(
                            ("test-found", index),
                            "Test",
                            None,
                            Tone::Secondary,
                            idle,
                            28.,
                        )
                        .when(idle, |b| {
                            b.tab_index(0).on_click(
                                cx.listener(move |app, _, _, cx| app.test_local_model(index, cx)),
                            )
                        }),
                    ),
            );
            if let Some((tested, result)) = &state.test
                && *tested == index
            {
                local = local.child(note(result.clone()));
            }
            local = local.child(controls);
        }
        column()
            .w_full()
            .flex_none()
            .gap(px(14.))
            .text_size(px(14.))
            .child(roles)
            .child(local)
    }
}
