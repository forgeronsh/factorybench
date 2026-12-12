//! The scores of this crate against the numbers `report.py` computed on the same rows.
//! `tests/fixtures/first-data.golden.json` was made by running `report.aggregate` on
//! `first-data.jsonl` (the first measured data of the bench).

use std::collections::BTreeMap;

use factorybench::matrix::load_tasks;
use factorybench::scoring::{RunRow, aggregate};

#[test]
fn matches_report_py() {
    let tasks = load_tasks(std::path::Path::new("../../tasks")).unwrap();
    let text = std::fs::read_to_string("tests/fixtures/first-data.jsonl").unwrap();
    let mut rows: Vec<RunRow> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    for r in &mut rows {
        r.apply_scope(&tasks);
    }
    let golden: BTreeMap<String, BTreeMap<String, f64>> = serde_json::from_str(
        &std::fs::read_to_string("tests/fixtures/first-data.golden.json").unwrap(),
    )
    .unwrap();
    assert_eq!(golden.len(), 3);
    for (method, want) in &golden {
        let of: Vec<&RunRow> = rows.iter().filter(|r| &r.method == method).collect();
        let got = aggregate(&of);
        for (k, v) in want {
            let have = match k.as_str() {
                "_n_tasks" => got.n_tasks as f64,
                "_n_runs" => got.n_runs as f64,
                other => got
                    .get(other)
                    .unwrap_or_else(|| panic!("{method}: missing {other}")),
            };
            assert!(
                (have - v).abs() < 1e-9,
                "{method} {k}: got {have}, report.py {v}"
            );
        }
        // no objective that report.py does not have
        for k in got.objectives.keys() {
            assert!(want.contains_key(k), "{method}: extra objective {k}");
        }
    }
}
