//! Usage extractors (`spec/adapters.md`, A2 to A7): a pure function from the agent's stdout
//! bytes to usage, a claim, and the final message. Unknown is `null`, never 0.

use serde_json::{Value, json};

pub struct Extract {
    pub usage: Value,
    /// `ok`, `failed` or `infra`, with a detail. What the agent said about itself: never success.
    pub claim: Option<(String, String)>,
    pub final_message: Option<String>,
    /// Name and version written in `agent.adapter`; `None` for the `none` extractor.
    pub adapter: Option<&'static str>,
    /// The model the agent reported, when its output says.
    pub model: Option<String>,
    /// File paths the agent read with its file tool; `None` when the adapter cannot tell.
    pub reads: Option<Vec<String>>,
}

fn metric(value: Option<u64>, source: &str) -> Value {
    value.map_or(Value::Null, |v| json!({"value": v, "source": source}))
}

pub fn null_usage() -> Value {
    json!({
        "tokens_in": null, "tokens_out": null, "cache_read": null, "cache_write": null,
        "cost_usd": null, "turns": null, "tool_calls": null
    })
}

/// The built-in `none`: no usage. The final message is the tail of stdout, so that any command
/// that prints its conclusion works.
pub fn none(stdout: &[u8]) -> Extract {
    let text = String::from_utf8_lossy(stdout);
    let t = text.trim();
    let tail: String = if t.chars().count() > 4000 {
        t.chars().skip(t.chars().count() - 4000).collect()
    } else {
        t.to_string()
    };
    Extract {
        usage: null_usage(),
        claim: None,
        final_message: (!tail.is_empty()).then_some(tail),
        adapter: None,
        model: None,
        reads: None,
    }
}

/// The built-in `claude-stream-json/1` (`claude -p --output-format stream-json --verbose`).
pub fn claude_stream_json(stdout: &[u8]) -> Extract {
    let text = String::from_utf8_lossy(stdout);
    let mut result: Option<Value> = None;
    let mut tool_calls = 0u64;
    let mut model: Option<String> = None;
    let mut reads: Vec<String> = Vec::new();
    let mut per_message: std::collections::BTreeMap<String, [u64; 4]> =
        std::collections::BTreeMap::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue; // a truncated last line is fine (A3)
        };
        match v.get("type").and_then(Value::as_str) {
            Some("result") => result = Some(v),
            Some("system") if v["subtype"] == "init" => {
                model = v["model"].as_str().map(String::from);
            }
            Some("assistant") => {
                let msg = &v["message"];
                if let Some(blocks) = msg["content"].as_array() {
                    tool_calls += blocks.iter().filter(|b| b["type"] == "tool_use").count() as u64;
                    reads.extend(
                        blocks
                            .iter()
                            .filter(|b| b["type"] == "tool_use" && b["name"] == "Read")
                            .filter_map(|b| b["input"]["file_path"].as_str().map(String::from)),
                    );
                }
                if let (Some(id), Some(u)) = (msg["id"].as_str(), msg.get("usage")) {
                    let g = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    per_message.insert(
                        id.to_string(),
                        [
                            g("input_tokens"),
                            g("output_tokens"),
                            g("cache_read_input_tokens"),
                            g("cache_creation_input_tokens"),
                        ],
                    );
                }
            }
            _ => {}
        }
    }
    let any_assistant = !per_message.is_empty() || tool_calls > 0;
    let tools = if any_assistant {
        Some(tool_calls)
    } else {
        None
    };
    let Some(r) = result else {
        let sum = |i: usize| per_message.values().map(|m| m[i]).sum::<u64>();
        let usage = if per_message.is_empty() {
            null_usage()
        } else {
            json!({
                "tokens_in": metric(Some(sum(0)), "derived"),
                "tokens_out": metric(Some(sum(1)), "derived"),
                "cache_read": metric(Some(sum(2)), "derived"),
                "cache_write": metric(Some(sum(3)), "derived"),
                "cost_usd": null, "turns": null,
                "tool_calls": metric(tools, "derived"),
            })
        };
        return Extract {
            usage,
            claim: None,
            final_message: None,
            adapter: Some("claude-stream-json/1"),
            model,
            reads: Some(reads),
        };
    };
    let u = &r["usage"];
    let g = |k: &str| u.get(k).and_then(Value::as_u64);
    let cost = r.get("total_cost_usd").and_then(Value::as_f64);
    let usage = json!({
        "tokens_in": metric(g("input_tokens"), "reported"),
        "tokens_out": metric(g("output_tokens"), "reported"),
        "cache_read": metric(g("cache_read_input_tokens"), "reported"),
        "cache_write": metric(g("cache_creation_input_tokens"), "reported"),
        "cost_usd": cost.map_or(Value::Null, |c| json!({"value": c, "source": "reported"})),
        "turns": metric(r.get("num_turns").and_then(Value::as_u64), "reported"),
        "tool_calls": metric(tools, "derived"),
    });
    let subtype = r
        .get("subtype")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let is_error = r.get("is_error").and_then(Value::as_bool).unwrap_or(false);
    let message = r.get("result").and_then(Value::as_str).unwrap_or("");
    let infra = is_error
        && cost.is_none_or(|c| c == 0.0)
        && [
            "authentication",
            "authenticated",
            "login",
            "credit balance",
            "api key",
        ]
        .iter()
        .any(|k| message.to_lowercase().contains(k));
    let status = if infra {
        "infra"
    } else if subtype == "success" && !is_error {
        "ok"
    } else {
        "failed"
    };
    let detail: String = subtype.chars().take(300).collect();
    Extract {
        usage,
        claim: Some((status.to_string(), detail)),
        final_message: (!message.is_empty()).then(|| message.to_string()),
        adapter: Some("claude-stream-json/1"),
        model,
        reads: Some(reads),
    }
}

pub fn by_name(name: &str, stdout: &[u8]) -> Extract {
    match name {
        "claude-stream-json" => claude_stream_json(stdout),
        _ => none(stdout),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real recording from `tests/fixtures/claude/real_ts05.jsonl` (claude 2.1.326).
    #[test]
    fn reads_a_real_claude_stream() {
        let raw = std::fs::read("tests/fixtures/claude/real_ts05.jsonl").unwrap();
        let e = claude_stream_json(&raw);
        let u = &e.usage;
        assert_eq!(u["tokens_in"]["value"], 14);
        assert_eq!(u["tokens_out"]["value"], 1926);
        assert_eq!(u["cache_read"]["value"], 301_926);
        assert_eq!(u["cache_write"]["value"], 38_064);
        assert_eq!(u["turns"]["value"], 7);
        assert_eq!(u["tool_calls"]["value"], 6);
        assert_eq!(u["cost_usd"]["value"], 0.2017366);
        assert_eq!(e.model.as_deref(), Some("claude-sonnet-5-5"));
        assert_eq!(e.claim.as_ref().map(|c| c.0.as_str()), Some("ok"));
        assert!(
            e.final_message
                .is_some_and(|m| m.starts_with("`withoutBase`"))
        );
    }
}

#[cfg(test)]
mod reads_tests {
    use super::*;

    #[test]
    fn a_read_tool_call_is_a_read() {
        let l = r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","name":"Read","input":{"file_path":"/o/resources/design.md"}},{"type":"tool_use","name":"Bash","input":{"command":"ls"}}],"usage":{"input_tokens":1,"output_tokens":1}}}"#;
        let e = claude_stream_json(l.as_bytes());
        assert_eq!(e.reads, Some(vec!["/o/resources/design.md".to_string()]));
        assert!(none(b"x").reads.is_none());
    }
}

#[cfg(test)]
mod name_tests {
    use super::super::harness::agent_name_of;

    #[test]
    fn an_interpreter_names_its_script() {
        let a = |v: &[&str]| {
            agent_name_of(
                None,
                &v.iter().map(|s| (*s).to_string()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(a(&["sh", "/x/examples/agents/claude.sh"]), "claude");
        assert_eq!(a(&["/usr/bin/claude", "-p"]), "claude");
        assert_eq!(a(&["sh", "-c", "echo"]), "sh");
    }
}
