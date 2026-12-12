//! The JSON Schemas of `spec/schema/`, embedded, and the check of a document against them.

use anyhow::{Result, anyhow, bail};
use referencing::{Registry, Resource};
use serde_json::Value;

const SCHEMAS: [(&str, &str, &str); 6] = [
    (
        "session",
        "urn:loopless:session:0",
        include_str!("../../../../spec/schema/session.schema.json"),
    ),
    (
        "item",
        "urn:loopless:item:0",
        include_str!("../../../../spec/schema/item.schema.json"),
    ),
    (
        "run",
        "urn:loopless:run:0",
        include_str!("../../../../spec/schema/run.schema.json"),
    ),
    (
        "event",
        "urn:loopless:event:0",
        include_str!("../../../../spec/schema/event.schema.json"),
    ),
    (
        "hook",
        "urn:loopless:hook:0",
        include_str!("../../../../spec/schema/hook.schema.json"),
    ),
    (
        "cell",
        "urn:loopless:cell:0",
        include_str!("../../../../spec/schema/cell.schema.json"),
    ),
];

/// `loopless.session/0` gives `session`; an unknown name or major version is an error (H11).
pub fn kind_of(doc: &Value) -> Result<&'static str> {
    let s = doc
        .get("schema")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("no `schema` field"))?;
    for (name, _, _) in SCHEMAS {
        if s == format!("loopless.{name}/0") {
            return Ok(name);
        }
    }
    bail!("unknown schema `{s}`")
}

/// Schema errors of `doc` against schema `kind`; empty when it passes.
pub fn schema_errors(kind: &str, doc: &Value) -> Result<Vec<String>> {
    let mut parsed = Vec::new();
    for (name, uri, text) in SCHEMAS {
        parsed.push((name, uri, serde_json::from_str::<Value>(text)?));
    }
    let mut builder = Registry::new();
    for (_, uri, v) in &parsed {
        builder = builder
            .add(uri, Resource::from_contents(v.clone()))
            .map_err(|e| anyhow!("schema registry: {e}"))?;
    }
    let registry = builder
        .prepare()
        .map_err(|e| anyhow!("schema registry: {e}"))?;
    let (_, _, schema) = parsed
        .iter()
        .find(|(n, _, _)| *n == kind)
        .ok_or_else(|| anyhow!("no schema `{kind}`"))?;
    let validator = jsonschema::options()
        .with_registry(&registry)
        .build(schema)
        .map_err(|e| anyhow!("schema `{kind}`: {e}"))?;
    Ok(validator.iter_errors(doc).map(|e| e.to_string()).collect())
}

/// Schema errors, then the named rules for the kinds that have some. Returns `(kind, problems)`:
/// schema errors as text, rule violations as their ids (`R3`).
pub fn check(doc: &Value) -> Result<(&'static str, Vec<String>)> {
    let kind = kind_of(doc)?;
    Ok((kind, check_as(kind, doc)?))
}

/// As `check`, with the kind chosen by the caller (a document may carry a wrong `schema`).
pub fn check_as(kind: &str, doc: &Value) -> Result<Vec<String>> {
    let mut problems = schema_errors(kind, doc)?;
    if problems.is_empty() && kind == "session" {
        problems.extend(
            super::rules::session_rules(doc)
                .into_iter()
                .map(String::from),
        );
    }
    Ok(problems)
}
