//! An inert, private companion to one canvas. Authority comes from a fresh
//! review of the exact, immutable recipe and graph, never from deserialization.
use super::{operations::Operation, triggers::Trigger};
use crate::{execution, graph::Graph};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const MAX_TEXT: usize = 32 * 1024;
const MAX_STEPS: usize = 64;
const MAX_DEPTH: usize = 6;
const MAX_VALUE: usize = 64 * 1024;
const BUDGET: Duration = Duration::from_secs(60);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    #[serde(default)]
    pub trigger: Trigger,
    #[serde(default)]
    input: Value,
    #[serde(default)]
    pub notify: bool,
    steps: Vec<Step>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Call(Operation),
    Canvas {
        node: Uuid,
        output: String,
    },
    Pick(String),
    DelayMs(u32),
    Branch {
        pointer: String,
        equals: Value,
        then: Vec<Step>,
        #[serde(default)]
        otherwise: Vec<Step>,
    },
    Repeat {
        times: u8,
        steps: Vec<Step>,
    },
    Retry {
        attempts: u8,
        wait_ms: u32,
        steps: Vec<Step>,
    },
}

#[derive(Default)]
pub struct Review {
    pub folder: &'static str,
    pub scopes: Vec<String>,
    pub credentials: BTreeSet<String>,
    pub limit: usize,
    pub uses_graph: bool,
}

fn pointer_ok(path: &str) -> bool {
    (path.is_empty() || path.starts_with('/'))
        && path.len() <= 512
        && !path.chars().any(char::is_control)
}

impl Operation {
    fn retry_safe(&self) -> bool {
        matches!(
            self,
            Self::ReadFile { .. }
                | Self::SqliteRows { .. }
                | Self::HttpGet { .. }
                | Self::Rss { .. }
                | Self::ParseJson
                | Self::FormatJson
                | Self::ParseCsv
                | Self::FormatCsv
                | Self::GithubIssues { .. }
        )
    }
}

impl Recipe {
    pub fn parse(text: &str, graph: &Graph, folder: &'static str) -> Result<(Self, Review)> {
        ensure!(text.len() <= MAX_TEXT, "Keep the recipe under 32 KiB.");
        // First enforce serde_json's depth limit independently of the recursive
        // enum decoder. Do not put any part of the user's input into errors.
        let decode_error = |e: serde_json::Error| {
            anyhow::anyhow!(
                "Check the recipe fields and JSON at line {}, column {}.",
                e.line(),
                e.column()
            )
        };
        serde_json::from_str::<Value>(text).map_err(decode_error)?;
        let recipe: Self = serde_json::from_str(text).map_err(decode_error)?;
        recipe.trigger.validate()?;
        let mut review = Review {
            folder,
            ..Review::default()
        };
        review.limit = review.check(&recipe.steps, graph, 0, false)?;
        if let Trigger::Webhook { credential, .. } = &recipe.trigger {
            ensure!(
                !review.credentials.contains(credential),
                "Use a dedicated webhook credential."
            );
            review.credentials.insert(credential.clone());
        }
        ensure!(
            review.credentials.len() <= 8,
            "Use up to eight credential references."
        );
        Ok((recipe, review))
    }

    pub fn initial_input(&self) -> Option<String> {
        (!self.input.is_null()).then(|| self.input.to_string())
    }

    pub fn run(
        &self,
        graph: &Graph,
        cancel: &AtomicBool,
        mut native: impl FnMut(&Operation, &Value, Instant) -> Result<Value>,
    ) -> Result<Value> {
        let mut run = Run {
            graph,
            cancel,
            native: &mut native,
            remaining: MAX_STEPS,
            deadline: Instant::now() + BUDGET,
            bytes: 0,
        };
        run.block(&self.steps, self.input.clone())
    }
}

impl Review {
    // Bound *expanded* work before running either arm, even for nested loops.
    fn check(
        &mut self,
        steps: &[Step],
        graph: &Graph,
        depth: usize,
        retrying: bool,
    ) -> Result<usize> {
        ensure!(
            depth <= MAX_DEPTH && !steps.is_empty(),
            "Use nonempty blocks, nested at most six levels."
        );
        let mut total = 0;
        for step in steps {
            total += 1;
            let line = match step {
                Step::Call(op) => {
                    op.validate()?;
                    if retrying {
                        ensure!(op.retry_safe(), "Retries may only contain read-only steps.");
                    }
                    if let Some(name) = op.credential() {
                        self.credentials.insert(name.to_owned());
                    }
                    op.scope(self.folder)
                }
                Step::Canvas { node, output } => {
                    let n = graph
                        .node(*node)
                        .filter(|n| {
                            n.blueprint
                                .as_ref()
                                .is_some_and(|b| b.outputs.contains(output))
                        })
                        .ok_or_else(|| {
                            anyhow::anyhow!("Choose an existing LuaJIT node and output.")
                        })?;
                    self.uses_graph = true;
                    format!(
                        "Run LuaJIT branch {:?} and prerequisites offline → {output:?} ({node})",
                        n.title
                    )
                }
                Step::Pick(pointer) => {
                    ensure!(pointer_ok(pointer), "Use a JSON pointer such as /0/title.");
                    format!("Select {pointer:?}")
                }
                Step::DelayMs(ms) => {
                    ensure!(*ms <= 30_000, "A delay can last at most 30 seconds.");
                    format!("Wait {ms} ms")
                }
                Step::Branch {
                    pointer,
                    equals,
                    then,
                    otherwise,
                } => {
                    ensure!(pointer_ok(pointer), "Use a JSON pointer such as /0/title.");
                    self.line(depth, format!("If {pointer:?} equals {equals}"));
                    let yes = self.check(then, graph, depth + 1, retrying)?;
                    let no = if otherwise.is_empty() {
                        0
                    } else {
                        self.line(depth, "Otherwise".into());
                        self.check(otherwise, graph, depth + 1, retrying)?
                    };
                    total += yes.max(no);
                    "End condition".into()
                }
                Step::Repeat { times, steps } => {
                    ensure!((1..=16).contains(times), "Repeat 1 to 16 times.");
                    self.line(depth, format!("Repeat {times} times"));
                    total += usize::from(*times) * self.check(steps, graph, depth + 1, retrying)?;
                    "End loop".into()
                }
                Step::Retry {
                    attempts,
                    wait_ms,
                    steps,
                } => {
                    ensure!(
                        (2..=4).contains(attempts) && *wait_ms <= 5000,
                        "Use 2 to 4 attempts and wait at most 5 seconds."
                    );
                    self.line(
                        depth,
                        format!("Try up to {attempts} times, {wait_ms} ms apart"),
                    );
                    total += usize::from(*attempts) * self.check(steps, graph, depth + 1, true)?;
                    "End retry".into()
                }
            };
            self.line(depth, line);
            ensure!(
                total <= MAX_STEPS && self.scopes.len() <= 128,
                "Limit each job to 64 steps including loops and retries."
            );
        }
        Ok(total)
    }

    fn line(&mut self, depth: usize, label: String) {
        self.scopes.push(format!("{}{label}", "› ".repeat(depth)));
    }
}

struct Run<'a> {
    graph: &'a Graph,
    cancel: &'a AtomicBool,
    native: &'a mut dyn FnMut(&Operation, &Value, Instant) -> Result<Value>,
    deadline: Instant,
    remaining: usize,
    bytes: usize,
}

impl Run<'_> {
    fn check(&self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Acquire), "Job stopped.");
        ensure!(Instant::now() < self.deadline, "Job exceeded 60 seconds.");
        Ok(())
    }

    fn wait(&self, ms: u32) -> Result<()> {
        let until = Instant::now() + Duration::from_millis(ms.into());
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            self.check()?;
            std::thread::sleep(left.min(Duration::from_millis(25)));
        }
        self.check()
    }

    fn block(&mut self, steps: &[Step], mut value: Value) -> Result<Value> {
        for step in steps {
            self.check()?;
            ensure!(self.remaining > 0, "Step budget exhausted.");
            self.remaining -= 1;
            value = match step {
                Step::Call(op) => (self.native)(op, &value, self.deadline)?,
                Step::Canvas { node, output } => {
                    let request = execution::Request {
                        scope: execution::Scope::Branch(*node),
                        variables: [("automation".into(), serde_json::to_string(&value)?)].into(),
                        ..Default::default()
                    };
                    let report =
                        execution::run_until(self.graph, self.cancel, request, self.deadline)
                            .map_err(|_| anyhow::anyhow!("LuaJIT branch stopped."))?;
                    report
                        .nodes
                        .get(node)
                        .and_then(|n| n.output(output))
                        .cloned()
                        .filter(|_| report.first_failure.is_none())
                        .ok_or_else(|| {
                            anyhow::anyhow!("Branch failed. Check its inputs and output in Debug.")
                        })?
                }
                Step::Pick(pointer) => value
                    .pointer(pointer)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("Missing JSON value."))?,
                Step::DelayMs(ms) => {
                    self.wait(*ms)?;
                    value
                }
                Step::Branch {
                    pointer,
                    equals,
                    then,
                    otherwise,
                } => {
                    let branch = if value.pointer(pointer) == Some(equals) {
                        then
                    } else {
                        otherwise
                    };
                    self.block(branch, value)?
                }
                Step::Repeat { times, steps } => {
                    for _ in 0..*times {
                        value = self.block(steps, value)?;
                    }
                    value
                }
                Step::Retry {
                    attempts,
                    wait_ms,
                    steps,
                } => {
                    let mut left = *attempts;
                    loop {
                        match self.block(steps, value.clone()) {
                            Ok(result) => break result,
                            Err(err) if left <= 1 => return Err(err),
                            Err(_) => {
                                left -= 1;
                                self.wait(*wait_ms)?;
                            }
                        }
                    }
                }
            };
            self.check()?;
            let size = serde_json::to_vec(&value)?.len();
            self.bytes += size;
            ensure!(
                size <= MAX_VALUE && self.bytes <= 4 * 1024 * 1024,
                "Job data exceeded the size limit."
            );
        }
        Ok(value)
    }
}
