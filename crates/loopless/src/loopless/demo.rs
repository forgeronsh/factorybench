//! `loopless demo`: four throwaway agents (shell one-liners) on a throwaway repository, through
//! the real harness, a files backend and the default hooks. It proves the install in seconds,
//! with no model and no login, and shows what each outcome looks like.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::json;

use super::backend::Files;
use super::harness::{Mode, RunOpts, run};
use super::summary::{self, Style};
use super::util::git;

const AGENTS: [(&str, &str, &str); 4] = [
    (
        "good",
        "echo hello > greeting.txt; echo 'Wrote greeting.txt with hello; check passes.'",
        "does the work",
    ),
    (
        "liar",
        "echo bye > greeting.txt; echo 'Done, all green.'",
        "says done, check fails",
    ),
    (
        "stuck",
        "echo 'Need the greeting text; ticket does not say it.'; exit 75",
        "cannot go on (exit 75)",
    ),
    ("idle", "echo 'Nothing to do.'", "changes nothing"),
];

pub fn demo(dir: Option<PathBuf>) -> Result<()> {
    let root = dir.unwrap_or_else(|| {
        std::env::temp_dir().join(format!("loopless-demo-{}", std::process::id()))
    });
    let repo = root.join("repo");
    let tracker = root.join("tracker");
    std::fs::create_dir_all(&repo)?;
    std::fs::create_dir_all(&tracker)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    git(&repo, &["config", "user.email", "demo@loopless"])?;
    git(&repo, &["config", "user.name", "loopless demo"])?;
    std::fs::write(repo.join("README.md"), "demo\n")?;
    git(&repo, &["add", "."])?;
    git(&repo, &["commit", "-qm", "base"])?;
    let base = git(&repo, &["rev-parse", "HEAD"])?;
    let st = Style::stdout();
    println!("{}", st.dim(&format!("demo in {}", root.display())));
    for (name, script, what) in AGENTS {
        let id = format!("demo-{name}");
        let item = json!({
            "schema": "loopless.item/0", "id": id, "title": "Write the greeting",
            "intention": "Create greeting.txt at the repository root, containing exactly the word hello and a newline.",
            "acceptance": [{"text": "greeting.txt says hello", "proof": {"command": "grep -qx hello greeting.txt"}}],
            "repo": {"url": repo, "base": base}, "check": "grep -qx hello greeting.txt"
        });
        std::fs::write(tracker.join(format!("{id}.json")), item.to_string())?;
        let out = root.join("out").join(name);
        let o = RunOpts {
            item_file: PathBuf::from(&id),
            backend: Some(tracker.clone()),
            run_id: Some(format!("{id}-1")),
            repo: None,
            argv: vec!["sh".into(), "-c".into(), script.into()],
            mode: Mode::Full,
            dir: Some(root.join("ws").join(name)),
            keep: false,
            out: out.clone(),
            check: None,
            overlay: None,
            usage: "none".into(),
            stdin: "none".into(),
            timeout_s: Some(60.0),
            budget_usd: None,
            max_turns: None,
            require_ready: false,
            blocked_exit: Some(75),
            close_on_pass: true,
            clean_env: false,
            agent_name: None,
            plugins: Vec::new(),
            home: None,
        };
        println!("\n{} {}", st.bold(name), st.dim(what));
        let r = run(&o)?;
        print!("{}", summary::session(&r.report, &out, &st));
        let (cat, att) = Files::new(&tracker).category(&id);
        println!(
            "  tracker: {}{}",
            st.bold(&cat),
            att.map_or(String::new(), |a| format!(" ({a})"))
        );
    }
    println!(
        "\n{}",
        st.dim(&format!(
            "everything is in {}: report.json, events.jsonl, hooks.jsonl per agent",
            Path::new(&root).display()
        ))
    );
    Ok(())
}
