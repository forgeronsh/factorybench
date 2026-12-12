//! Tasks and the matrix of cells: task x method x model x run.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::text::glob_any;

/// What the runner needs of `tasks/<id>/task.json`. The rest of the file belongs to the
/// harness (`bench`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub lang: String,
    pub tier: u32,
    #[serde(default)]
    pub scope_extra: Vec<String>,
}

/// Reads every `tasks/*/task.json`, sorted by id.
pub fn load_tasks(dir: &Path) -> Result<Vec<Task>> {
    let mut tasks = Vec::new();
    let entries = std::fs::read_dir(dir)
        .with_context(|| format!("cannot read tasks dir {}", dir.display()))?;
    for entry in entries {
        let path = entry?.path().join("task.json");
        if !path.exists() {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        let task: Task = serde_json::from_str(&text)
            .with_context(|| format!("{} is not a task", path.display()))?;
        tasks.push(task);
    }
    tasks.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(tasks)
}

/// One run of one task by one method with one model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cell {
    pub task: String,
    pub method: String,
    pub model: String,
    pub run: u32,
}

impl Cell {
    /// Stable id, also the name of its directory.
    pub fn id(&self) -> String {
        format!(
            "{}__{}__{}__r{}",
            self.task,
            self.method,
            safe(&self.model),
            self.run
        )
    }
}

fn safe(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub tasks: Vec<String>,
    pub langs: Vec<String>,
    pub tiers: Vec<u32>,
}

impl Filter {
    pub fn keep(&self, t: &Task) -> bool {
        glob_any(&self.tasks, &t.id)
            && (self.langs.is_empty() || self.langs.contains(&t.lang))
            && (self.tiers.is_empty() || self.tiers.contains(&t.tier))
    }
}

/// The cells, run-major: every task, method and model gets its first run before any gets
/// its second, so a run that stops early still compares methods on the same tasks.
pub fn expand(tasks: &[Task], methods: &[String], models: &[String], runs: u32) -> Vec<Cell> {
    let mut cells = Vec::new();
    for run in 1..=runs {
        for t in tasks {
            for method in methods {
                for model in models {
                    cells.push(Cell {
                        task: t.id.clone(),
                        method: method.clone(),
                        model: model.clone(),
                        run,
                    });
                }
            }
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, lang: &str, tier: u32) -> Task {
        Task {
            id: id.into(),
            lang: lang.into(),
            tier,
            scope_extra: vec![],
        }
    }

    #[test]
    fn expands_run_major() {
        let tasks = [task("a", "rust", 1), task("b", "ts", 2)];
        let cells = expand(&tasks, &["old".into(), "v2".into()], &["sonnet".into()], 2);
        assert_eq!(cells.len(), 8);
        assert_eq!(cells[0].id(), "a__old__sonnet__r1");
        assert!(cells[..4].iter().all(|c| c.run == 1));
    }

    #[test]
    fn filters() {
        let f = Filter {
            tasks: vec!["rs-*".into()],
            langs: vec![],
            tiers: vec![1],
        };
        assert!(f.keep(&task("rs-01", "rust", 1)));
        assert!(!f.keep(&task("rs-02", "rust", 2)));
        assert!(!f.keep(&task("ts-01", "ts", 1)));
    }

    #[test]
    fn model_in_id_is_path_safe() {
        let c = Cell {
            task: "t".into(),
            method: "m".into(),
            model: "a/b c".into(),
            run: 1,
        };
        assert_eq!(c.id(), "t__m__a_b_c__r1");
    }

    #[test]
    fn loads_tasks() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("x-1")).unwrap();
        std::fs::write(
            d.path().join("x-1/task.json"),
            r#"{"id":"x-1","lang":"rust","tier":2,"scope_extra":["a"],"other":1}"#,
        )
        .unwrap();
        let t = load_tasks(d.path()).unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].scope_extra, ["a"]);
    }
}
