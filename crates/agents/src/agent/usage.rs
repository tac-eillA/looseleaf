//! Numeric, per-run usage from provider envelopes. Never scan assistant text
//! for a token count or infer a price. The original adapter still handles the
//! same line and owns all error, cancellation and proposal policy decisions.
use super::Source;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

// Monitoring is optional and runs on the stream reader. Skip large payloads
// and borrow the envelope, so even tool results and images aren't copied.
const MAX_EVENT: usize = 512 * 1024;
const MAX_USAGE: usize = 16 * 1024;
const MAX_STEPS: usize = 1024;

#[derive(Default, Copy, Clone, Debug, PartialEq)]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    /// Cache reads, cache writes and reasoning can be subsets of other
    /// counters. Keep the provider's own numbers, without summing across fields.
    pub cached: Option<u64>,
    pub cache_write: Option<u64>,
    pub reasoning: Option<u64>,
    pub cost_usd: Option<f64>,
}

impl Usage {
    /// A cumulative field is meaningful only if every step reported it.
    fn plus(self, next: Self) -> Self {
        let add = |a: Option<u64>, b: Option<u64>| a?.checked_add(b?);
        Self {
            input: add(self.input, next.input),
            output: add(self.output, next.output),
            cached: add(self.cached, next.cached),
            cache_write: add(self.cache_write, next.cache_write),
            reasoning: add(self.reasoning, next.reasoning),
            cost_usd: self
                .cost_usd
                .zip(next.cost_usd)
                .map(|(a, b)| a + b)
                .filter(|v| v.is_finite()),
        }
    }
}

#[derive(Deserialize)]
struct Wire<'a> {
    #[serde(rename = "type")]
    kind: Option<&'a str>,
    role: Option<&'a str>,
    id: Option<&'a str>,
    turn_id: Option<&'a str>,
    #[serde(borrow)]
    message: Option<&'a RawValue>,
    #[serde(borrow)]
    messages: Option<&'a RawValue>,
    #[serde(borrow)]
    part: Option<&'a RawValue>,
    #[serde(borrow)]
    usage: Option<&'a RawValue>,
    #[serde(borrow)]
    tokens: Option<&'a RawValue>,
    #[serde(borrow)]
    cost: Option<&'a RawValue>,
    #[serde(borrow)]
    total_cost_usd: Option<&'a RawValue>,
}

fn numbers(raw: Option<&RawValue>) -> Value {
    raw.map(RawValue::get)
        .filter(|s| s.len() <= MAX_USAGE)
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default()
}

fn usd(n: &Value) -> Option<f64> {
    n.as_f64().filter(|&v| v.is_finite() && v >= 0.)
}

fn pi(message: &Wire<'_>, source: Source) -> Usage {
    let u = numbers(message.usage);
    let mut usage = Usage {
        input: u["input"].as_u64(),
        output: u["output"].as_u64(),
        cached: u["cacheRead"].as_u64(),
        cache_write: u["cacheWrite"].as_u64(),
        ..Default::default()
    };
    // Pi initializes usage to zeros when streaming counters are unavailable.
    // Looseleaf's generated Local model definition also has no price schedule.
    if [usage.input, usage.output, usage.cached, usage.cache_write]
        .iter()
        .all(|n| n.unwrap_or(0) == 0)
    {
        usage = Usage::default();
    }
    if source == Source::Pi {
        usage.cost_usd = usd(&u["cost"]["total"]).filter(|&v| v > 0.);
    }
    usage
}

fn claude(message: &Wire<'_>) -> Usage {
    let u = numbers(message.usage);
    Usage {
        input: u["input_tokens"].as_u64(),
        output: u["output_tokens"].as_u64(),
        cached: u["cache_read_input_tokens"].as_u64(),
        cache_write: u["cache_creation_input_tokens"].as_u64(),
        cost_usd: usd(&numbers(message.total_cost_usd)),
        ..Default::default()
    }
}

fn fingerprint(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

#[derive(Default)]
pub(super) struct Meter {
    total: Option<Usage>,
    steps: usize,
    // Hashes only. IDs and message bodies are never retained.
    ids: HashSet<u64>,
    anonymous: Option<u64>,
}

impl Meter {
    fn record(&mut self, id: Option<&str>, raw: &str, next: Usage) -> Option<Usage> {
        if self.steps > MAX_STEPS {
            return None;
        }
        if let Some(id) = id.filter(|s| !s.is_empty()) {
            if !self.ids.insert(fingerprint(id)) {
                return None;
            }
        } else {
            // An identical replay before the next start is not another turn.
            let hash = fingerprint(raw);
            if self.anonymous.replace(hash) == Some(hash) {
                return None;
            }
        }
        self.steps += 1;
        self.total = Some(if self.steps > MAX_STEPS {
            // Never leave a partial total on display after reaching the cap.
            Usage::default()
        } else {
            self.total.map_or(next, |total| total.plus(next))
        });
        self.total
    }

    pub(super) fn observe(&mut self, source: Source, line: &str) -> Option<Usage> {
        if line.len() > MAX_EVENT {
            // A skipped envelope could be another billable step. Withhold
            // additive totals for this run instead of showing a partial sum.
            // A subsequent authoritative Claude result can still replace it.
            self.steps = MAX_STEPS + 1;
            return self.total.take().map(|_| Usage::default());
        }
        let event: Wire<'_> = serde_json::from_str(line).ok()?;
        match (source, event.kind?) {
            (Source::Codex, "turn.started")
            | (Source::OpenCode, "step_start")
            | (Source::Pi | Source::Local, "message_start") => {
                self.anonymous = None;
                None
            }
            (Source::Codex, "turn.completed") => {
                let u = numbers(event.usage);
                self.record(
                    event.turn_id.or(event.id),
                    line,
                    Usage {
                        input: u["input_tokens"].as_u64(),
                        output: u["output_tokens"].as_u64(),
                        cached: u["cached_input_tokens"].as_u64(),
                        reasoning: u["reasoning_output_tokens"].as_u64(),
                        ..Default::default()
                    },
                )
            }
            (Source::OpenCode, "step_finish") => {
                let raw = event.part?.get();
                let part: Wire<'_> = serde_json::from_str(raw).ok()?;
                if part.kind.is_some_and(|k| k != "step-finish") {
                    return None;
                }
                let t = numbers(part.tokens);
                self.record(
                    part.id,
                    raw,
                    Usage {
                        input: t["input"].as_u64(),
                        output: t["output"].as_u64(),
                        cached: t["cache"]["read"].as_u64(),
                        cache_write: t["cache"]["write"].as_u64(),
                        reasoning: t["reasoning"].as_u64(),
                        cost_usd: usd(&numbers(part.cost)),
                    },
                )
            }
            (Source::ClaudeCode, "assistant") => {
                // Several content blocks may refer to the same message.
                let raw = event.message?.get();
                let message: Wire<'_> = serde_json::from_str(raw).ok()?;
                self.record(Some(message.id?), raw, claude(&message))
            }
            (Source::ClaudeCode, "result") => {
                // The final result already covers every assistant turn.
                let mut usage = claude(&event);
                if event.usage.is_none() {
                    usage = Usage {
                        cost_usd: usage.cost_usd,
                        ..self.total.unwrap_or_default()
                    };
                }
                self.total = Some(usage);
                self.total
            }
            (Source::Pi | Source::Local, "message_end") => {
                let raw = event.message?.get();
                let message: Wire<'_> = serde_json::from_str(raw).ok()?;
                if message.role != Some("assistant") {
                    return None;
                }
                self.record(message.id, raw, pi(&message, source))
            }
            (Source::Pi | Source::Local, "agent_end") if self.steps == 0 => {
                // Older Pi may emit only the final messages array. Newer
                // versions repeat message_end data here, so never add both.
                let messages: Vec<&RawValue> = serde_json::from_str(event.messages?.get()).ok()?;
                if messages.len() > MAX_STEPS {
                    return None;
                }
                for raw in messages {
                    let message: Wire<'_> = serde_json::from_str(raw.get()).ok()?;
                    if message.role == Some("assistant") {
                        self.anonymous = None;
                        self.record(message.id, raw.get(), pi(&message, source));
                    }
                }
                self.total
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn codex_uses_completed_turns_and_keeps_reasoning_separate() {
        let mut meter = Meter::default();
        let line = r#"{"type":"turn.completed","usage":{"input_tokens":63,"cached_input_tokens":27,"output_tokens":24,"reasoning_output_tokens":10}}"#;
        let first = meter.observe(Source::Codex, line).unwrap();
        assert_eq!(
            first,
            Usage {
                input: Some(63),
                output: Some(24),
                cached: Some(27),
                reasoning: Some(10),
                ..Default::default()
            }
        );
        assert_eq!(meter.observe(Source::Codex, line), None);
        meter.observe(Source::Codex, r#"{"type":"turn.started"}"#);
        assert_eq!(meter.observe(Source::Codex, line), Some(first.plus(first)));
    }

    #[test]
    fn opencode_replayed_step_id_is_not_an_additional_charge() {
        let mut meter = Meter::default();
        let step = |id: &str, cost: f64| {
            json!({
                "type":"step_finish","part":{"type":"step-finish","id":id,"cost":cost,
                    "tokens":{"input":5,"output":3,"reasoning":2,"cache":{"read":1,"write":4}}}
            })
            .to_string()
        };
        let first = step("prt_one", 0.125);
        meter.observe(Source::OpenCode, &first);
        let usage = meter
            .observe(Source::OpenCode, &step("prt_two", 0.25))
            .unwrap();
        assert_eq!(
            usage,
            Usage {
                input: Some(10),
                output: Some(6),
                reasoning: Some(4),
                cached: Some(2),
                cache_write: Some(8),
                cost_usd: Some(0.375)
            }
        );
        assert_eq!(meter.observe(Source::OpenCode, &first), None);
    }

    #[test]
    fn claude_final_result_is_authoritative_over_streamed_messages() {
        let mut meter = Meter::default();
        let line = r#"{"type":"assistant","message":{"id":"msg_a","usage":{"input_tokens":4,"output_tokens":8}}}"#;
        assert_eq!(
            meter.observe(Source::ClaudeCode, line).unwrap().input,
            Some(4)
        );
        assert_eq!(meter.observe(Source::ClaudeCode, line), None);
        let result = r#"{"type":"result","subtype":"success","usage":{"input_tokens":7,"output_tokens":16,"cache_read_input_tokens":5,"cache_creation_input_tokens":2},"total_cost_usd":0.0125,"modelUsage":{"alias":{"costUSD":0.0125}}}"#;
        let usage = meter.observe(Source::ClaudeCode, result).unwrap();
        assert_eq!(
            usage,
            Usage {
                input: Some(7),
                output: Some(16),
                cached: Some(5),
                cache_write: Some(2),
                cost_usd: Some(0.0125),
                reasoning: None
            }
        );
        assert_eq!(meter.observe(Source::ClaudeCode, result), Some(usage));
    }

    #[test]
    fn claude_cost_only_result_preserves_message_counts_and_an_explicit_zero() {
        let mut meter = Meter::default();
        meter.observe(
            Source::ClaudeCode,
            r#"{"type":"assistant","message":{"id":"a","usage":{"input_tokens":20}}}"#,
        );
        let usage = meter
            .observe(
                Source::ClaudeCode,
                r#"{"type":"result","total_cost_usd":0}"#,
            )
            .unwrap();
        assert_eq!(usage.input, Some(20));
        assert_eq!(usage.cost_usd, Some(0.));
        assert_eq!(usage.output, None);
    }

    #[test]
    fn pi_counts_assistant_steps_once_and_supports_summary_only_runs() {
        let mut meter = Meter::default();
        let a = json!({"role":"assistant", "usage":{"input":4,"output":3,"cacheRead":2,"cacheWrite":1,"cost":{"total":0.125}}});
        let b = json!({"role":"assistant", "usage":{"input":10,"output":6,"cacheRead":0,"cacheWrite":2,"cost":{"total":0.25}}});
        let user = json!({"role":"user", "usage":{"input":123456}});
        let summary = json!({"type":"agent_end","messages":[user,a,b]}).to_string();
        for msg in [user, a, b] {
            meter.observe(
                Source::Pi,
                &json!({"type":"message_end","message":msg}).to_string(),
            );
        }
        let expected = Usage {
            input: Some(14),
            output: Some(9),
            cached: Some(2),
            cache_write: Some(3),
            cost_usd: Some(0.375),
            reasoning: None,
        };
        assert_eq!(meter.total, Some(expected));
        assert_eq!(meter.observe(Source::Pi, &summary), None);
        assert_eq!(
            Meter::default().observe(Source::Pi, &summary),
            Some(expected)
        );
        assert_eq!(
            Meter::default().observe(Source::Local, &summary),
            Some(Usage {
                cost_usd: None,
                ..expected
            })
        );
    }

    #[test]
    fn pi_streaming_placeholders_are_not_evidence_of_free_inference() {
        let line = r#"{"type":"message_end","message":{"role":"assistant","usage":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"cost":{"total":0}}}}"#;
        for source in [Source::Pi, Source::Local] {
            assert_eq!(
                Meter::default().observe(source, line),
                Some(Usage::default())
            );
        }
    }

    #[test]
    fn missing_invalid_or_overflowed_fields_never_look_complete() {
        let mut meter = Meter::default();
        meter.observe(Source::OpenCode,r#"{"type":"step_finish","part":{"id":"a","tokens":{"input":18446744073709551615,"output":9,"cache":{"read":5}},"cost":1e308}}"#);
        let usage = meter.observe(Source::OpenCode,r#"{"type":"step_finish","part":{"id":"b","tokens":{"input":1,"output":2},"cost":1e308}}"#).unwrap();
        assert_eq!(
            usage,
            Usage {
                output: Some(11),
                ..Default::default()
            }
        );
        let malformed = r#"{"type":"step_finish","part":{"id":"c","tokens":{"input":-1,"output":"8","cache":{"read":1.5}},"cost":-1}}"#;
        assert_eq!(
            meter.observe(Source::OpenCode, malformed),
            Some(Usage::default())
        );
        assert_eq!(
            Meter::default().observe(Source::OpenCode, malformed),
            Some(Usage::default())
        );
    }

    #[test]
    fn ignores_provider_mismatch_nested_text_non_events_and_huge_lines() {
        let mut meter = Meter::default();
        for line in [
            "non JSON",
            r#"{"type":"message_update","usage":{"input":10}}"#,
            r#"{"type":"message_end","message":{"role":"toolResult","usage":{"input":10}}}"#,
            r#"{"type":"result","total_cost_usd":99}"#,
            r#"{"type":"text","content":{"type":"message_end","message":{"role":"assistant","usage":{"input":10}}}}"#,
            &"x".repeat(MAX_EVENT + 1),
        ] {
            assert_eq!(meter.observe(Source::Pi, line), None);
        }
        assert!(meter.total.is_none());
    }

    #[test]
    fn skipped_envelopes_invalidate_partial_step_sums_but_allow_authoritative_results() {
        let mut meter = Meter::default();
        let first = r#"{"type":"assistant","message":{"id":"a","usage":{"input_tokens":20}}}"#;
        assert_eq!(
            meter.observe(Source::ClaudeCode, first).unwrap().input,
            Some(20)
        );
        assert_eq!(
            meter.observe(Source::ClaudeCode, &"x".repeat(MAX_EVENT + 1)),
            Some(Usage::default())
        );
        assert_eq!(meter.observe(Source::ClaudeCode, first), None);
        let result = r#"{"type":"result","usage":{"input_tokens":44},"total_cost_usd":1}"#;
        assert_eq!(
            meter.observe(Source::ClaudeCode, result).unwrap().input,
            Some(44)
        );
    }

    #[test]
    fn step_history_has_a_fixed_limit_and_unreports_truncated_totals() {
        let mut meter = Meter::default();
        for i in 0..MAX_STEPS + 20 {
            meter.observe(Source::Codex, &json!({"type":"turn.completed","turn_id":i.to_string(),"usage":{"input_tokens":1}}).to_string());
        }
        assert_eq!(meter.total, Some(Usage::default()));
        assert!(meter.ids.len() <= MAX_STEPS + 1);
    }
}
