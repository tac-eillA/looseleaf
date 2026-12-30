use std::collections::HashSet;

use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Utc};
use roxmltree::{Document, ParsingOptions};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::MAX_BYTES;

const ROWS: usize = 512;
const COLUMNS: usize = 64;

pub(super) fn parse_csv(text: &str) -> Result<Value> {
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let headers = reader.headers()?.clone();
    ensure!(
        (1..=COLUMNS).contains(&headers.len())
            && headers
                .iter()
                .all(|key| !key.trim().is_empty() && key.len() <= 128)
            && headers.iter().collect::<HashSet<_>>().len() == headers.len(),
        "Use unique named columns."
    );
    let mut out = Vec::new();
    let mut budget = MAX_BYTES;
    for record in reader.records() {
        let record = record?;
        ensure!(out.len() < ROWS, "Too many records.");
        budget = budget
            .checked_sub(headers.as_slice().len() + record.as_slice().len())
            .context("Result too large.")?;
        out.push(Value::Object(
            headers
                .iter()
                .zip(record.iter())
                .map(|(k, v)| (k.to_owned(), v.into()))
                .collect(),
        ));
    }
    Ok(Value::Array(out))
}

pub(super) fn format_csv(input: &Value) -> Result<Value> {
    let rows = input.as_array().context("Expected records.")?;
    ensure!((1..=ROWS).contains(&rows.len()), "Invalid row count.");
    let first = rows[0].as_object().context("Expected records.")?;
    ensure!(
        (1..=COLUMNS).contains(&first.len()),
        "Invalid column count."
    );
    let mut writer = csv::Writer::from_writer(Vec::new());
    for name in first.keys() {
        ensure!(
            !name.trim().is_empty() && name.len() <= 128,
            "Invalid column name."
        );
        plain_cell(name)?;
    }
    writer.write_record(first.keys())?;
    for row in rows {
        let record = row.as_object().context("Expected records.")?;
        ensure!(record.keys().eq(first.keys()), "Mismatched columns.");
        for value in record.values() {
            match value {
                Value::Null => writer.write_field("")?,
                Value::String(text) => {
                    plain_cell(text)?;
                    writer.write_field(text)?;
                }
                Value::Number(_) | Value::Bool(_) => writer.write_field(value.to_string())?,
                _ => bail!("Expected scalar values."),
            }
        }
        writer.write_record(None::<&[u8]>)?;
    }
    Ok(Value::String(String::from_utf8(writer.into_inner()?)?))
}

// Avoid producing formulas that can run when the CSV is opened in a spreadsheet.
fn plain_cell(text: &str) -> Result<()> {
    ensure!(
        !text.trim_start().starts_with(['=', '@', '+', '-'])
            || text.trim().parse::<f64>().is_ok_and(f64::is_finite),
        "Spreadsheet formulas are not supported."
    );
    Ok(())
}

pub(super) fn feed(text: &str) -> Result<Value> {
    let doc = Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 16_384,
            ..Default::default()
        },
    )?;
    let root = doc.root_element();
    let (list, item) = match root.tag_name().name() {
        "rss" => (
            root.children()
                .find(|n| n.has_tag_name("channel"))
                .context("Missing channel.")?,
            "item",
        ),
        "RDF" => (root, "item"),
        "feed" => (root, "entry"),
        _ => bail!("Expected RSS or Atom."),
    };
    let mut out = Vec::new();
    for entry in list.children().filter(|n| n.has_tag_name(item)).take(50) {
        let field = |name: &str| entry.children().find(|node| node.has_tag_name(name));
        let text = |name: &str| field(name).and_then(|n| n.text()).unwrap_or("").trim();
        let link = field("link")
            .and_then(|node| node.attribute("href"))
            .unwrap_or_else(|| text("link"));
        out.push(json!({
            "title": text("title"),
            "link": link,
            "date": if item == "entry" { text("updated") } else { text("pubDate") },
        }));
    }
    Ok(Value::Array(out))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    summary: String,
    start: String,
    end: String,
    #[serde(default)]
    description: String,
}

pub(super) fn calendar(input: &Value) -> Result<String> {
    let event = Event::deserialize(input)?;
    let start = DateTime::parse_from_rfc3339(&event.start)?.with_timezone(&Utc);
    let end = DateTime::parse_from_rfc3339(&event.end)?.with_timezone(&Utc);
    ensure!(
        end.timestamp() > start.timestamp() && !event.summary.trim().is_empty(),
        "Check event details."
    );
    let timestamp = |date: DateTime<Utc>| date.format("%Y%m%dT%H%M%SZ").to_string();
    let mut result = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Looseleaf//Workflow//EN\r\nBEGIN:VEVENT\r\nUID:{}@looseleaf.local\r\nDTSTAMP:{}\r\nDTSTART:{}\r\nDTEND:{}\r\n",
        Uuid::new_v4(),
        timestamp(Utc::now()),
        timestamp(start),
        timestamp(end)
    );
    for (field, text) in [
        ("SUMMARY", event.summary),
        ("DESCRIPTION", event.description),
    ] {
        let escaped = text
            .replace('\\', "\\\\")
            .replace(',', "\\,")
            .replace(';', "\\;")
            .replace("\r\n", "\n")
            .replace(['\r', '\n'], "\\n");
        ensure!(
            !escaped.chars().any(char::is_control),
            "Invalid calendar text."
        );
        let mut len = 0;
        for c in format!("{field}:{escaped}").chars() {
            if len + c.len_utf8() > 75 {
                result.push_str("\r\n ");
                len = 1;
            }
            result.push(c);
            len += c.len_utf8();
        }
        result.push_str("\r\n");
    }
    result.push_str("END:VEVENT\r\nEND:VCALENDAR\r\n");
    Ok(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    #[serde(default)]
    subject: String,
    body: String,
}

pub(super) fn mailto(to: &str, input: &Value) -> Result<String> {
    let Draft { subject, body } = match input {
        Value::String(body) => Draft {
            subject: String::new(),
            body: body.clone(),
        },
        input => Draft::deserialize(input)?,
    };
    ensure!(
        !subject.chars().any(char::is_control) && !body.contains('\0'),
        "Invalid mail text."
    );
    let encode = |s: &str| {
        url::form_urlencoded::byte_serialize(s.as_bytes())
            .collect::<String>()
            .replace('+', "%20")
    };
    let target = format!(
        "mailto:{to}?subject={}&body={}",
        encode(&subject),
        encode(&body)
    );
    ensure!(target.len() <= 4096, "Draft too long.");
    Ok(target)
}
