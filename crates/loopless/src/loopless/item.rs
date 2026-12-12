//! The work item (`spec/item.md`): the intake gate and the fixed Markdown rendering.

use serde_json::{Value, json};

/// The gate (I10). It flags; the caller decides whether it blocks.
pub fn gate(item: &Value) -> Value {
    let acc = item["acceptance"].as_array().cloned().unwrap_or_default();
    let n = item["intention"].as_str().map_or(0, |s| s.chars().count());
    let has_acceptance = !acc.is_empty();
    let has_proof = acc.iter().any(|c| c.get("proof").is_some());
    let length_ok = (40..=4000).contains(&n);
    json!({
        "has_acceptance": has_acceptance, "has_proof": has_proof, "length_ok": length_ok,
        "ready": has_acceptance && has_proof && length_ok,
    })
}

/// The rendering the agent may read (`LOOPLESS_ITEM_MD`): headings only, no instruction (H13).
pub fn render_md(item: &Value, resources: &[super::resources::Staged]) -> String {
    let mut s = format!(
        "# {}\n\n{}\n",
        item["title"].as_str().unwrap_or(""),
        item["intention"].as_str().unwrap_or("")
    );
    if let Some(acc) = item["acceptance"].as_array().filter(|a| !a.is_empty()) {
        s.push_str("\n## Acceptance criteria\n\n");
        for c in acc {
            let t = c["text"].as_str().unwrap_or("");
            match (
                c["proof"]["command"].as_str(),
                c["proof"]["observe"].as_str(),
            ) {
                (Some(cmd), _) => s.push_str(&format!("- {t} (proof: `{cmd}`)\n")),
                (_, Some(o)) => s.push_str(&format!("- {t} (observe: {o})\n")),
                _ => s.push_str(&format!("- {t}\n")),
            }
        }
    }
    if let Some(c) = item["check"].as_str() {
        s.push_str(&format!("\n## Check\n\n`{c}`\n"));
    }
    if let Some(r) = item["refs"].as_array().filter(|a| !a.is_empty()) {
        s.push_str("\n## References\n\n");
        for x in r.iter().filter_map(Value::as_str) {
            s.push_str(&format!("- {x}\n"));
        }
    }
    if !resources.is_empty() {
        s.push_str("\n## Resources (read only)\n\n");
        for r in resources {
            let note = r
                .note
                .as_deref()
                .map_or(String::new(), |n| format!(": {n}"));
            s.push_str(&format!(
                "- `{}` ({}, {} bytes){note}\n",
                r.path.display(),
                r.kind,
                r.bytes
            ));
        }
    }
    s
}
