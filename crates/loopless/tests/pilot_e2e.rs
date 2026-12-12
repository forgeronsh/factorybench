//! A scripted pilot: it only has the CLI. It starts a coder, waits, starts a reviewer after
//! it, reads both results, and stops an agent that does not end. Throwaway agents, no model.

use std::path::{Path, PathBuf};
use std::process::Command;

use assert_cmd::cargo::cargo_bin;
use serde_json::{Value, json};
use tempfile::TempDir;

fn sh(dir: &Path, cmd: &str) -> String {
    let o = Command::new("sh")
        .args(["-c", cmd])
        .current_dir(dir)
        .output()
        .expect("sh");
    assert!(
        o.status.success(),
        "{cmd}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

struct Pilot {
    _t: TempDir,
    home: PathBuf,
}

impl Pilot {
    fn new(agents: &str) -> Self {
        let t = TempDir::new().expect("tmp");
        let repo = t.path().join("repo");
        std::fs::create_dir_all(&repo).expect("mkdir");
        sh(
            &repo,
            "git init -q -b main && git config user.email a@b.c && git config user.name n && echo base > a.txt && git add . && git commit -qm base",
        );
        let base = sh(&repo, "git rev-parse HEAD");
        let home = t.path().join("home");
        std::fs::create_dir_all(home.join("items")).expect("items");
        std::fs::write(
            home.join("items/marker.json"),
            json!({"schema": "loopless.item/0", "id": "marker", "title": "Write the marker",
                   "intention": "Create a file named marker.txt whose content is exactly ok, so that the check passes.",
                   "acceptance": [{"text": "marker exists", "proof": {"command": "test -f marker.txt"}}],
                   "repo": {"url": repo, "base": base}})
            .to_string(),
        )
        .expect("item");
        std::fs::write(
            home.join("items/vague.json"),
            json!({"schema": "loopless.item/0", "id": "vague", "title": "Vague",
                   "intention": "do it", "repo": {"url": repo, "base": base}})
            .to_string(),
        )
        .expect("vague");
        std::fs::write(home.join("agents.toml"), agents).expect("agents");
        Self { _t: t, home }
    }

    fn cli(&self, args: &[&str]) -> (i32, String) {
        let o = Command::new(cargo_bin("loopless"))
            .arg("--home")
            .arg(&self.home)
            .args(args)
            .output()
            .expect("loopless");
        (
            o.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&o.stdout).trim().to_string(),
        )
    }

    fn json(&self, args: &[&str]) -> (i32, Value) {
        let (c, out) = self.cli(args);
        (c, serde_json::from_str(&out).unwrap_or(Value::Null))
    }
}

const AGENTS: &str = r#"
[agents.coder]
argv = ["sh", "-c", "echo ok > marker.txt && git add marker.txt && echo 'Added marker.txt.'"]
check = "test -f marker.txt"
timeout = 60

[agents.reviewer]
argv = ["sh", "-c", "git apply \"$LOOPLESS_PREV_DIR/diff.patch\" && test -f marker.txt && echo 'Approved: marker.txt is there.'"]
timeout = 60

[agents.sleeper]
argv = ["sh", "-c", "sleep 60"]
"#;

#[test]
fn a_pilot_runs_a_coder_then_a_reviewer() {
    let p = Pilot::new(AGENTS);

    let (c, started) = p.json(&["start", "marker", "--agent", "coder"]);
    assert_eq!(c, 0);
    assert_eq!(started["state"], "running");
    let coder = started["run"].as_str().expect("run id").to_string();
    assert_eq!(coder, "marker.coder.1");

    let (c, s) = p.json(&["wait", &coder, "--timeout", "60"]);
    assert_eq!((c, s["state"].as_str()), (0, Some("done")), "{s}");
    assert_eq!(s["check"], "pass");
    assert_eq!(s["change"]["files"], 1);
    assert_eq!(s["conclusion"], "Added marker.txt.");

    let (c, msg) = p.cli(&["result", &coder]);
    assert_eq!((c, msg.as_str()), (0, "Added marker.txt."));

    let (c, started) = p.json(&["start", "marker", "--agent", "reviewer", "--after", &coder]);
    assert_eq!(c, 0, "{started}");
    let reviewer = started["run"].as_str().expect("run id").to_string();
    let (c, s) = p.json(&["wait", &reviewer, "--timeout", "60"]);
    assert_eq!((c, s["state"].as_str()), (0, Some("done")), "{s}");
    assert_eq!(s["after"], coder.as_str());
    assert!(
        s["conclusion"]
            .as_str()
            .is_some_and(|t| t.starts_with("Approved"))
    );

    let (c, list) = p.cli(&["runs"]);
    assert_eq!(c, 0);
    assert_eq!(list.lines().count(), 2, "{list}");
    let (_, all) = p.json(&["runs", "--json"]);
    assert_eq!(all.as_array().map(Vec::len), Some(2));
}

#[test]
fn a_pilot_can_stop_a_run_and_is_refused_an_unready_item() {
    let p = Pilot::new(AGENTS);

    let (c, started) = p.json(&["start", "marker", "--agent", "sleeper"]);
    assert_eq!(c, 0);
    let run = started["run"].as_str().expect("run id").to_string();
    let (c, s) = p.json(&["wait", &run, "--timeout", "1"]);
    assert_eq!((c, s["state"].as_str()), (5, Some("running")), "{s}");
    p.cli(&["stop", &run]);
    let (c, s) = p.json(&["wait", &run, "--timeout", "30"]);
    assert_eq!(c, 1, "{s}");
    assert_ne!(s["state"], "running");
    assert_eq!(s["exit_kind"], "killed", "{s}");

    let (c, refused) = p.json(&["start", "vague", "--agent", "coder"]);
    assert_eq!(c, 3);
    assert_eq!(refused["error"], "item_not_ready");

    let (c, _) = p.cli(&["status", "nope.coder.9"]);
    assert_eq!(c, 2);
    let (c, _) = p.cli(&["start", "nothing", "--agent", "coder"]);
    assert_eq!(c, 2);
    let (c, _) = p.cli(&["start", "marker", "--agent", "ghost"]);
    assert_eq!(c, 2);
}

#[test]
fn a_plugin_gives_the_item_and_receives_the_events() {
    let p = Pilot::new(AGENTS);
    let plugin = p.home.join("plugins/mocktracker");
    std::fs::create_dir_all(&plugin).expect("plugin dir");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/mocktracker");
    for f in ["plugin.toml", "mocktracker.sh"] {
        std::fs::copy(src.join(f), plugin.join(f)).expect("copy plugin");
    }
    // The tracker holds the item; nothing of it is in `<home>/items`.
    let tracker = p.home.join("mocktracker");
    std::fs::create_dir_all(&tracker).expect("tracker");
    std::fs::copy(p.home.join("items/marker.json"), tracker.join("TRK-1.json")).expect("item");
    std::fs::remove_file(p.home.join("items/marker.json")).expect("rm");
    std::fs::write(
        p.home.join("config.toml"),
        "source = \"mocktracker\"\nplugins = [\"mocktracker\"]\n",
    )
    .expect("config");

    let (c, started) = p.json(&["start", "TRK-1", "--agent", "coder"]);
    assert_eq!(c, 0, "{started}");
    let run = started["run"].as_str().expect("run").to_string();
    let (c, s) = p.json(&["wait", &run, "--timeout", "60"]);
    assert_eq!((c, s["state"].as_str()), (0, Some("done")), "{s}");
    // `wait` returns once the hooks are delivered, not before.
    assert_eq!(s["hooks"]["mocktracker"]["failed"], 0, "{s}");
    assert_eq!(s["hooks"]["mocktracker"]["delivered"], 2, "{s}");

    let log = std::fs::read_to_string(tracker.join("marker.log")).expect("tracker log");
    let kinds: Vec<&str> = log.lines().filter_map(|l| l.split(' ').nth(1)).collect();
    assert_eq!(kinds, ["session.started", "work.done"], "{log}");

    // The plugin's own command, and an unknown source.
    let (c, out) = p.cli(&["plugin", "mocktracker", "--", "genfile", "TRK-1"]);
    assert_eq!(c, 0);
    assert!(out.contains("\"id\":\"marker\""), "{out}");
    let (c, _) = p.cli(&["start", "TRK-9", "--agent", "coder"]);
    assert_eq!(c, 2);
    let (c, _) = p.cli(&["start", "TRK-1", "--agent", "coder", "--source", "ghost"]);
    assert_eq!(c, 2);
}
