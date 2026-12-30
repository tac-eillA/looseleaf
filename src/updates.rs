//! Manual, stable-channel updates. No workspace, preference or remote response
//! can supply a repository URL, executable path, or install command.
use semver::Version;
use serde::Deserialize;
use std::time::Duration;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Verified, cancel_install, install_on_exit};

#[cfg(not(target_os = "linux"))]
pub enum Verified {}

#[cfg(not(target_os = "linux"))]
impl Verified {
    pub fn schedule(self) {
        match self {}
    }
}

#[cfg(not(target_os = "linux"))]
pub fn install_on_exit() -> std::io::Result<()> {
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn cancel_install() {}

const API: &str = "https://api.github.com/repos/tac-eillA/looseleaf/releases";
const METADATA_LIMIT: u64 = 512 * 1024;
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const NOTES: &str = "Looseleaf
Aero is now Looseleaf. Open your existing canvases and import your previous project backups.

Agent supervision
Review context, choose models by role, inspect tasks and usage, and review Git changes after approved builds. Check for updates when you choose.

Automation and voice
Review per-canvas recipes, manage triggers and jobs, and use push-to-talk for chat and node descriptions.

Workflows and projects
Step through LuaJIT branches, test reusable functions, recover canvas snapshots and search local work.

Canvas and setup
Organize groups, frames and saved views, customize shortcuts, and use Home, Help and local diagnostics.";

#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    #[cfg(target_os = "linux")]
    #[serde(default)]
    immutable: bool,
    #[cfg(target_os = "linux")]
    assets: Vec<linux::Asset>,
}

#[derive(Clone)]
pub struct Release {
    version: Version,
    notes: String,
    #[cfg(target_os = "linux")]
    package: Option<linux::Package>,
}

impl Release {
    pub fn version(&self) -> &Version {
        &self.version
    }

    pub fn newer(&self) -> bool {
        Version::parse(CURRENT).is_ok_and(|current| self.version > current)
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }

    /// Availability is checked off the UI thread when fetching metadata.
    pub fn download_info(&self) -> Option<(u64, &str)> {
        #[cfg(target_os = "linux")]
        if let Some(package) = &self.package {
            return Some((package.size, &package.digest));
        }
        None
    }

    pub fn download(&self) -> Result<Verified, &'static str> {
        #[cfg(target_os = "linux")]
        if let Some(package) = &self.package {
            return linux::download(package);
        }
        Err("This version requires a manual install.")
    }
}

fn client(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .max_response_header_size(32 * 1024)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_resolve(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent(concat!("Looseleaf/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

pub fn check() -> Result<Release, &'static str> {
    let mut response = client(15)
        .get(format!("{API}/latest"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| match error {
            ureq::Error::StatusCode(404) => "No public stable release was found.",
            ureq::Error::StatusCode(403 | 429) => "GitHub refused the request. Try again later.",
            _ => "Could not check GitHub Releases. Check your connection and try again.",
        })?;
    if response.status() != 200 {
        return Err("GitHub did not return a release.");
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(METADATA_LIMIT)
        .read_to_vec()
        .map_err(|_| "Could not read the release information.")?;
    parse(&bytes).ok_or("Unexpected release information. Use your usual installation method.")
}

fn parse(bytes: &[u8]) -> Option<Release> {
    let data: Metadata = serde_json::from_slice(bytes).ok()?;
    let tag = data.tag_name.strip_prefix('v').unwrap_or(&data.tag_name);
    let version = Version::parse(tag).ok()?;
    if data.draft || data.prerelease || !version.pre.is_empty() || !version.build.is_empty() {
        return None;
    }
    let mut notes = data
        .body
        .as_deref()
        .unwrap_or_default()
        .chars()
        .filter(|&c| {
            c == '\n'
                || !c.is_control()
                    && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        });
    let mut text = notes.by_ref().take(12_000).collect::<String>();
    if notes.next().is_some() {
        text.push_str("\n… Notes shortened for display.");
    }
    if text.trim().is_empty() {
        text = "No changelog was supplied for this release.".into();
    }
    #[cfg(target_os = "linux")]
    let package = linux::package(&data, &version).filter(|_| linux::installation().is_ok());
    Some(Release {
        version,
        notes: text,
        #[cfg(target_os = "linux")]
        package,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_releases_only_and_numeric_ordering() {
        let release = |tag: &str, draft: bool, prerelease: bool| {
            parse(
                &serde_json::to_vec(&serde_json::json!({
                    "tag_name": tag, "draft": draft, "prerelease": prerelease,
                    "body": null, "assets": []
                }))
                .unwrap(),
            )
        };
        let old = release("0.0.1", false, false).unwrap();
        assert!(!old.newer());
        assert!(old.download_info().is_none());
        assert!(old.notes().contains("No changelog"));
        assert!(!release(CURRENT, false, false).unwrap().newer());
        let new = release("v22.10.0", false, false).unwrap();
        assert!(new.newer());
        assert!(new.version() > release("22.2.0", false, false).unwrap().version());
        assert!(new.download().is_err());
        assert!(release("1.0.0", true, false).is_none());
        assert!(release("1.0.0", false, true).is_none());
        for tag in [
            "v",
            "v1",
            "1.2.3+a",
            "v1.2.3-beta",
            "v2.3.4/../../",
            "02.3.4",
        ] {
            assert!(release(tag, false, false).is_none());
        }
    }

    #[test]
    fn notes_are_bounded_plain_text_and_control_characters_removed() {
        let payload = serde_json::json!({
            "tag_name":"v2.1.0", "prerelease":false, "draft":false, "assets":[],
            "body": format!("Note\r\n\u{202e}\0{}", "⚡".repeat(50_000))
        });
        let release = parse(&serde_json::to_vec(&payload).unwrap()).unwrap();
        assert!(release.notes().starts_with("Note\n⚡"));
        assert!(release.notes().ends_with("shortened for display."));
        assert!(release.notes().chars().count() < 12_100);
        assert!(parse(b"{}").is_none());
    }
}
