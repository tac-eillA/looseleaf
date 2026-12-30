//! Process-local run identity. No document identity, permissions or worker protocol.
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RunId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Terminal {
    Completed,
    Failed,
    Cancelled,
    Paused,
    StorageLimit,
    Expired,
}

pub(crate) struct Lifecycle<P> {
    pub id: RunId,
    pub progress: P,
    cancel: Arc<AtomicBool>,
    terminal: Option<Terminal>,
}

impl<P> Lifecycle<P> {
    pub fn new(progress: P) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: RunId(NEXT.fetch_add(1, Ordering::Relaxed)),
            progress,
            cancel: Arc::default(),
            terminal: None,
        }
    }
    pub fn current(&mut self, id: RunId) -> Option<&mut P> {
        (self.id == id && self.terminal.is_none()).then_some(&mut self.progress)
    }
    pub fn cancel(&self) -> bool {
        self.terminal.is_none() && !self.cancel.swap(true, Ordering::AcqRel)
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    pub fn finish(&mut self, id: RunId, result: Terminal) -> Option<Terminal> {
        self.current(id)?;
        self.terminal = Some(if self.cancelled() {
            Terminal::Cancelled
        } else {
            result
        });
        self.terminal
    }
    pub fn terminal(&self) -> Option<Terminal> {
        self.terminal
    }
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }
    pub fn worker(&self) -> Worker {
        WORKERS.track(&self.cancel)
    }
}

// Track the worker's lifetime separately from the UI owner. Agent processes
// have their own process-group reapers and shutdown deadline.
#[derive(Default)]
struct Workers(Mutex<Vec<Weak<WorkerSignal>>>);
static WORKERS: Workers = Workers(Mutex::new(Vec::new()));
struct WorkerSignal {
    cancel: Arc<AtomicBool>,
}
pub(crate) struct Worker(Arc<WorkerSignal>);
impl std::ops::Deref for Worker {
    type Target = AtomicBool;
    fn deref(&self) -> &AtomicBool {
        &self.0.cancel
    }
}
impl Workers {
    fn track(&self, flag: &Arc<AtomicBool>) -> Worker {
        let worker = Worker(Arc::new(WorkerSignal {
            cancel: flag.clone(),
        }));
        let mut list = self.0.lock().unwrap_or_else(|e| e.into_inner());
        list.retain(|w| w.strong_count() != 0);
        list.push(Arc::downgrade(&worker.0));
        worker
    }
    fn drain(&self, budget: Duration) -> bool {
        let start = Instant::now();
        loop {
            {
                let mut list = self.0.lock().unwrap_or_else(|e| e.into_inner());
                list.retain(|w| {
                    w.upgrade().is_some_and(|flag| {
                        flag.cancel.store(true, Ordering::Release);
                        true
                    })
                });
                if list.is_empty() {
                    return true;
                }
            }
            if start.elapsed() >= budget {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
pub(crate) fn shutdown(budget: Duration) -> bool {
    WORKERS.drain(budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_rejects_late_progress_and_completion_and_stop_settles_once() {
        let mut a = Lifecycle::new("first");
        let mut b = Lifecycle::new("second");
        assert!(a.cancel());
        assert!(!a.cancel());
        assert_eq!(
            a.finish(a.id, Terminal::Completed),
            Some(Terminal::Cancelled)
        );
        assert_eq!(a.finish(a.id, Terminal::Failed), None);
        assert!(a.current(a.id).is_none());
        assert!(b.current(a.id).is_none());
        assert_eq!(b.finish(a.id, Terminal::Failed), None);
        assert_eq!(b.progress, "second");
        assert_eq!(
            b.finish(b.id, Terminal::Completed),
            Some(Terminal::Completed)
        );
        assert!(!b.cancel());
    }

    #[test]
    fn shutdown_signals_and_drains_even_after_owner_drops() {
        let workers = Workers::default();
        let run = Lifecycle::new(());
        let worker = workers.track(&run.cancel);
        drop(run);
        assert!(!workers.drain(Duration::ZERO));
        assert!(worker.load(Ordering::Acquire));
        drop(worker);
        assert!(workers.drain(Duration::ZERO));
    }
}
