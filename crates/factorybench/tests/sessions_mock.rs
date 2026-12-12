//! The bench derives each cell's numbers from its session reports and gets the engine's own.

use assert_cmd::Command;

#[test]
fn a_mock_run_writes_valid_session_reports_the_bench_can_read() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    for i in 1..=2 {
        let t = dir.join(format!("tasks/t-{i:02}"));
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(
            t.join("task.json"),
            format!(r#"{{"id":"t-{i:02}","lang":"rust","tier":1,"scope_extra":[]}}"#),
        )
        .unwrap();
    }
    std::fs::create_dir_all(dir.join("methods")).unwrap();
    std::fs::write(
        dir.join("methods/beta.toml"),
        "name = \"beta\"\n[roles.coder]\nprompt = \"work {ticket} in {repo}\"\n[review]\nmax_rounds = 2\n[roles.reviewer]\nprompt = \"review {branch} round {round}\"\n",
    )
    .unwrap();
    Command::cargo_bin("loopless")
        .unwrap()
        .arg("bench")
        .current_dir(dir)
        .args([
            "run",
            "--agent",
            "mock",
            "--ui",
            "plain",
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
            "100",
            "--mock-error-rate",
            "0",
        ])
        .assert()
        .success();
    let out = Command::cargo_bin("loopless")
        .unwrap()
        .arg("bench")
        .current_dir(dir)
        .args(["sessions", "out"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(
        text.contains("2 cells") && text.contains("0 problems"),
        "{text}"
    );
}

#[test]
fn demo_and_baseline_work_without_a_model() {
    let d = tempfile::tempdir().unwrap();
    let out = Command::cargo_bin("loopless")
        .unwrap()
        .args(["demo", "--dir"])
        .arg(d.path().join("d"))
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(text.contains("tracker: done"), "{text}");
    assert!(
        text.contains("unproven") && text.contains("blocked"),
        "{text}"
    );
    // baseline reads the run of the mock test above
    let dir = d.path();
    std::fs::create_dir_all(dir.join("tasks/t-01")).unwrap();
    std::fs::write(
        dir.join("tasks/t-01/task.json"),
        r#"{"id":"t-01","lang":"rust","tier":1,"scope_extra":[]}"#,
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("methods")).unwrap();
    std::fs::write(
        dir.join("methods/a.toml"),
        "name = \"a\"\n[roles.coder]\nprompt = \"work {ticket} in {repo}\"\n",
    )
    .unwrap();
    Command::cargo_bin("loopless")
        .unwrap()
        .current_dir(dir)
        .args([
            "bench",
            "run",
            "--agent",
            "mock",
            "--ui",
            "plain",
            "-m",
            "a",
            "-M",
            "sonnet",
            "--out",
            "out",
            "--work",
            "work",
            "--mock-seed",
            "3",
            "--mock-speed",
            "100",
            "--mock-error-rate",
            "0",
        ])
        .assert()
        .success();
    let b = Command::cargo_bin("loopless")
        .unwrap()
        .current_dir(dir)
        .args(["bench", "baseline", "out", "--json"])
        .assert()
        .success();
    let j: serde_json::Value = serde_json::from_slice(&b.get_output().stdout).unwrap();
    assert_eq!(j["schema"], "loopless.baseline/0");
    assert_eq!(j["groups"][0]["method"], "a");
}
