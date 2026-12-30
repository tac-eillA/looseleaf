//! Model pins are independent of the picker. Local discovery never changes a
//! destination. Each assignment is an explicit, per-role action.
use super::*;
use crate::icons::UiIcon;
use crate::routing::{Role, Routes, Target, discover, probe_bases, test_inference};
use crate::skin::Tone;
use chrome::{button, col, hint};
use hub::{caption, section_panel, section_title};

const PAGE_SIZE: usize = 6;
const LOAD_ERROR: &str = "Model routing is unavailable. Repair or move model-routes.json in Looseleaf’s data folder and restart. Agent requests are blocked to prevent sending data to another model.";

#[derive(Default)]
pub(super) struct Routing {
    routes: Routes,
    blocked: bool,
    message: Option<(String, u32)>,
    job: Option<Task<()>>,
    results: Vec<Target>,
    page: usize,
    status: String,
    test: Option<(usize, String, u32)>,
}

fn model_caption(id: impl Into<ElementId>, text: String) -> Stateful<Div> {
    // Keep wrapping enabled during flex measurement. GPUI can otherwise
    // cache an ellipsis from a zero-width pass even when the row has room.
    caption(text.clone())
        .line_clamp(1)
        .text_ellipsis()
        .id(id)
        .tooltip(hint(text))
}

fn row() -> Div {
    div().flex().flex_none().items_center().gap(px(8.)).w_full()
}

fn column() -> Div {
    div().flex().flex_col().min_w_0().gap(px(4.))
}

impl LooseleafApp {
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

    pub(super) fn routing_blocked(&self) -> bool {
        self.routing.blocked
    }

    pub(super) fn role_is_fixed(&self, role: Role) -> bool {
        self.routing.blocked || self.routing.routes.pins.contains_key(&role)
    }

    pub(super) fn routed(&self, role: Role) -> (Model, LocalConfig) {
        if self.routing.blocked {
            // The common agent preflight rejects an empty model before launch.
            return (persist::first_launch_model(), self.models.local.clone());
        }
        self.routing
            .routes
            .resolve(role, &self.models.model, &self.models.local)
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
            self.routing.message = Some((confirmation, d::SUCCESS));
        } else {
            self.routing.message = Some(("Could not save model routes. Check file permissions or restart to load changes from another window.".into(), d::DANGER));
        }
        cx.notify();
    }

    fn scan_local_models(&mut self, cx: &mut Context<Self>) {
        if self.hub != Some(Hub::Routing) || self.routing.job.is_some() {
            return;
        }
        let bases = probe_bases(&self.models.local);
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
        self.routing.test = Some((index, "Waiting for a reply…".into(), d::SECONDARY));
        self.routing.job = Some(cx.spawn(async move |app, cx| {
            let latency = cx
                .background_spawn(async move { test_inference(&model) })
                .await;
            let _ = app.update(cx, |app, cx| {
                let (result, color) = match latency {
                    Some(time) => (
                        format!("Received text in {} ms.", time.as_millis()),
                        d::SUCCESS,
                    ),
                    None => (
                        "No usable reply. Check the loaded model and server.".into(),
                        d::WARNING,
                    ),
                };
                app.routing.test = Some((index, result, color));
                app.routing.job = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn routing_page(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.routing;
        if state.blocked {
            return section_panel().child(caption(LOAD_ERROR).text_color(col(d::DANGER)));
        }
        let unlocked = !self.is_running();
        let picker = Target::new(&self.models.model, &self.models.local).ok();
        let current = picker
            .as_ref()
            .map_or_else(|| "Choose a model to pin it.".into(), Target::description);
        let choose = button(
            "route-choose",
            "Choose model",
            Some((UiIcon::Model, false)),
            if picker.is_none() {
                Tone::Primary
            } else {
                Tone::Secondary
            },
            unlocked,
            d::BUTTON_HEIGHT,
        )
        .when(unlocked, |b| {
            b.tab_index(0)
                .on_click(cx.listener(|app, _, w, cx| app.run_hub_action(HubAction::Models, w, cx)))
        });
        let mut roles = section_panel()
            .gap(px(d::SPACE_2))
            .child(row()
                .child(column().flex_1().child(section_title("Picker default")).child(model_caption("picker-current", current)))
                .child(choose))
            .child(caption("Capture and dictation use Proposals. Generation writes Lua drafts. Each build still requires separate approval."));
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
                    .pt(px(d::SPACE_2))
                    .child(
                        column()
                            .flex_1()
                            .child(div().font_weight(FontWeight::MEDIUM).child(role.label()))
                            .child(model_caption(("route-id", index), description)),
                    )
                    .when(
                        assigned.is_none() || (picker.is_some() && picker.as_ref() != assigned),
                        |row| {
                            row.child(
                                button(
                                    ("pin", index),
                                    "Pin current model",
                                    Some((UiIcon::Pin, false)),
                                    Tone::Secondary,
                                    can_pin,
                                    d::BUTTON_HEIGHT,
                                )
                                .when(can_pin, |b| {
                                    b.tab_index(0).on_click(cx.listener(move |app, _, _, cx| {
                                        app.set_pin(role, candidate.clone(), cx)
                                    }))
                                }),
                            )
                        },
                    )
                    .when(assigned.is_some(), |row| {
                        row.child(
                            button(
                                ("unpin", index),
                                "Unpin",
                                Some((UiIcon::Unpin, false)),
                                Tone::Secondary,
                                can_remove,
                                d::BUTTON_HEIGHT,
                            )
                            .when(can_remove, |b| {
                                b.tab_index(0).on_click(
                                    cx.listener(move |app, _, _, cx| app.set_pin(role, None, cx)),
                                )
                            }),
                        )
                    }),
            );
        }
        if !unlocked {
            roles = roles.child(caption(
                "Wait for the current run to finish before changing models.",
            ));
        } else if let Some((message, color)) = &state.message {
            roles = roles.child(caption(message.clone()).text_color(col(*color)));
        }
        let idle = state.job.is_none();
        let discover = button(
            "scan-loopback",
            "Discover",
            Some((UiIcon::Search, false)),
            if picker.is_some() {
                Tone::Primary
            } else {
                Tone::Secondary
            },
            idle,
            d::BUTTON_HEIGHT,
        )
        .when(idle, |b| {
            b.tab_index(0)
                .on_click(cx.listener(|app, _, _, cx| app.scan_local_models(cx)))
        });
        let mut local = section_panel()
            .child(row().justify_between().child(section_title("Local inference")).child(discover))
            .child(caption("Discover checks local ports 11434, 1234, 8080, 8000 and your local /v1 endpoint.\nTest sends “Reply with OK.” No credentials or workspace data are sent. Real requests use Pi."))
            .when(!state.status.is_empty(), |view| view.child(caption(state.status.clone())));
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
                        .child(caption(format!("{} / {pages}", state.page + 1)))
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
            let mut controls = row().flex_wrap().child(caption("Pin to"));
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
                        selected.then_some((UiIcon::Check, false)),
                        tone,
                        unlocked,
                        d::BUTTON_HEIGHT,
                    )
                    .when(selected, |b| {
                        b.cursor_default()
                            .tooltip(hint("Already pinned to this role"))
                    })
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
                    .pt(px(d::SPACE_3))
                    .child(
                        model_caption(("local-model", index), target.description())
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
                            d::BUTTON_HEIGHT,
                        )
                        .when(idle, |b| {
                            b.tab_index(0).on_click(
                                cx.listener(move |app, _, _, cx| app.test_local_model(index, cx)),
                            )
                        }),
                    ),
            );
            if let Some((tested, result, color)) = &state.test
                && *tested == index
            {
                local = local.child(caption(result.clone()).text_color(col(*color)));
            }
            local = local.child(controls);
        }
        column()
            .w_full()
            .flex_none()
            .gap(px(d::SPACE_3))
            .text_size(px(14.))
            .child(roles)
            .child(local)
    }
}
