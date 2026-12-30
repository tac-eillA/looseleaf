//! A proposed definition lives outside the editable form until accepted.
//! Only Test locally can start a worker. Test data never enters the graph,
//! the request to a model, the run history or the saved library.
use super::*;
use gpui_component::input::InputEvent;
use serde_json::Value;

pub(super) struct Review {
    previous: Option<Blueprint>,
    candidate: Blueprint,
    generated: bool,
    sample: Entity<InputState>,
    _sample_changes: Subscription,
    result: Option<Result<String, String>>,
}

fn pins(before: Option<&[String]>, after: &[String]) -> String {
    let names = |pins: &[String]| {
        if pins.is_empty() {
            "none".to_owned()
        } else {
            pins.join(", ")
        }
    };
    match before {
        Some(old) if old != after => format!("{}  →  {}", names(old), names(after)),
        _ => names(after),
    }
}

fn samples(blueprint: &Blueprint, text: &str) -> anyhow::Result<BTreeMap<String, Value>> {
    anyhow::ensure!(
        text.len() <= 64 * 1024,
        "Use at most 64 KiB of test inputs."
    );
    let values: BTreeMap<String, Value> = serde_json::from_str(text)
        .map_err(|_| anyhow::anyhow!("Enter one JSON object keyed by the proposed input names."))?;
    for name in &blueprint.inputs {
        anyhow::ensure!(
            values.contains_key(name),
            "Supply a test value for “{name}”."
        );
    }
    anyhow::ensure!(
        values.len() == blueprint.inputs.len(),
        "Remove undeclared test inputs."
    );
    Ok(values)
}

impl Review {
    pub(super) fn new(
        previous: Option<Blueprint>,
        candidate: Blueprint,
        generated: bool,
        window: &mut Window,
        cx: &mut Context<LooseleafApp>,
    ) -> Self {
        let values: BTreeMap<_, _> = candidate.inputs.iter().map(|name| (name, 0)).collect();
        let sample = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line(true)
                .default_value(serde_json::json!(values).to_string())
        });
        let sample_changes = cx.subscribe(&sample, |app, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(Modal::Library(lib)) = &mut app.modal
                && let Some(review) = lib.form.as_mut().and_then(|form| form.review.as_mut())
                && review.sample == input
            {
                review.result = None;
                if let Some(job) = lib.job.take() {
                    job.store(true, Ordering::Release);
                }
                cx.notify();
            }
        });
        Self {
            _sample_changes: sample_changes,
            previous,
            candidate,
            generated,
            sample,
            result: None,
        }
    }

    pub(super) fn focus(&self, app: &LooseleafApp, busy: bool, cx: &App) -> Vec<FocusHandle> {
        let mut handles = vec![app.focus_modal_cancel.clone()];
        if !busy {
            handles.push(self.sample.focus_handle(cx));
        }
        handles.push(app.focus_modal_aux.clone());
        if self.generated && !busy {
            handles.push(app.focus_modal_primary.clone());
        }
        handles
    }

    pub(super) fn reveal(&self, lib: &Library, focus: &FocusHandle, cx: &App) {
        if focus == &self.sample.focus_handle(cx) {
            lib.scroll.scroll_to_bottom();
        }
    }
}

impl LooseleafApp {
    pub(super) fn review_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = self.modal.as_mut() else {
            return;
        };
        let Some(form) = lib.form.as_mut() else {
            return;
        };
        if lib.job.is_some() || lib.saving || form.review.is_some() {
            return;
        }
        let draft = form.read(cx);
        if let Err(error) = draft.check_source() {
            lib.message = Some(error.to_string());
        } else {
            form.review = Some(Review::new(
                form.initial.clone(),
                draft.blueprint,
                false,
                window,
                cx,
            ));
            lib.message = None;
            lib.scroll = ScrollHandle::new();
            self.focus_modal_cancel.focus(window);
        }
        cx.notify();
    }

    pub(in crate::app) fn dismiss_review(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(&self.modal, Some(Modal::Library(lib)) if lib.form.as_ref().is_some_and(|form| form.review.is_some()))
        {
            self.finish_review(false, window, cx);
            return true;
        }
        false
    }

    fn finish_review(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = self.modal.as_mut() else {
            return;
        };
        let Some(form) = lib.form.as_mut() else {
            return;
        };
        if accept && lib.job.is_some() {
            return;
        }
        let Some(review) = form.review.take() else {
            return;
        };
        if let Some(job) = lib.job.take() {
            job.store(true, Ordering::Release);
        }
        if accept && review.generated {
            let bp = review.candidate;
            for (field, value) in
                form.fields[2..]
                    .iter()
                    .zip([bp.inputs.join(", "), bp.outputs.join(", "), bp.code])
            {
                field.update(cx, |input, cx| input.set_value(value, window, cx));
            }
            form.confirm_delete = false;
        }
        lib.scroll = ScrollHandle::new();
        form.fields[4].focus_handle(cx).focus(window);
        cx.notify();
    }

    fn test_review(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = self.modal.as_mut() else {
            return;
        };
        let Some(review) = lib.form.as_mut().and_then(|form| form.review.as_mut()) else {
            return;
        };
        if let Some(job) = lib.job.take() {
            job.store(true, Ordering::Release);
            cx.notify();
            return;
        }
        let inputs = match samples(&review.candidate, &review.sample.read(cx).value()) {
            Ok(inputs) => inputs,
            Err(e) => {
                review.result = Some(Err(e.to_string()));
                lib.scroll.scroll_to_bottom();
                cx.notify();
                return;
            }
        };
        let definition = review.candidate.clone();
        review.result = None;
        let cancel = Arc::new(AtomicBool::new(false));
        lib.job = Some(cancel.clone());
        let signal = cancel.clone();
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_spawn(async move {
                    crate::execution::test_blueprint(&definition, &inputs, &signal)
                        .and_then(|values| Ok(serde_json::to_string(&values)?))
                        .map_err(|error| error.to_string())
                })
                .await;
            let _ = weak.update(cx, |app, cx| {
                let Some(Modal::Library(lib)) = app.modal.as_mut() else {
                    return;
                };
                if !lib
                    .job
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &cancel))
                {
                    return;
                }
                lib.job = None;
                if let Some(review) = lib.form.as_mut().and_then(|form| form.review.as_mut()) {
                    review.result = Some(result);
                    lib.scroll.scroll_to_bottom();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_review(
        &self,
        lib: &Library,
        review: &Review,
        max_w: Pixels,
        max_h: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = lib.job.is_some();
        let width = max_w.min(px(644.)) - px(42.);
        let previous = review.previous.as_ref();
        let next = &review.candidate;
        let code = |id: &'static str, source: &str| {
            div()
                .id(id)
                .w(width)
                .flex_none()
                .max_h(px(145.))
                .overflow_scroll()
                .p(px(10.))
                .rounded(px(7.))
                .border_1()
                .border_color(rgb(d::LINE))
                .bg(rgb(d::SUNKEN))
                .font_family("monospace")
                .text_size(px(12.5))
                .line_height(px(19.))
                .whitespace_nowrap()
                .child(source.to_owned())
        };
        let fields = |label: &'static str, content: String| {
            div()
                .flex_none()
                .flex()
                .gap(px(8.))
                .child(caption(label).w(px(62.)))
                .child(hint(content).w(width - px(70.)))
        };
        let mut body = div().id("node-review-scroll").size_full().flex().flex_col()
            .gap(px(10.)).p(px(20.)).overflow_y_scroll().track_scroll(&lib.scroll)
            .child(hint(if review.generated {
                "Compare the model’s proposal with your draft. Choose Use proposal to update the form, then save or apply it separately."
            } else {
                "Check the draft before saving or applying it. The canvas and library stay unchanged during testing."
            }))
            .child(fields("Inputs", pins(previous.map(|p| p.inputs.as_slice()), &next.inputs)))
            .child(fields("Outputs", pins(previous.map(|p| p.outputs.as_slice()), &next.outputs)));
        if let Some(old) = previous {
            if lib.form.as_ref().is_some_and(|form| form.target.is_some())
                && (old.inputs.iter().any(|name| !next.inputs.contains(name))
                    || old.outputs.iter().any(|name| !next.outputs.contains(name)))
            {
                body = body.child(hint("Disconnect affected wires before applying. Removed inputs lose their saved values.").text_color(rgb(d::WARNING)));
            }
            if !old.code.is_empty() && old.code != next.code {
                body = body
                    .child(caption("Previous Lua"))
                    .child(code("previous-lua", &old.code));
            }
        }
        body = body
            .child(caption(if review.generated { "Proposed Lua" } else { "Draft Lua" }))
            .child(code("candidate-lua", &next.code))
            .child(caption("Test inputs · JSON object"))
            .child(Input::new(&review.sample).w(width).h(px(64.)).flex_none()
                .font_family("monospace").text_size(px(13.)).line_height(px(19.))
                .px(px(9.)).py(px(6.)).rounded(px(7.)).border_1()
                .border_color(rgb(d::LINE)).bg(rgb(d::SUNKEN)).disabled(busy))
            .child(hint("Test locally runs only this code in an isolated LuaJIT worker. Samples and results stay here."));
        if let Some(result) = &review.result {
            let (label, value, color) = match result {
                Ok(text) => ("Last test · outputs", text, d::SUCCESS),
                Err(text) => ("Last test · error", text, d::DANGER),
            };
            body = body
                .child(caption(label).text_color(rgb(color)))
                .child(code("test-result", value));
        }
        let back = with_focus(
            button(
                "reject-node",
                if review.generated { "Discard" } else { "Back" },
                None,
                Tone::Secondary,
                true,
                32.,
            ),
            &self.focus_modal_cancel,
        )
        .on_click(cx.listener(|app, _, w, cx| app.finish_review(false, w, cx)));
        let test = with_focus(
            button(
                "test-node",
                if busy { "Stop test" } else { "Test locally" },
                None,
                Tone::Selected,
                true,
                32.,
            ),
            &self.focus_modal_aux,
        )
        .on_click(cx.listener(|app, _, _, cx| app.test_review(cx)));
        let mut footer = modal_footer().child(back).child(div().flex_1()).child(test);
        if review.generated {
            footer = footer.child(
                with_focus(
                    button(
                        "accept-node",
                        "Use proposal",
                        None,
                        Tone::Primary,
                        !busy,
                        32.,
                    ),
                    &self.focus_modal_primary,
                )
                .when(!busy, |b| {
                    b.on_click(cx.listener(|app, _, w, cx| app.finish_review(true, w, cx)))
                }),
            );
        }
        chrome::dialog_overlay("review-overlay")
            .child(
                modal_frame(644., max_w, max_h)
                    .h(px(664.).min(max_h))
                    .child(modal_header(
                        d::ACCENT,
                        "Review Lua and pins",
                        None,
                        None,
                        cx,
                    ))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(body)
                            .child(Scrollbar::vertical(&lib.scroll)),
                    )
                    .child(footer),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{example, pins, samples};

    #[test]
    fn review_shows_removed_added_and_reordered_pins() {
        let before = vec!["a".into(), "b".into()];
        assert_eq!(
            pins(Some(&before), &["b".into(), "a".into()]),
            "a, b  →  b, a"
        );
        assert_eq!(pins(Some(&before), &[]), "a, b  →  none");
        assert_eq!(pins(Some(&[]), &before), "none  →  a, b");
        assert_eq!(pins(Some(&before), &before), "a, b");
    }

    #[test]
    fn sample_must_match_new_pin_names_and_budget() {
        let mut bp = example().blueprint;
        bp.inputs = vec!["value".into()];
        let values = samples(&bp, r#"{"value":[12,"abc"]}"#).unwrap();
        assert_eq!(values["value"], serde_json::json!([12, "abc"]));
        for text in [
            r#"{}"#,
            r#"{"other":123}"#,
            r#"{"value":1,"extra":2}"#,
            "abc",
            "[]",
            &" ".repeat(65537),
        ] {
            assert!(samples(&bp, text).is_err());
        }
    }
}
