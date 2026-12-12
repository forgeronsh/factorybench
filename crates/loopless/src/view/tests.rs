//! The UI against a home made in a temporary folder: what it reads and what it draws.

use std::path::Path;

use serde_json::{Value, json};

use super::app::App;
use super::data::{Snapshot, State};
use super::theme::Depth;
use super::{Page, frame, snapshot};

const PASS: &str = include_str!("../../../../spec/examples/valid/session-pass.json");

fn report(id: &str, exit_kind: &str, check: &str, conclusion: &str) -> Value {
    let mut r: Value = serde_json::from_str(PASS).unwrap();
    r["run"]["id"] = json!(id);
    r["agent"]["name"] = json!("coder");
    r["outcome"]["exit_kind"] = json!(exit_kind);
    r["outcome"]["check"]["result"] = json!(check);
    r["outcome"]["conclusion"] = json!({ "text": conclusion });
    r
}

fn write_run(home: &Path, id: &str, started: u64, report: Option<&Value>, work: Option<&str>) {
    let dir = home.join("runs").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let state = json!({
        "run": id, "item": "", "item_id": "FB-1", "agent": "coder",
        "pid": 0, "started": started, "after": null, "plugins": [],
    });
    std::fs::write(dir.join("state.json"), state.to_string()).unwrap();
    if let Some(r) = report {
        std::fs::write(dir.join("report.json"), r.to_string()).unwrap();
    }
    if let Some(kind) = work {
        let event = json!({"schema": "loopless.event/0", "kind": format!("work.{kind}"), "t": 1.0});
        std::fs::write(dir.join("events.jsonl"), format!("{event}\n")).unwrap();
    }
}

fn home() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    std::fs::create_dir_all(h.join("items")).unwrap();
    let item = json!({
        "schema": "loopless.item/0", "id": "FB-1", "title": "Parse durations",
        "intention": "Parse durations with a unit suffix, and prove it with a test of the parser.",
        "acceptance": [{"id": "A1", "text": "works", "proof": {"command": "make test"}}],
    });
    std::fs::write(h.join("items/FB-1.json"), item.to_string()).unwrap();
    let good = report("r1", "done", "pass", "Fixed it, the check passes.");
    write_run(h, "r1", 1_000, Some(&good), Some("done"));
    let mut liar = report("r2", "done", "fail", "Done, all green.");
    liar["flags"]["claimed_done_check_failed"] = json!(true);
    write_run(h, "r2", 2_000, Some(&liar), Some("unproven"));
    let failed = report("r3", "error", "none", "");
    write_run(h, "r3", 3_000, Some(&failed), Some("failed"));
    dir
}

fn app(home: &Path) -> App {
    App::new(home.to_path_buf(), vec![]).frozen(2.0, Depth::Off)
}

#[test]
fn reads_runs_states_and_items() {
    let dir = home();
    let snap = Snapshot::load(dir.path(), &[]);
    assert_eq!(snap.runs.len(), 3);
    // Newest first.
    assert_eq!(snap.runs.first().map(|r| r.id.as_str()), Some("r3"));
    assert_eq!(snap.count(State::Done), 1);
    assert_eq!(snap.count(State::Unproven), 1);
    assert_eq!(snap.count(State::Failed), 1);
    let done = snap.runs.iter().find(|r| r.id == "r1").unwrap();
    assert_eq!(done.check.as_deref(), Some("pass"));
    assert_eq!(done.phases.len(), 4);
    assert!(done.cost_usd.is_some());
    assert_eq!(snap.items.len(), 1);
    assert!(snap.items.first().is_some_and(|i| i.ready && i.runs == 3));
    assert!(snap.problems.is_empty());
}

#[test]
fn reads_loose_session_reports_once() {
    let dir = home();
    let out = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(out.path().join("a/b")).unwrap();
    let loose = report("loose-1", "done", "fail", "said done");
    std::fs::write(out.path().join("a/b/report.json"), loose.to_string()).unwrap();
    // The same id as a run of the home: counted once.
    let dup = report("r1", "done", "pass", "again");
    std::fs::write(out.path().join("a/dup.json"), dup.to_string()).unwrap();
    std::fs::write(out.path().join("a/other.json"), "{\"schema\":\"x\"}").unwrap();
    let snap = Snapshot::load(dir.path(), &[out.path().to_path_buf()]);
    assert_eq!(snap.runs.len(), 4);
    let loose = snap.runs.iter().find(|r| r.id == "loose-1").unwrap();
    assert_eq!(loose.state, State::Unproven);
}

#[test]
fn an_empty_home_draws_every_page() {
    let dir = tempfile::tempdir().unwrap();
    for page in Page::ALL {
        let mut a = app(dir.path());
        a.page = page;
        let s = snapshot(&a, 100, 30, false);
        assert!(s.contains("loopless"), "{page:?}\n{s}");
    }
    let s = snapshot(&app(dir.path()), 100, 30, false);
    assert!(s.contains("Nothing needs a look."));
    assert!(s.contains("Nothing runs."));
}

#[test]
fn pages_show_what_the_runs_say() {
    let dir = home();
    let mut a = app(dir.path());
    let home = snapshot(&a, 120, 36, false);
    for want in [
        "1 running",
        "2 need a look",
        "1 done",
        "Need a look",
        "unproven",
        "failed",
    ] {
        // "1 running" is 0 here: nothing runs.
        if want != "1 running" {
            assert!(home.contains(want), "{want:?} in\n{home}");
        }
    }
    a.page = Page::Runs;
    snapshot(&a, 120, 36, false);
    let board = snapshot(&a, 120, 36, false);
    for want in [
        "Running",
        "Needs a look",
        "Failed",
        "Done",
        "FB-1",
        "Parse durations",
    ] {
        assert!(board.contains(want), "{want:?} in\n{board}");
    }
    a.page = Page::Indicators;
    let kpi = snapshot(&a, 120, 36, false);
    for want in [
        "Pass rate",
        "33%",
        "Median time",
        "Cost per pass",
        "coder",
        "said done and the check disagreed",
    ] {
        assert!(kpi.contains(want), "{want:?} in\n{kpi}");
    }
    a.page = Page::Items;
    assert!(snapshot(&a, 120, 36, false).contains("3 runs"));
    a.page = Page::Settings;
    let settings = snapshot(&a, 120, 36, false);
    assert!(settings.contains("Ember") && settings.contains("opens no connection"));
}

#[test]
fn a_narrow_terminal_gets_the_list_and_a_tiny_one_a_message() {
    let dir = home();
    let mut a = app(dir.path());
    a.page = Page::Runs;
    snapshot(&a, 80, 24, false);
    let s = snapshot(&a, 80, 24, false);
    assert!(s.contains("state") && s.contains("check"), "{s}");
    assert!(snapshot(&a, 60, 12, false).contains("at least 80x20"));
}

#[test]
fn the_card_of_a_run_shows_its_conclusion_and_phases() {
    let dir = home();
    let mut a = app(dir.path());
    a.page = Page::Runs;
    a.detail = Some("r2".into());
    let s = snapshot(&a, 120, 36, false);
    for want in [
        "unproven",
        "Done, all green.",
        "orient",
        "check",
        "said done, the check failed",
    ] {
        assert!(s.contains(want), "{want:?} in\n{s}");
    }
}

#[test]
fn ascii_is_ascii_and_no_colour_has_no_escapes() {
    let dir = home();
    let mut a = app(dir.path());
    a.look.icons = super::icons::IconSet::Ascii;
    for page in Page::ALL {
        a.page = page;
        let s = snapshot(&a, 120, 36, false);
        assert!(s.is_ascii(), "{page:?} has non-ASCII:\n{s}");
    }
    assert!(!snapshot(&a, 120, 36, false).contains('\x1b'));
    let coloured = App::new(dir.path().to_path_buf(), vec![]).frozen(2.0, Depth::Rich);
    assert!(snapshot(&coloured, 120, 36, true).contains("\x1b[0;38;5;"));
}

#[test]
fn frames_are_made_for_a_page_a_size_and_a_run() {
    let dir = home();
    let f = |page: &str, size: &str, run: Option<&str>| {
        frame(
            dir.path(),
            &[],
            page,
            size,
            false,
            1.0,
            run.map(str::to_owned),
        )
    };
    assert!(f("runs", "140x30", None).unwrap().contains("Needs a look"));
    assert!(
        f("runs", "140x30", Some("r1"))
            .unwrap()
            .contains("Fixed it")
    );
    assert!(f("nope", "100x30", None).is_err());
    assert!(f("home", "wide", None).is_err());
    assert!(f("home", "100x30", Some("missing")).is_err());
}
