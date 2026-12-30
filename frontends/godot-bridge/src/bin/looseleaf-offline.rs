//! The runtime starts its own executable as a fresh worker for each node.
//! A standalone helper keeps that behavior separate from the Godot host.
use anyhow::Result;
use looseleaf_domain::graph::Graph;
use looseleaf_runtime::{
    execution::{self, Outcome},
    reading::{Brief, Plan},
};
use serde_json::{Value, json};
use std::io::Read;
use std::sync::atomic::AtomicBool;

fn run(live: bool) -> Result<Value> {
    let mut text = String::new();
    std::io::stdin()
        .lock()
        .take(128 * 1024 * 1024 + 1)
        .read_to_string(&mut text)?;
    let graph = Graph::from_json(&text)?;
    let report = execution::run(
        &graph,
        &AtomicBool::new(false),
        execution::Request {
            allow_feeds: live,
            ..Default::default()
        },
    )?;
    let mut results = Vec::new();
    for id in graph.dependency_order()? {
        let Some(outcome) = report.nodes.get(&id) else {
            continue;
        };
        let text = match outcome {
            Outcome::Done(values) => {
                if let Some(brief) = Brief::from_outputs(values) {
                    brief.text()
                } else if let Some(plan) = Plan::from_outputs(values) {
                    let mut lines = vec![format!(
                        "{} · {} minutes",
                        plan.schedule.day, plan.schedule.minutes
                    )];
                    for (slot, paper) in plan.schedule.slots.iter().zip(plan.papers) {
                        lines.push(format!(
                            "{} min · {}\n{}\n{}",
                            slot.minutes, slot.task, paper.title, paper.url
                        ));
                    }
                    lines.join("\n\n")
                } else {
                    values
                        .iter()
                        .map(|(key, value)| {
                            let text = match value {
                                Value::String(s) => s.clone(),
                                _ => value.to_string(),
                            };
                            format!("{key}: {text}")
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            }
            Outcome::Blocked(error) => format!("Blocked: {error}"),
            Outcome::Failed(error) => format!("Failed: {error}"),
        };
        results.push(json!({"id":id, "title":graph.node(id).unwrap().title, "text":text}));
    }
    let mut response = json!({"results":results});
    if report.first_failure.is_some() {
        response["error"] = json!("Some functions failed. Check their inputs and code.");
    } else if report.nodes.is_empty() {
        response["error"] = json!("Add a function from the library to run this canvas.");
    }
    Ok(response)
}

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(execution::WORKER_ARG.as_ref()) {
        std::process::exit(execution::worker_main());
    }
    let live = std::env::args_os().nth(1).as_deref() == Some("--live".as_ref());
    let response = run(live).unwrap_or_else(|e| json!({"error":e.to_string(),"results":[]}));
    println!("{response}");
}
