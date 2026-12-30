//! Session summaries contain no free text. Live tool detail is borrowed from
//! the active chat and never copied to the diagnostic log.
use super::*;
use crate::icons::UiIcon;
use crate::skin::{self, Tone};
use agent::monitor::{self, Outcome, Usage};
use chrome::{button, col};
use hub::{caption as note, section_panel, section_title};
use ui::LooseleafStyled as _;

fn usage_line(usage: Usage) -> String {
    let mut fields = Vec::new();
    if let Some(count) = usage.input {
        fields.push(format!("{count} input tokens"));
    }
    if let Some(count) = usage.output {
        fields.push(format!("{count} output tokens"));
    }
    if let Some(count) = usage.cached {
        fields.push(format!("{count} cache read"));
    }
    if let Some(count) = usage.cache_write {
        fields.push(format!("{count} cache write"));
    }
    if let Some(count) = usage.reasoning {
        fields.push(format!("{count} reasoning"));
    }
    if let Some(cost) = usage.cost_usd {
        fields.push(if cost > 0. && cost < 0.000001 {
            "Under $0.000001".to_owned()
        } else {
            format!("${cost:.6}")
        });
    }
    if fields.is_empty() {
        return "No usage reported".into();
    }
    fields.join("  ·  ")
}

impl LooseleafApp {
    pub(super) fn supervision_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let summaries = monitor::recent();
        let mut body = div().flex().flex_col().gap(px(12.)).w_full();
        if let Some(run) = self.active_run() {
            let label = if run.graph_build {
                "Graph build"
            } else if run.action.is_some() {
                "Saved action"
            } else {
                match run.mode {
                    ComposerMode::Build => "Workspace build",
                    ComposerMode::Ask => "Read-only chat",
                }
            };
            let model = &run.model;
            let mut live = section_panel()
                .gap(px(d::SPACE_2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(skin::led(d::SUCCESS))
                        .child(section_title(label))
                        .child(note(format!("{}s", run.elapsed_secs())))
                        .child(div().flex_1())
                        .child(
                            button(
                                "supervision-stop",
                                "Stop",
                                Some((UiIcon::Stop, false)),
                                Tone::Destructive,
                                true,
                                d::BUTTON_HEIGHT,
                            )
                            .tab_index(0)
                            .on_click(cx.listener(|app, _, _, cx| app.stop_run(cx))),
                        ),
                )
                .child(note(chrome::model_description(
                    model.source.title(),
                    &model_display_label(model),
                )));
            let calls: Vec<_> = run
                .segments
                .iter()
                .rev()
                .filter_map(|s| match s {
                    LiveSegment::Tool(text) => Some(text),
                    _ => None,
                })
                .take(6)
                .collect();
            // A tool event is often also the current activity. Show it once
            // in the event list, while preserving other live status messages.
            let activity = run.live_activity();
            if calls.first().is_none_or(|call| call.trim() != activity) {
                live = live.child(note(activity.chars().take(240).collect::<String>()));
            }
            if !calls.is_empty() {
                live = live.child(
                    note("Recent tool events  ·  full details in Chat")
                        .text_color(col(d::TEXT))
                        .font_weight(FontWeight::MEDIUM),
                );
                for call in calls {
                    live = live.child(
                        skin::well().p(px(d::SPACE_2)).child(
                            note(call.chars().take(320).collect::<String>())
                                .mono(cx)
                                .text_color(col(d::TEXT)),
                        ),
                    );
                }
            }
            body = body.child(live);
        }
        let mut controls = div().flex().flex_wrap().gap(px(8.));
        for (title, glyph, action) in [
            ("Chat", UiIcon::Chat, HubAction::Chat),
            ("Git and checkpoints", UiIcon::History, HubAction::GitReview),
            ("Model routing", UiIcon::Graph, HubAction::Routing),
        ] {
            controls = controls.child(
                button(
                    title,
                    title,
                    Some((glyph, false)),
                    Tone::Secondary,
                    true,
                    d::BUTTON_HEIGHT,
                )
                .tab_index(0)
                .on_click(cx.listener(move |app, _, w, cx| app.run_hub_action(action, w, cx))),
            );
        }
        body = body.child(controls);
        let has_finished = summaries.iter().any(|s| s.outcome != Outcome::Running);
        let copy = button(
            "safe-copy",
            "Copy safe log",
            Some((UiIcon::Copy, false)),
            Tone::Secondary,
            !summaries.is_empty(),
            d::BUTTON_HEIGHT,
        )
        .when(!summaries.is_empty(), |b| {
            b.tab_index(0).on_click(cx.listener(|app, _, _, cx| {
                app.copy_text(monitor::safe_log(), cx);
            }))
        });
        let clear = button(
            "safe-clear",
            "Clear finished",
            None,
            Tone::Quiet,
            has_finished,
            d::BUTTON_HEIGHT,
        )
        .when(has_finished, |b| {
            b.tab_index(0).on_click(cx.listener(|_, _, _, cx| {
                monitor::clear_completed();
                cx.notify();
            }))
        });
        let mut log = section_panel()
            .gap(px(d::SPACE_2))
            .child(div().flex().flex_wrap().items_center().gap(px(d::SPACE_1_5))
                .child(section_title("Session log")).child(div().flex_1())
                .child(copy)
                .child(clear))
            .child(note("Copy includes version, provider, task type, outcome, duration and tool event count. No messages, paths, command text or usage."));
        if summaries.is_empty() {
            log = log.child(note("No agent requests in this session."));
        }
        for s in summaries {
            let color = match s.outcome {
                Outcome::Failed => d::DANGER,
                Outcome::Finished => d::SUCCESS,
                Outcome::Running => d::ACCENT,
                Outcome::Cancelled => d::TERTIARY,
            };
            log = log.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .border_t_1()
                    .border_color(col(d::LINE_SUBTLE))
                    .pt(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.))
                            .text_size(px(d::FONT_BODY))
                            .child(skin::led(color))
                            .child(format!(
                                "{}  ·  {}  ·  {}",
                                s.kind,
                                s.source.title(),
                                s.outcome.label()
                            ))
                            .child(div().flex_1())
                            .child(note(format!(
                                "{:.1}s  ·  Tool events  {}",
                                s.elapsed.as_secs_f32(),
                                s.tools
                            ))),
                    )
                    .when(
                        s.outcome != Outcome::Running || s.usage != Usage::default(),
                        |row| row.child(note(usage_line(s.usage))),
                    ),
            );
        }
        hub::content_page(
            "agent-tasks",
            "Agent tasks",
            "Latest 32 requests across workspaces in this session. Tokens and USD costs appear only when reported by the provider.",
            body.child(log),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Usage, usage_line};

    #[test]
    fn usage_preserves_missing_values_and_distinguishes_a_reported_zero() {
        assert_eq!(usage_line(Usage::default()), "No usage reported");
        assert_eq!(
            usage_line(Usage {
                input: Some(0),
                output: Some(20),
                ..Default::default()
            }),
            "0 input tokens  ·  20 output tokens"
        );
        assert_eq!(
            usage_line(Usage {
                cost_usd: Some(0.125),
                ..Default::default()
            }),
            "$0.125000"
        );
    }
}
