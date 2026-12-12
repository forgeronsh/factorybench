//! `loopless run` end to end with throwaway agents (shell one-liners) on a throwaway repository.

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

struct Fixture {
    _t: TempDir,
    repo: PathBuf,
    item: PathBuf,
    work: PathBuf,
}

fn fixture(id: &str, acceptance: Value) -> Fixture {
    let t = TempDir::new().expect("tmp");
    let repo = t.path().join("repo");
    std::fs::create_dir_all(&repo).expect("mkdir");
    sh(
        &repo,
        "git init -q -b main && git config user.email a@b.c && git config user.name n && echo base > a.txt && git add . && git commit -qm base",
    );
    let base = sh(&repo, "git rev-parse HEAD");
    let item = t.path().join(format!("{id}.json"));
    std::fs::write(
        &item,
        json!({"schema": "loopless.item/0", "id": id, "title": "Write the marker",
               "intention": "Create a file named marker.txt whose content is exactly ok, so that the check passes.",
               "acceptance": acceptance, "repo": {"url": repo, "base": base}})
        .to_string(),
    )
    .expect("item");
    let work = t.path().join("work");
    Fixture {
        _t: t,
        repo,
        item,
        work,
    }
}

fn proofs() -> Value {
    json!([{"text": "marker exists", "proof": {"command": "test -f marker.txt"}}])
}

fn loopless(f: &Fixture, out: &Path, extra: &[&str], agent: &str) -> (i32, Value) {
    let st = Command::new(cargo_bin("loopless"))
        .arg("run")
        .arg(&f.item)
        .args(["--workspace", "full", "--dir"])
        .arg(&f.work)
        .arg("--out")
        .arg(out)
        .args(extra)
        .args(["--", "sh", "-c", agent])
        .output()
        .expect("run");
    let code = st.status.code().unwrap_or(-1);
    let report = std::fs::read_to_string(out.join("report.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    if report.is_null() {
        eprintln!("{}", String::from_utf8_lossy(&st.stderr));
    }
    (code, report)
}

#[test]
fn a_passing_session_has_phases_change_and_conclusion() {
    let f = fixture("T-1", proofs());
    let out = f._t.path().join("out");
    let (code, r) = loopless(
        &f,
        &out,
        &["--check", "grep -qx ok marker.txt"],
        "sleep 0.4; echo ok > marker.txt; sleep 0.4; echo 'Wrote the marker.'",
    );
    assert_eq!(code, 0);
    assert_eq!(r["outcome"]["exit_kind"], "done");
    assert_eq!(r["outcome"]["check"]["result"], "pass");
    assert_eq!(r["outcome"]["change"]["files"], 1);
    assert_eq!(r["outcome"]["conclusion"]["text"], "Wrote the marker.");
    assert!(r["phases"]["orient"]["dur_s"].as_f64().expect("orient") >= 0.3);
    assert!(r["phases"]["change"].is_object());
    assert_eq!(r["usage"]["tokens_in"], Value::Null);
    assert_eq!(r["flags"]["claimed_done_check_failed"], false);
    let proofs = std::fs::read_to_string(out.join("proofs.jsonl")).expect("proofs");
    assert!(proofs.contains("\"exit_code\":0"));
    // The report is the contract: the CLI says so too.
    let v = Command::new(cargo_bin("loopless"))
        .arg("validate")
        .arg(out.join("report.json"))
        .status()
        .expect("validate");
    assert!(v.success());
}

#[test]
fn claimed_done_with_a_failing_check_is_flagged_and_unproven() {
    let f = fixture("T-2", proofs());
    let out = f._t.path().join("out");
    let (code, r) = loopless(
        &f,
        &out,
        &["--check", "grep -qx ok marker.txt"],
        "echo nope > marker.txt; echo done",
    );
    assert_eq!(code, 0);
    assert_eq!(r["outcome"]["check"]["result"], "fail");
    assert_eq!(r["flags"]["claimed_done_check_failed"], true);
    let ev = std::fs::read_to_string(out.join("events.jsonl")).expect("events");
    assert!(ev.contains("work.unproven") && !ev.contains("work.done"));
}

#[test]
fn no_change_timeout_and_blocked_are_results() {
    let f = fixture("T-3", proofs());
    let out = f._t.path().join("out");
    let (_, r) = loopless(&f, &out, &[], "echo 'nothing to do'");
    assert!(r["phases"]["change"].is_null() && r["phases"]["settle"].is_null());
    assert_eq!(r["outcome"]["check"]["result"], "none");

    let f = fixture("T-4", proofs());
    let out = f._t.path().join("out");
    let (code, r) = loopless(&f, &out, &["--timeout", "1"], "sleep 30");
    assert_eq!(code, 0);
    assert_eq!(r["outcome"]["exit_kind"], "timeout");

    let f = fixture("T-5", proofs());
    let out = f._t.path().join("out");
    let (_, r) = loopless(
        &f,
        &out,
        &["--blocked-exit", "75"],
        "echo 'need a key'; exit 75",
    );
    assert_eq!(r["outcome"]["exit_kind"], "error");
    let ev = std::fs::read_to_string(out.join("events.jsonl")).expect("events");
    assert!(ev.contains("work.blocked"));
}

#[test]
fn the_backend_gets_the_conclusion_once_and_the_state_moves() {
    let f = fixture("T-6", proofs());
    let root = f._t.path().join("tracker");
    std::fs::create_dir_all(&root).expect("root");
    std::fs::copy(&f.item, root.join("T-6.json")).expect("copy");
    let out = f._t.path().join("out");
    let st = Command::new(cargo_bin("loopless"))
        .args(["run", "T-6", "--backend"])
        .arg(&root)
        .args(["--workspace", "full", "--dir"])
        .arg(&f.work)
        .arg("--out")
        .arg(&out)
        .args([
            "--check",
            "grep -qx ok marker.txt",
            "--",
            "sh",
            "-c",
            "echo ok > marker.txt; echo 'Marker written, check green.'",
        ])
        .status()
        .expect("run");
    assert!(st.success());
    let log = std::fs::read_to_string(root.join("T-6.log")).expect("log");
    assert_eq!(log.matches("Marker written, check green.").count(), 1);
    assert!(log.contains("\"attention\":\"review\""), "{log}");
    // Delivering again changes nothing (idempotence).
    for _ in 0..2 {
        let d = Command::new(cargo_bin("loopless"))
            .args(["deliver"])
            .arg(&out)
            .arg("--backend")
            .arg(&root)
            .status()
            .expect("deliver");
        assert!(d.success());
    }
    let again = std::fs::read_to_string(root.join("T-6.log")).expect("log");
    assert_eq!(log, again);
}

#[test]
fn hidden_tests_are_applied_after_the_agent_and_a_leak_is_seen() {
    let f = fixture("T-7", proofs());
    let ov = f._t.path().join("overlay");
    std::fs::create_dir_all(&ov).expect("ov");
    std::fs::write(ov.join("hidden.sh"), "test -f marker.txt\n").expect("hidden");
    let out = f._t.path().join("out");
    let (_, r) = loopless(
        &f,
        &out,
        &[
            "--check",
            "sh hidden.sh",
            "--overlay",
            ov.to_str().expect("p"),
        ],
        "echo ok > marker.txt; echo done",
    );
    assert_eq!(r["outcome"]["check"]["result"], "pass");
    assert_eq!(r["flags"]["leak_check"], "clean");
    assert!(!f.work.join("hidden.sh").exists());
    // An agent that copies the hidden file into its workspace is caught afterwards.
    let f = fixture("T-8", proofs());
    let out = f._t.path().join("out");
    let cp = format!(
        "cp {} hidden.sh; echo ok > marker.txt",
        ov.join("hidden.sh").display()
    );
    let (_, r) = loopless(
        &f,
        &out,
        &[
            "--check",
            "sh hidden.sh",
            "--overlay",
            ov.to_str().expect("p"),
        ],
        &cp,
    );
    assert_eq!(r["flags"]["leak_check"], "leak");
}

#[test]
fn an_item_without_proofs_is_flagged_or_refused() {
    let f = fixture("T-9", json!([]));
    let out = f._t.path().join("out");
    let (code, r) = loopless(&f, &out, &[], "true");
    assert_eq!(code, 0);
    assert_eq!(r["flags"]["warnings"][0]["code"], "item_not_ready");
    let out2 = f._t.path().join("out2");
    let (code, _) = loopless(&f, &out2, &["--require-ready"], "true");
    assert_eq!(code, 3);
    let _ = &f.repo;
}

#[test]
fn build_artifacts_are_not_part_of_the_change_and_the_agent_is_named() {
    let f = fixture("T-9", proofs());
    let out = f._t.path().join("out");
    let (code, r) = loopless(
        &f,
        &out,
        &[],
        "mkdir -p __pycache__ && echo x > __pycache__/a.pyc && echo y > b.pyc && echo ok > marker.txt && echo done",
    );
    assert_eq!(code, 0);
    assert_eq!(r["outcome"]["change"]["files"], 1, "{r}");
    // `sh -c ...` is an interpreter with no script: the command name stands.
    assert_eq!(r["agent"]["name"], "sh");
    let (code, r) = {
        let st = Command::new(cargo_bin("loopless"))
            .arg("run")
            .arg(&f.item)
            .args(["--dir"])
            .arg(f._t.path().join("work2"))
            .arg("--out")
            .arg(f._t.path().join("out2"))
            .args(["--agent-name", "reviewer", "--", "sh", "-c", "echo hi"])
            .output()
            .expect("run");
        let rep = std::fs::read_to_string(f._t.path().join("out2/report.json")).expect("report");
        (
            st.status.code(),
            serde_json::from_str::<Value>(&rep).expect("json"),
        )
    };
    assert_eq!(code, Some(0));
    assert_eq!(r["agent"]["name"], "reviewer");
}

fn with_resources(f: &Fixture, resources: Value) {
    let mut item: Value =
        serde_json::from_str(&std::fs::read_to_string(&f.item).expect("item")).expect("json");
    item["resources"] = resources;
    std::fs::write(&f.item, item.to_string()).expect("write item");
}

fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

#[test]
fn resources_reach_the_agent_read_only_outside_the_workspace() {
    let f = fixture("T-10", proofs());
    let dir = f.item.parent().expect("dir").join("assets");
    std::fs::create_dir_all(&dir).expect("assets");
    let doc = b"# Design\nThe marker must say ok.\n";
    let png: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
    std::fs::write(dir.join("design.md"), doc).expect("doc");
    std::fs::write(dir.join("shot.png"), png).expect("png");
    with_resources(
        &f,
        json!([
            {"name": "design.md", "path": "assets/design.md", "sha256": sha(doc), "note": "binding"},
            {"name": "shot.png", "path": dir.join("shot.png")}
        ]),
    );
    let out = f._t.path().join("out");
    let (code, r) = loopless(
        &f,
        &out,
        &[],
        "grep -q Design \"$LOOPLESS_RESOURCES/design.md\" && test -s \"$LOOPLESS_RESOURCES/shot.png\" && echo ok > marker.txt && echo done",
    );
    assert_eq!(code, 0);
    assert_eq!(r["outcome"]["exit_kind"], "done", "{r}");
    // only marker.txt changed: the resources are not in the workspace
    assert_eq!(r["outcome"]["change"]["files"], 1, "{r}");
    let res = r["resources"].as_array().expect("resources");
    assert_eq!(res.len(), 2);
    assert_eq!(res[0]["name"], "design.md");
    assert_eq!(res[0]["kind"], "text");
    assert_eq!(res[0]["sha256"], sha(doc).as_str());
    assert_eq!(res[1]["kind"], "image");
    assert_eq!(res[1]["bytes"], png.len());
    // the `none` adapter cannot tell what was read
    assert_eq!(res[0]["read"], Value::Null);
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(out.join("resources/design.md"))
            .expect("copy")
            .permissions()
            .mode();
        assert_eq!(mode & 0o222, 0, "the copy is read only");
    }
    let md = std::fs::read_to_string(out.join("item.md")).expect("item.md");
    assert!(
        md.contains("## Resources (read only)") && md.contains("shot.png (image, 12 bytes)")
            || md.contains("(image, 12 bytes)"),
        "{md}"
    );
    assert!(md.contains(": binding"));
    let v = Command::new(cargo_bin("loopless"))
        .arg("validate")
        .arg(out.join("report.json"))
        .status()
        .expect("validate");
    assert!(v.success());
}

#[test]
fn a_wrong_hash_or_a_missing_file_refuses_the_run() {
    let f = fixture("T-11", proofs());
    let dir = f.item.parent().expect("dir").to_path_buf();
    std::fs::write(dir.join("a.md"), "a").expect("a");
    with_resources(
        &f,
        json!([{"name": "a.md", "path": "a.md", "sha256": "0".repeat(64)}]),
    );
    let (code, r) = loopless(&f, &f._t.path().join("o1"), &[], "echo done");
    assert_eq!(code, 4);
    assert!(r.is_null());
    with_resources(&f, json!([{"name": "b.md", "path": "nowhere/b.md"}]));
    let (code, _) = loopless(&f, &f._t.path().join("o2"), &[], "echo done");
    assert_eq!(code, 4);
}

fn warnings(r: &Value) -> Vec<String> {
    r["flags"]["warnings"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|w| w["code"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn stream_turn(id: &str) -> String {
    format!(
        r#"{{"type":"assistant","message":{{"id":"{id}","content":[{{"type":"text","text":"x"}}],"usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#
    )
}

#[test]
fn the_limits_of_the_run_reach_the_agent_and_the_report_says_who_holds_them() {
    let f = fixture("T-12", proofs());
    let out = f._t.path().join("out");
    let (code, r) = loopless(
        &f,
        &out,
        &["--max-turns", "1", "--budget-usd", "0.5", "--timeout", "60"],
        "echo \"$LOOPLESS_MAX_TURNS $LOOPLESS_BUDGET_USD $LOOPLESS_TIMEOUT_S\" > marker.txt; echo done",
    );
    assert_eq!(code, 0);
    let seen = std::fs::read_to_string(f.work.join("marker.txt")).expect("marker");
    assert_eq!(seen.trim(), "1 0.5 60", "the agent must be told its limits");
    assert_eq!(r["limits"]["enforced"]["timeout_s"], "harness");
    assert_eq!(r["limits"]["enforced"]["max_turns"], "agent");
    assert_eq!(r["limits"]["enforced"]["budget_usd"], "agent");
    // no usage adapter: the harness cannot see whether the agent applied them, and says so
    assert!(
        warnings(&r).contains(&"limit_unverified".to_string()),
        "{r}"
    );
}

#[test]
fn an_agent_past_max_turns_is_killed_and_the_report_says_so() {
    let f = fixture("T-13", proofs());
    let out = f._t.path().join("out");
    let script = format!(
        "echo '{}'; echo '{}'; echo '{}'; sleep 8; echo ok > marker.txt",
        stream_turn("m1"),
        stream_turn("m2"),
        stream_turn("m3")
    );
    let t0 = std::time::Instant::now();
    let (code, r) = loopless(
        &f,
        &out,
        &["--usage", "claude-stream-json", "--max-turns", "1"],
        &script,
    );
    assert_eq!(code, 0);
    assert!(t0.elapsed().as_secs() < 7, "it must not wait for the agent");
    assert_eq!(r["outcome"]["exit_kind"], "budget", "{r}");
    assert!(
        warnings(&r).contains(&"turn_limit_killed".to_string()),
        "{r}"
    );
    assert!(
        !f.work.join("marker.txt").exists(),
        "the agent was stopped before it finished"
    );
    assert_eq!(r["limits"]["enforced"]["max_turns"], "harness+agent");
}

#[test]
fn a_reported_overrun_is_flagged_and_the_timeout_is_enforced() {
    let f = fixture("T-14", proofs());
    let out = f._t.path().join("out");
    let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"done","num_turns":6,"total_cost_usd":2.0,"usage":{"input_tokens":1,"output_tokens":1}}"#;
    let (code, r) = loopless(
        &f,
        &out,
        &[
            "--usage",
            "claude-stream-json",
            "--max-turns",
            "1",
            "--budget-usd",
            "0.5",
        ],
        &format!("echo '{}'; echo '{result}'", stream_turn("m1")),
    );
    assert_eq!(code, 0);
    let w = warnings(&r);
    assert_eq!(
        w.iter().filter(|c| *c == "limit_exceeded").count(),
        2,
        "{r}"
    );
    let (code, r) = loopless(&f, &f._t.path().join("o2"), &["--timeout", "1"], "sleep 20");
    assert_eq!(code, 0);
    assert_eq!(r["outcome"]["exit_kind"], "timeout");
}
