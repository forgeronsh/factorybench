//! What `loopless run` prints for a person: three short lines, one colour per meaning, no
//! colour when not on a terminal or when `NO_COLOR` is set. `--json` prints the report instead.

use std::io::IsTerminal;

use serde_json::Value;

pub struct Style {
    on: bool,
}

impl Style {
    pub fn stdout() -> Self {
        Self {
            on: std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none(),
        }
    }

    pub fn plain() -> Self {
        Self { on: false }
    }

    fn wrap(&self, code: &str, s: &str) -> String {
        if self.on {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }

    pub fn green(&self, s: &str) -> String {
        self.wrap("32", s)
    }

    pub fn red(&self, s: &str) -> String {
        self.wrap("31", s)
    }

    pub fn yellow(&self, s: &str) -> String {
        self.wrap("33", s)
    }

    pub fn dim(&self, s: &str) -> String {
        self.wrap("2", s)
    }

    pub fn bold(&self, s: &str) -> String {
        self.wrap("1", s)
    }
}

fn secs(v: &Value) -> String {
    format!("{:.1}s", v.as_f64().unwrap_or(0.0))
}

/// The summary of a session report, as text.
pub fn session(r: &Value, out: &std::path::Path, st: &Style) -> String {
    let kind = r["outcome"]["exit_kind"].as_str().unwrap_or("?");
    let check = r["outcome"]["check"]["result"].as_str().unwrap_or("none");
    // The work event the harness emitted is the verdict: done, unproven, blocked or failed.
    let work = std::fs::read_to_string(out.join("events.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|e| {
            e["kind"]
                .as_str()
                .and_then(|k| k.strip_prefix("work."))
                .map(String::from)
        })
        .next_back()
        .unwrap_or_else(|| kind.to_string());
    let (mark, label) = match work.as_str() {
        "done" => (st.green("v"), st.green("done")),
        "unproven" => (
            st.yellow("!"),
            st.yellow("unproven: said done, check failed"),
        ),
        "blocked" => (st.yellow("!"), st.yellow("blocked")),
        _ => (st.red("x"), st.red(kind)),
    };
    let ch = &r["outcome"]["change"];
    let change = if r["phases"]["change"].is_null() {
        "no change".to_string()
    } else {
        format!(
            "{} file{} +{} -{}",
            ch["files"],
            if ch["files"] == 1 { "" } else { "s" },
            ch["insertions"],
            ch["deletions"]
        )
    };
    let mut phases = Vec::new();
    for p in ["orient", "change", "settle", "check"] {
        if !r["phases"][p].is_null() {
            phases.push(format!("{p} {}", secs(&r["phases"][p]["dur_s"])));
        }
    }
    let mut s = format!(
        "{mark} {}  {label}  {} total  check {check}  {change}\n  {}\n",
        st.bold(r["item"]["id"].as_str().unwrap_or("")),
        secs(&r["run"]["duration_s"]),
        st.dim(&phases.join(" · ")),
    );
    if let Some(m) = r["outcome"]["conclusion"]["text"].as_str() {
        let first: String = m.lines().next().unwrap_or("").chars().take(110).collect();
        s.push_str(&format!("  {}\n", first));
    }
    for w in r["flags"]["warnings"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "  {} {}\n",
            st.yellow("warn"),
            w["code"].as_str().unwrap_or("")
        ));
    }
    s.push_str(&format!(
        "  {}\n",
        st.dim(&out.join("report.json").display().to_string())
    ));
    s
}
