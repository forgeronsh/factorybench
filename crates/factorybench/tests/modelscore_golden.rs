#![expect(clippy::expect_used, reason = "test helpers outside #[test]")]
//! `modelscore.py` is the definition of the model-choice score: the port must print the same
//! numbers on the sample of the bench (`results/model-sample/runs.jsonl`).

use factorybench::modelscore::{markdown, model_cells};
use factorybench::scoring::RunRow;

const SAMPLE: &str = include_str!("fixtures/model-sample.jsonl");
const GOLDEN: &str = include_str!("fixtures/model-sample.golden.md");

fn rows() -> Vec<RunRow> {
    SAMPLE
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).expect("sample line");
            serde_json::from_value(serde_json::json!({
                "task": v["task"], "tier": 1, "lang": v["type"], "method": "m", "run": 1,
                "model": v["model"], "pass": v["pass"], "tokens": v["tokens"],
                "seconds": v["seconds"],
            }))
            .expect("row")
        })
        .collect()
}

#[test]
fn matches_modelscore_py_on_the_sample() {
    let ours = markdown(&model_cells(&rows()));
    // The python table names the first column "type" and prints tokens in %g form: compare
    // the numbers that carry the decision, row by row.
    let theirs: Vec<Vec<String>> = GOLDEN
        .lines()
        .skip(2)
        .map(|l| l.split('|').map(|c| c.trim().to_owned()).collect())
        .collect();
    let mine: Vec<Vec<String>> = ours
        .lines()
        .skip(2)
        .map(|l| l.split('|').map(|c| c.trim().to_owned()).collect())
        .collect();
    assert_eq!(theirs.len(), mine.len());
    for (t, m) in theirs.iter().zip(&mine) {
        // type, model, n, pass interval, stability, score, pareto
        for i in [1, 2, 3, 4, 5, 8, 9] {
            assert_eq!(t[i], m[i], "column {i}: {t:?} vs {m:?}");
        }
        let (tt, mt): (f64, f64) = (
            t[6].split(' ').next().unwrap().parse().unwrap(),
            m[6].parse().unwrap(),
        );
        assert!((tt - mt).abs() / tt < 1e-3, "tokens {tt} vs {mt}");
    }
}
