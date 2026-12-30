//! A closed set of native actions. Runtime data can supply a payload but never
//! the resource, request method, credential name or application to invoke.

use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod files;
mod formats;
mod network;
pub(crate) use files::{file_target, validate_path};

const MAX_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    ReadFile {
        path: String,
    },
    CreateFile {
        path: String,
    },
    SqliteRows {
        path: String,
        table: String,
    },
    HttpGet {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential: Option<String>,
    },
    HttpPost {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential: Option<String>,
    },
    Rss {
        url: String,
    },
    #[serde(deserialize_with = "no_fields")]
    ParseJson,
    #[serde(deserialize_with = "no_fields")]
    FormatJson,
    #[serde(deserialize_with = "no_fields")]
    ParseCsv,
    #[serde(deserialize_with = "no_fields")]
    FormatCsv,
    GithubIssues {
        owner: String,
        repo: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential: Option<String>,
    },
    MailDraft {
        to: String,
    },
    CalendarEvent {
        path: String,
    },
    OpenBrowser {
        url: String,
    },
}

// Serde normally ignores extra keys in an internally tagged unit variant,
// even with deny_unknown_fields. Reject them in recipes and triggers too.
pub(crate) fn no_fields<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    Empty::deserialize(deserializer).map(|_| ())
}

impl Operation {
    pub fn credential(&self) -> Option<&str> {
        match self {
            Self::HttpGet { credential, .. }
            | Self::HttpPost { credential, .. }
            | Self::GithubIssues { credential, .. } => credential.as_deref(),
            _ => None,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(name) = self.credential() {
            ensure!(
                (1..=48).contains(&name.len())
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
                "Use a credential reference, not a token."
            );
        }
        match self {
            Self::ReadFile { path } => validate_path(path)?,
            Self::CreateFile { path } => {
                validate_path(path)?;
                ensure!(
                    matches!(
                        path.rsplit_once('.').map(|(_, s)| s),
                        Some("txt" | "json" | "csv" | "md" | "xml" | "ics")
                    ),
                    "Use a .txt, .json, .csv, .md, .xml or .ics file."
                );
            }
            Self::SqliteRows { path, table } => {
                validate_path(path)?;
                ensure!(
                    (1..=64).contains(&table.len())
                        && table
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                        && !table.to_ascii_lowercase().starts_with("sqlite_"),
                    "Choose a simple SQLite table name."
                );
            }
            Self::HttpGet { url, .. }
            | Self::HttpPost { url, .. }
            | Self::Rss { url }
            | Self::OpenBrowser { url } => network::validate_url(url)?,
            Self::GithubIssues { owner, repo, .. } => {
                ensure!(
                    (1..=39).contains(&owner.len())
                        && (1..=100).contains(&repo.len())
                        && owner
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        && !matches!(repo.as_str(), "." | "..")
                        && repo
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                    "Check the GitHub owner and repository."
                );
            }
            Self::MailDraft { to } => {
                let (name, host) = to.split_once('@').context("Enter one mail recipient.")?;
                ensure!(
                    (1..=64).contains(&name.len())
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
                        && network::valid_domain(host),
                    "Enter one mail recipient."
                );
            }
            Self::CalendarEvent { path } => {
                validate_path(path)?;
                ensure!(path.ends_with(".ics"), "Use an .ics file.");
            }
            Self::ParseJson | Self::FormatJson | Self::ParseCsv | Self::FormatCsv => (),
        }
        Ok(())
    }

    pub fn scope(&self, folder: &str) -> String {
        if self.validate().is_err() {
            return "Invalid action".into();
        }
        let mut scope = match self {
            Self::ReadFile { path } => format!("Read {folder}/{path}"),
            Self::CreateFile { path } => format!("Create {folder}/{path}"),
            Self::SqliteRows { path, table } => format!("Read table {table} in {folder}/{path}"),
            Self::HttpGet { url, .. } => format!("GET {url}"),
            Self::HttpPost { url, .. } => format!("POST input to {url}"),
            Self::Rss { url } => format!("Read RSS/Atom from {url}"),
            Self::ParseJson => "Parse JSON".into(),
            Self::FormatJson => "Format JSON".into(),
            Self::ParseCsv => "Parse CSV".into(),
            Self::FormatCsv => "Format CSV".into(),
            Self::GithubIssues { owner, repo, .. } => {
                format!("Read GitHub issues from {owner}/{repo}")
            }
            Self::MailDraft { to } => format!("Open mail draft with input to {to}"),
            Self::CalendarEvent { path } => format!("Create event in {folder}/{path}"),
            Self::OpenBrowser { url } => format!("Open in browser: {url}"),
        };
        if let Some(name) = self.credential() {
            scope.push_str(&format!(" (credential {name})"));
        }
        scope
    }

    pub fn execute(&self, input: &Value, secret: Option<&str>, workspace: &Path) -> Result<Value> {
        self.validate()?;
        ensure!(
            secret.is_some() == self.credential().is_some(),
            "Check the credential reference."
        );
        if let Some(token) = secret {
            ensure!(
                (1..=4096).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic()),
                "Use a bearer token."
            );
        }
        ensure!(
            serde_json::to_vec(input)?.len() <= MAX_BYTES,
            "Input too large."
        );

        // Never surface library errors or context chains that may quote a
        // malformed input, response, URL, credential or private path.
        let result = self
            .perform(input, secret, workspace)
            .map_err(|_| anyhow!("Native action failed."))?;
        let wire = serde_json::to_string(&result)?;
        ensure!(
            wire.len() <= MAX_BYTES && !secret.is_some_and(|s| wire.contains(s)),
            "Invalid native result."
        );
        Ok(result)
    }

    fn perform(&self, input: &Value, secret: Option<&str>, workspace: &Path) -> Result<Value> {
        match self {
            Self::ReadFile { path } => files::read(workspace, path),
            Self::CreateFile { path } => {
                let contents = match input {
                    Value::String(text) => text.as_bytes().to_owned(),
                    value => serde_json::to_vec(value)?,
                };
                files::create(workspace, path, &contents)
            }
            Self::SqliteRows { path, table } => files::sqlite(workspace, path, table),
            Self::HttpGet { url, .. } => network::http(url, None, secret),
            Self::HttpPost { url, .. } => network::http(url, Some(input), secret),
            Self::Rss { url } => network::rss(url),
            Self::ParseJson => Ok(serde_json::from_str(
                input.as_str().context("Expected text.")?,
            )?),
            Self::FormatJson => Ok(Value::String(serde_json::to_string(input)?)),
            Self::ParseCsv => formats::parse_csv(input.as_str().context("Expected text.")?),
            Self::FormatCsv => formats::format_csv(input),
            Self::GithubIssues { owner, repo, .. } => network::github(owner, repo, secret),
            Self::MailDraft { to } => open_target(&formats::mailto(to, input)?),
            Self::CalendarEvent { path } => {
                files::create(workspace, path, formats::calendar(input)?.as_bytes())
            }
            Self::OpenBrowser { url } => open_target(url),
        }
    }
}

fn open_target(target: &str) -> Result<Value> {
    open::that_detached(target)?;
    Ok(serde_json::json!({"requested":true}))
}

#[cfg(test)]
mod tests;
