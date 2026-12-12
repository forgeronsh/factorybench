//! What a run writes, and reads back to resume:
//!
//! ```text
//! <out>/run.json            manifest: config, methods, cells (written once, checked on resume)
//! <out>/runs.jsonl          one row per finished cell, the format of report.py
//! <out>/events.jsonl        every event of every session, with a timestamp
//! <out>/cells/<id>/result.json   the result of a finished cell: its presence means "done"
//! <out>/cells/<id>/logs/    raw output of each agent session
//! ```
//!
//! The layout follows what other runners do: one directory per unit of work, a result file
//! written last and atomically (Terminal-Bench's `results.json` per trial, Inspect's log per
//! sample, the SWE-bench harness's per-instance report). A cell without `result.json` is not
//! done, whatever else is in its directory.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::agent::{AgentStatus, Usage};
use crate::config::Config;
use crate::matrix::Cell;
use crate::scoring::RunRow;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The hidden tests pass.
    Pass,
    /// They do not.
    Fail,
    /// The runner could not get a verdict: infrastructure failed, even after the retries.
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageRecord {
    pub role: String,
    pub round: u32,
    pub model: String,
    pub status: AgentStatus,
    pub usage: Usage,
    pub cost_usd: f64,
    pub turns: u32,
    pub tool_calls: u32,
    pub seconds: f64,
    pub session_id: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CellResult {
    pub id: String,
    pub cell: Cell,
    pub verdict: Verdict,
    /// An agent session of the cell hit the time limit.
    pub timed_out: bool,
    pub row: Option<RunRow>,
    pub error: Option<String>,
    pub stages: Vec<StageRecord>,
    pub cost_usd: f64,
    pub started_ms: u64,
    /// Wall time of the cell on this machine, scoring included.
    pub wall_seconds: f64,
    pub attempts: u32,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Everything that must be the same for a resumed run to be comparable with the first part.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub created_ms: u64,
    pub config: Config,
    /// Method name to a digest of its spec and instruction files.
    pub methods: BTreeMap<String, String>,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone)]
pub struct Store {
    pub root: PathBuf,
}

impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root.join("cells"))
            .with_context(|| format!("cannot create {}", root.display()))?;
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.root.join("run.json")
    }

    pub fn rows_path(&self) -> PathBuf {
        self.root.join("runs.jsonl")
    }

    pub fn cell_dir(&self, id: &str) -> PathBuf {
        self.root.join("cells").join(id)
    }

    pub fn log_path(&self, id: &str, role: &str, round: u32) -> PathBuf {
        self.cell_dir(id)
            .join("logs")
            .join(format!("{role}-{round}.jsonl"))
    }

    pub fn load_manifest(&self) -> Result<Option<Manifest>> {
        let p = self.manifest_path();
        if !p.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&p)?;
        Ok(Some(
            serde_json::from_str(&text).with_context(|| format!("{} is corrupt", p.display()))?,
        ))
    }

    pub fn save_manifest(&self, m: &Manifest) -> Result<()> {
        write_atomic(&self.manifest_path(), &serde_json::to_vec_pretty(m)?)
    }

    pub fn save_result(&self, r: &CellResult) -> Result<()> {
        let dir = self.cell_dir(&r.id);
        std::fs::create_dir_all(&dir)?;
        write_atomic(&dir.join("result.json"), &serde_json::to_vec_pretty(r)?)?;
        if let Some(row) = &r.row {
            self.append_line(&self.rows_path(), &serde_json::to_string(row)?)?;
        }
        Ok(())
    }

    /// Results of finished cells. A file that does not parse is reported, and its cell is
    /// treated as not done.
    pub fn load_results(&self) -> Result<(BTreeMap<String, CellResult>, Vec<String>)> {
        let mut out = BTreeMap::new();
        let mut bad = Vec::new();
        let dir = self.root.join("cells");
        if !dir.exists() {
            return Ok((out, bad));
        }
        for e in std::fs::read_dir(dir)? {
            let p = e?.path().join("result.json");
            if !p.exists() {
                continue;
            }
            match std::fs::read_to_string(&p)
                .map_err(anyhow::Error::from)
                .and_then(|t| Ok(serde_json::from_str::<CellResult>(&t)?))
            {
                Ok(r) => {
                    out.insert(r.id.clone(), r);
                }
                Err(e) => bad.push(format!("{}: {e}", p.display())),
            }
        }
        Ok((out, bad))
    }

    /// Rows of `runs.jsonl` rebuilt from the results, so that the file always agrees with the
    /// cells (a retried error leaves no stale row).
    pub fn rebuild_rows(&self, results: &BTreeMap<String, CellResult>) -> Result<()> {
        let mut text = String::new();
        let mut rows: Vec<&CellResult> = results.values().filter(|r| r.row.is_some()).collect();
        rows.sort_by_key(|r| (r.cell.run, r.id.clone()));
        for r in rows {
            if let Some(row) = &r.row {
                text.push_str(&serde_json::to_string(row)?);
                text.push('\n');
            }
        }
        write_atomic(&self.rows_path(), text.as_bytes())
    }

    pub fn append_line(&self, path: &Path, line: &str) -> Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        writeln!(f, "{line}")?;
        Ok(())
    }

    pub fn append_event(&self, line: &str) -> Result<()> {
        self.append_line(&self.root.join("events.jsonl"), line)
    }
}

/// Writes next to the target, then renames: a reader never sees half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).with_context(|| format!("cannot write {}", tmp.display()))?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(id: &str, pass: bool) -> CellResult {
        let cell = Cell {
            task: "t".into(),
            method: id.into(),
            model: "m".into(),
            run: 1,
        };
        CellResult {
            id: cell.id(),
            cell,
            verdict: if pass { Verdict::Pass } else { Verdict::Fail },
            timed_out: false,
            row: None,
            error: None,
            stages: vec![],
            cost_usd: 0.5,
            started_ms: 1,
            wall_seconds: 2.0,
            attempts: 1,
        }
    }

    #[test]
    fn results_round_trip_and_bad_files_are_reported() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        s.save_result(&result("a", true)).unwrap();
        s.save_result(&result("b", false)).unwrap();
        std::fs::create_dir_all(s.cell_dir("broken")).unwrap();
        std::fs::write(s.cell_dir("broken").join("result.json"), "{not json").unwrap();
        std::fs::create_dir_all(s.cell_dir("half")).unwrap(); // no result.json: not done
        let (ok, bad) = s.load_results().unwrap();
        assert_eq!(ok.len(), 2);
        assert_eq!(bad.len(), 1);
    }

    #[test]
    fn atomic_write_leaves_no_tmp() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.json");
        write_atomic(&p, b"1").unwrap();
        assert!(p.exists() && !p.with_extension("tmp").exists());
    }
}
