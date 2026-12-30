//! Session-only task summaries. No general-purpose message or string fields:
//! prompts, file names, tool arguments, credentials, replies and errors belong
//! to the controlled chat UI, never to the diagnostic log.
pub use super::usage::Usage;
use super::{Access, Event, Source, usage::Meter};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

const LIMIT: usize = 32;
static SESSION: Mutex<VecDeque<Ticket>> = Mutex::new(VecDeque::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Running,
    Finished,
    Failed,
    Cancelled,
}
impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Finished => "Finished",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Summary {
    pub source: Source,
    pub kind: &'static str,
    pub outcome: Outcome,
    pub elapsed: Duration,
    pub tools: usize,
    pub usage: Usage,
}

struct Task {
    start: Instant,
    summary: Summary,
    meter: Meter,
}
#[derive(Clone)]
pub(super) struct Ticket(Arc<Mutex<Task>>);

impl Ticket {
    pub(super) fn start(source: Source, access: Access, proposal: bool) -> Self {
        let kind = match (proposal, access) {
            (true, _) => "Tool-free proposal",
            (false, Access::Ask) => "Ask",
            (false, Access::Build) => "Build",
        };
        let ticket = Self(Arc::new(Mutex::new(Task {
            start: Instant::now(),
            summary: Summary {
                kind,
                source,
                outcome: Outcome::Running,
                tools: 0,
                elapsed: Duration::ZERO,
                usage: Usage::default(),
            },
            meter: Default::default(),
        })));
        let mut session = lock(&SESSION);
        session.push_front(ticket.clone());
        session.truncate(LIMIT);
        ticket
    }

    pub(super) fn line(&self, line: &str) {
        let mut task = lock(&self.0);
        let source = task.summary.source;
        if let Some(usage) = task.meter.observe(source, line) {
            task.summary.usage = usage;
        }
    }

    pub(super) fn event(&self, event: &Event) {
        if let Event::Tool(_) = event {
            lock(&self.0).summary.tools += 1;
        }
    }

    pub(super) fn finish(&self, failed: bool, cancelled: bool) {
        let mut task = lock(&self.0);
        if task.summary.outcome == Outcome::Running {
            task.summary.elapsed = task.start.elapsed();
            task.summary.outcome = if failed {
                Outcome::Failed
            } else if cancelled {
                Outcome::Cancelled
            } else {
                Outcome::Finished
            };
        }
    }

    fn snapshot(&self) -> Summary {
        let task = lock(&self.0);
        let mut summary = task.summary;
        if summary.outcome == Outcome::Running {
            summary.elapsed = task.start.elapsed();
        }
        summary
    }
}

pub fn recent() -> Vec<Summary> {
    let session = lock(&SESSION).clone();
    session.iter().map(Ticket::snapshot).collect()
}

pub fn clear_completed() {
    lock(&SESSION).retain(|t| t.snapshot().outcome == Outcome::Running);
}

/// Export only fixed labels and bounded counters. No model IDs, usage, time
/// of day, diagnostic message text or session Activity strings.
pub fn safe_log() -> String {
    use std::fmt::Write as _;
    let mut log = format!(
        "Looseleaf {} · agent events (latest first)\n",
        env!("CARGO_PKG_VERSION")
    );
    for s in recent() {
        let _ = writeln!(
            log,
            "{} | {} | {} | {} ms | Tool events {}",
            s.source.title(),
            s.kind,
            s.outcome.label(),
            s.elapsed.as_millis(),
            s.tools
        );
    }
    log
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_outcome_is_stable_and_log_cannot_copy_provider_content() {
        let ticket = Ticket::start(Source::Pi, Access::Build, true);
        ticket.event(&Event::Tool("SECRET_FIXTURE argv".into()));
        ticket.event(&Event::Text("SECRET_FIXTURE text".into()));
        ticket.event(&Event::Error("SECRET_FIXTURE diagnostic".into()));
        ticket.finish(true, true);
        ticket.finish(false, false);
        let summary = ticket.snapshot();
        assert_eq!(summary.outcome, Outcome::Failed);
        assert_eq!(summary.tools, 1);
        assert_eq!(summary.kind, "Tool-free proposal");
        assert!(!safe_log().contains("SECRET_FIXTURE"));
    }

    #[test]
    fn cancelling_a_build_is_distinct_from_a_provider_error() {
        let run = Ticket::start(Source::Local, Access::Build, false);
        assert_eq!(run.snapshot().outcome, Outcome::Running);
        run.finish(false, true);
        assert_eq!(run.snapshot().outcome, Outcome::Cancelled);
        assert_eq!(run.snapshot().kind, "Build");
    }
}
