//! The whole runner against the mock agent: scheduling, results, resume, cancel, reports.

#![expect(clippy::unwrap_used, reason = "an integration test fails by panicking")]

use std::path::Path;
use std::process::{Command as Std, Stdio};
use std::time::{Duration, Instant};

use assert_cmd::Command;

fn bench() -> Command {
    let mut c = Command::cargo_bin("loopless").unwrap();
    c.arg("bench");
    c
}

fn setup(dir: &Path, tasks: usize) {
    for i in 1..=tasks {
        let t = dir.join(format!("tasks/t-{i:02}"));
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(
            t.join("task.json"),
            format!(
                r#"{{"id":"t-{i:02}","lang":"rust","tier":{},"scope_extra":[]}}"#,
                1 + i % 2
            ),
        )
        .unwrap();
    }
    std::fs::create_dir_all(dir.join("methods")).unwrap();
    for (name, review) in [("alpha", false), ("beta", true)] {
        let mut s =
            format!("name = \"{name}\"\n[roles.coder]\nprompt = \"work {{ticket}} in {{repo}}\"\n");
        if review {
            s.push_str("[review]\nmax_rounds = 2\n[roles.reviewer]\nprompt = \"review {branch} round {round}\"\n");
        }
        std::fs::write(dir.join(format!("methods/{name}.toml")), s).unwrap();
    }
}

fn common(c: &mut Command, speed: &str) {
    c.args([
        "run",
        "--agent",
        "mock",
        "--ui",
        "plain",
        "-m",
        "alpha",
        "-m",
        "beta",
        "-M",
        "sonnet",
        "--out",
        "out",
        "--work",
        "work",
        "--mock-seed",
        "7",
        "--mock-speed",
        speed,
        "--mock-error-rate",
        "0",
    ]);
}

fn lines(p: &Path) -> Vec<String> {
    std::fs::read_to_string(p)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn count(p: &Path, what: &str) -> usize {
    lines(p).iter().filter(|l| l.contains(what)).count()
}

#[test]
fn runs_every_cell_and_writes_the_reports() {
    let d = tempfile::tempdir().unwrap();
    setup(d.path(), 4);
    let mut c = bench();
    c.current_dir(d.path());
    common(&mut c, "1e9");
    let out = c.args(["--runs", "2", "-j", "4"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("Scores per method"), "{text}");
    // 4 tasks x 2 methods x 2 runs
    assert_eq!(
        std::fs::read_dir(d.path().join("out/cells"))
            .unwrap()
            .count(),
        16
    );
    assert_eq!(lines(&d.path().join("out/runs.jsonl")).len(), 16);
    let md = std::fs::read_to_string(d.path().join("out/report.md")).unwrap();
    assert!(md.contains("## Score per method"));
    let j: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(d.path().join("out/report.json")).unwrap())
            .unwrap();
    assert_eq!(j["runs"], 16);
    assert!(count(&d.path().join("out/events.jsonl"), "\"cell_finished\"") == 16);
    // a clean run leaves no work directory of a passing cell
    let kept = std::fs::read_dir(d.path().join("work")).map_or(0, Iterator::count);
    assert!(kept < 16, "{kept} work dirs kept");
}

#[test]
fn a_second_run_in_the_same_directory_is_refused_and_resume_skips_what_is_done() {
    let d = tempfile::tempdir().unwrap();
    setup(d.path(), 3);
    let mut c = bench();
    c.current_dir(d.path());
    common(&mut c, "1e9");
    c.args(["--runs", "1", "-j", "3"]).assert().success();
    let events = d.path().join("out/events.jsonl");
    let started = count(&events, "\"cell_started\"");
    assert_eq!(started, 6);

    let mut again = bench();
    again.current_dir(d.path());
    common(&mut again, "1e9");
    again.args(["--runs", "1"]).assert().code(2);

    let mut r = bench();
    r.current_dir(d.path())
        .args(["resume", "out", "--ui", "plain"]);
    let o = r.assert().success().get_output().stdout.clone();
    assert!(String::from_utf8_lossy(&o).contains("6 already done"));
    assert_eq!(count(&events, "\"cell_started\""), 6, "nothing runs again");
}

#[cfg(unix)]
#[test]
fn ctrl_c_stops_cleanly_and_resume_finishes_without_duplicates() {
    let d = tempfile::tempdir().unwrap();
    setup(d.path(), 4);
    // 8 cells, 2 at once, about 1.5 s of mock session each at this speed.
    let bin = assert_cmd::cargo::cargo_bin("loopless");
    let child = Std::new(&bin)
        .arg("bench")
        .current_dir(d.path())
        .args([
            "run",
            "--agent",
            "mock",
            "--ui",
            "plain",
            "-m",
            "alpha",
            "-m",
            "beta",
            "-M",
            "sonnet",
            "--out",
            "out",
            "--work",
            "work",
            "--mock-seed",
            "7",
            "--mock-speed",
            "40",
            "--mock-error-rate",
            "0",
            "--runs",
            "1",
            "-j",
            "2",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let events = d.path().join("out/events.jsonl");
    let t0 = Instant::now();
    while count(&events, "\"cell_started\"") < 2 && t0.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
    }
    Std::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(130),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("loopless bench resume"), "{text}");
    let done = std::fs::read_dir(d.path().join("out/cells"))
        .unwrap()
        .filter(|e| e.as_ref().unwrap().path().join("result.json").exists())
        .count();
    assert!(done < 8, "{done} cells finished: the cancel came too late");

    let mut r = bench();
    r.current_dir(d.path())
        .args(["resume", "out", "--ui", "plain"]);
    r.assert().success();
    let rows = lines(&d.path().join("out/runs.jsonl"));
    assert_eq!(rows.len(), 8);
    let mut ids: Vec<String> = rows
        .iter()
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            format!("{}{}{}", v["task"], v["method"], v["run"])
        })
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 8, "a cell has two rows");
}
