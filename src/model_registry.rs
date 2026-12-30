//! Committed provider choice and independently cancellable discovery probes.
//! Draft endpoint fields and list rendering belong to the picker.
use crate::agent::{self, LocalConfig, Model, Source};

#[derive(Default)]
pub(crate) struct Discovery {
    sequence: u64,
    active: Option<agent::CancellationHandle>,
}

impl Discovery {
    pub fn pending(&self) -> bool {
        self.active.is_some()
    }
    pub fn cancel(&mut self) {
        if let Some(handle) = self.active.take() {
            handle.cancel();
        }
    }
    pub fn begin(&mut self) -> (u64, agent::CancellationHandle) {
        self.cancel();
        self.sequence = self.sequence.wrapping_add(1);
        let handle = agent::CancellationHandle::new();
        self.active = Some(handle.clone());
        (self.sequence, handle)
    }
    pub fn accept(&mut self, id: u64) -> bool {
        id == self.sequence
            && self
                .active
                .take()
                .is_some_and(|handle| !handle.is_cancelled())
    }
}
impl Drop for Discovery {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(crate) struct ModelRegistry {
    pub model: Model,
    pub local: LocalConfig,
    pub attention: bool,
    pub discovery: Discovery,
}

impl ModelRegistry {
    pub fn new(model: Model, local: LocalConfig) -> Self {
        Self {
            model,
            local,
            attention: false,
            discovery: Discovery::default(),
        }
    }
    pub fn select(&mut self, model: Model, local: LocalConfig) {
        self.discovery.cancel();
        self.model = model;
        self.local = local;
        self.attention = false;
    }
    pub fn startup_probe(
        &mut self,
    ) -> Option<impl FnOnce() -> (u64, anyhow::Result<Vec<Model>>) + use<>> {
        if self.discovery.pending() {
            return None;
        }
        let (id, cancel) = self.discovery.begin();
        let local = self.local.clone();
        Some(move || {
            let result = if agent::cli_available(Source::Pi) {
                agent::discover_cancellable(Source::Pi, &local, &cancel)
            } else {
                Ok(Vec::new())
            };
            (id, result)
        })
    }
    /// Only a newly selected default needs persistence.
    pub fn finish(&mut self, id: u64, result: anyhow::Result<Vec<Model>>) -> anyhow::Result<bool> {
        if !self.discovery.accept(id) || !self.model.id.trim().is_empty() {
            return Ok(false);
        }
        self.attention = true;
        let Some(model) = result?.into_iter().next() else {
            return Ok(false);
        };
        self.model = model;
        self.attention = false;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_selection_wins_over_late_startup_discovery() {
        let model = |id: &str| Model {
            source: Source::Pi,
            id: id.into(),
            label: id.into(),
        };
        let local = LocalConfig {
            base_url: String::new(),
            key_env: String::new(),
        };
        let mut registry = ModelRegistry::new(model(""), local.clone());
        let (id, cancel) = registry.discovery.begin();
        registry.select(model("chosen"), local);
        assert!(cancel.is_cancelled());
        assert!(!registry.finish(id, Ok(vec![model("late")])).unwrap());
        assert_eq!(registry.model.id, "chosen");
        assert!(!registry.attention);
    }

    #[test]
    fn replacement_invalidates_old_probes() {
        let mut d = Discovery::default();
        let (old, cancel) = d.begin();
        let (next, _) = d.begin();
        assert!(cancel.is_cancelled());
        assert!(!d.accept(old));
        assert!(d.accept(next));
        assert!(!d.accept(next));
        let (last, _) = d.begin();
        d.cancel();
        assert!(!d.accept(last));
    }
}
