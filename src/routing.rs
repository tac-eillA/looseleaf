//! Private role preferences and explicit, credential-free loopback checks.
//! Real turns still go through agent::start / start_proposal, including the
//! existing Pi adapter for local inference. A pin never grants tool access.

use crate::agent::{self, LocalConfig, Model, Source};
use crate::{disk, picker, store::Store};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::time::{Duration, Instant};

const FILE: &str = "model-routes.json";
const MAX_FILE: u64 = 64 * 1024;
const MAX_RESPONSE: u64 = 256 * 1024;
const MAX_PER_ENDPOINT: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Role {
    Chat,
    Build,
    Proposal,
    Generation,
}

impl Role {
    pub const ALL: [Self; 4] = [Self::Chat, Self::Build, Self::Proposal, Self::Generation];

    pub fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Build => "Build",
            Self::Proposal => "Proposals",
            Self::Generation => "Generation",
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Source", rename_all = "kebab-case")]
enum Provider {
    Pi,
    Codex,
    ClaudeCode,
    OpenCode,
    Local,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    #[serde(with = "Provider")]
    source: Source,
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint: Option<Endpoint>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    base_url: String,
    key_env: String,
}

impl Target {
    pub fn new(model: &Model, local: &LocalConfig) -> Result<Self> {
        let candidate = Self {
            source: model.source,
            id: model.id.clone(),
            endpoint: (model.source == Source::Local).then(|| Endpoint {
                base_url: local.base_url.clone(),
                key_env: local.key_env.clone(),
            }),
        };
        candidate.validate()?;
        Ok(candidate)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            !self.id.is_empty()
                && self.id.len() <= 512
                && !self.id.starts_with('-')
                && !self.id.chars().any(|c| c.is_control() || c.is_whitespace()),
            "Invalid model identifier"
        );
        ensure!(
            self.endpoint.is_some() == (self.source == Source::Local),
            "Invalid provider"
        );
        if let Some(ep) = &self.endpoint {
            ensure!(
                ep.base_url.len() <= 2048
                    && picker::validate_base_url(&ep.base_url).as_ref() == Ok(&ep.base_url)
                    && agent::validate_key_env_name(&ep.key_env).as_ref() == Ok(&ep.key_env),
                "Invalid endpoint or key reference"
            );
        }
        Ok(())
    }

    pub fn description(&self) -> String {
        match &self.endpoint {
            Some(ep) => {
                let auth = if ep.key_env.is_empty() {
                    ""
                } else {
                    "  ·  key reference"
                };
                format!("{}  ·  {}{auth}", ep.base_url, self.id)
            }
            None => format!("{}  ·  {}", self.source.title(), self.id),
        }
    }

    fn selection(&self) -> (Model, LocalConfig) {
        let local = match &self.endpoint {
            Some(ep) => LocalConfig {
                base_url: ep.base_url.clone(),
                key_env: ep.key_env.clone(),
            },
            None => LocalConfig {
                base_url: String::new(),
                key_env: String::new(),
            },
        };
        (
            Model {
                source: self.source,
                id: self.id.clone(),
                label: self.id.clone(),
            },
            local,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Routes {
    version: u8,
    pub pins: BTreeMap<Role, Target>,
}

impl Default for Routes {
    fn default() -> Self {
        Self {
            version: 1,
            pins: BTreeMap::new(),
        }
    }
}

impl Routes {
    fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported routes version");
        for target in self.pins.values() {
            target.validate()?;
        }
        Ok(())
    }

    pub fn resolve(&self, role: Role, model: &Model, local: &LocalConfig) -> (Model, LocalConfig) {
        self.pins
            .get(&role)
            .map_or_else(|| (model.clone(), local.clone()), Target::selection)
    }

    pub fn load(store: &Store) -> Result<Self> {
        let Some(file) = disk::open_private_file_if_exists(&store.root().join(FILE))? else {
            return Ok(Self::default());
        };
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX_FILE as usize, "Routes file is too large");
        let routes: Self = serde_json::from_slice(&bytes)?;
        routes.validate()?;
        Ok(routes)
    }

    pub fn save(&self, store: &Store, previous: &Self) -> Result<()> {
        self.validate()?;
        let lock = disk::open_private_lock_file(&store.root().join("model-routes.lock"))?;
        lock.try_lock()?;
        ensure!(Self::load(store)? == *previous, "Stale model routes");
        let bytes = serde_json::to_vec_pretty(self)?;
        ensure!(bytes.len() <= MAX_FILE as usize, "Routes file is too large");
        disk::atomic_write(&store.root().join(FILE), &bytes)?;
        Ok(())
    }
}

/// Only literal loopback destinations, even if DNS or the proxy environment
/// is untrusted. Never scan a configured remote URL or replay a key reference.
fn probe_base(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(&picker::validate_base_url(raw).ok()?).ok()?;
    match url.host()? {
        url::Host::Ipv4(ip) if ip.is_loopback() => {}
        url::Host::Ipv6(ip) if ip.is_loopback() => {}
        url::Host::Domain("localhost") => url.set_host(Some("127.0.0.1")).ok()?,
        _ => return None,
    }
    if !matches!(url.path(), "/" | "/v1" | "/v1/") || url.port() == Some(0) {
        return None;
    }
    url.set_path("/v1");
    Some(url.to_string())
}

pub(crate) fn probe_bases(local: &LocalConfig) -> Vec<String> {
    let mut bases = vec![];
    if let Some(base) = probe_base(&local.base_url) {
        bases.push(base);
    }
    for port in [11434, 1234, 8080, 8000] {
        let base = format!("http://127.0.0.1:{port}/v1");
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    bases
}

fn query(base: &str, model: Option<&str>) -> Result<Value> {
    ensure!(
        probe_base(base).as_deref() == Some(base),
        "Invalid local probe URL"
    );
    let timeout = if model.is_some() { 20 } else { 2 };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .max_response_header_size(32 * 1024)
        .timeout_global(Some(Duration::from_secs(timeout)))
        .build()
        .into();
    let mut response = if let Some(id) = model {
        agent
            .post(format!("{base}/chat/completions"))
            .send_json(json!({
                "model": id,
                "messages": [{"role":"user", "content":"Reply with OK."}],
                "max_tokens": 16,
                "stream": false
            }))?
    } else {
        agent.get(format!("{base}/models")).call()?
    };
    ensure!(response.status().is_success(), "Unexpected HTTP status");
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE)
        .read_to_vec()?;
    Ok(serde_json::from_slice(&body)?)
}

fn parse_models(base: &str, models: &Value) -> Vec<Target> {
    let mut found = vec![];
    let Some(items) = models["data"].as_array() else {
        return found;
    };
    for id in items.iter().filter_map(|row| row["id"].as_str()) {
        let target = Target {
            source: Source::Local,
            id: id.to_owned(),
            endpoint: Some(Endpoint {
                base_url: base.to_owned(),
                key_env: String::new(),
            }),
        };
        if target.validate().is_ok() && !found.contains(&target) {
            found.push(target);
        }
        if found.len() == MAX_PER_ENDPOINT {
            break;
        }
    }
    found
}

pub(crate) fn discover(bases: &[String]) -> Vec<Target> {
    bases
        .iter()
        .filter_map(|base| {
            let data = query(base, None).ok()?;
            Some(parse_models(base, &data))
        })
        .flatten()
        .collect()
}

/// Drop all response text and diagnostics at the worker boundary. A successful
/// HTTP response alone isn't evidence that inference produced text.
pub(crate) fn test_inference(target: &Target) -> Option<Duration> {
    let ep = target.endpoint.as_ref()?;
    if !ep.key_env.is_empty() || target.validate().is_err() {
        return None;
    }
    let start = Instant::now();
    let result = query(&ep.base_url, Some(&target.id)).ok()?;
    let message = &result["choices"][0]["message"];
    (result["error"].is_null()
        && message["role"] == "assistant"
        && !message["content"].as_str()?.trim().is_empty()
        && message["tool_calls"].is_null())
    .then(|| start.elapsed())
}

#[cfg(test)]
mod tests;
