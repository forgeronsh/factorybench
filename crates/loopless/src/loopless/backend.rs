//! The `files` backend (`spec/adapters.md`, part B): a folder with `<id>.json` (the item) and
//! `<id>.log` (append-only events, one JSON line each). Every write carries a key, and a key
//! already in the log is not written twice (A9, A10): the verbs are idempotent.

use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::util::rfc3339;

pub struct Files {
    pub root: PathBuf,
}

impl Files {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn log_path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.log"))
    }

    pub fn get(&self, id: &str) -> Result<Value> {
        let p = self.root.join(format!("{id}.json"));
        let t = std::fs::read_to_string(&p)
            .with_context(|| format!("item {id} not found in {}", self.root.display()))?;
        Ok(serde_json::from_str(&t)?)
    }

    pub fn raw_item(&self, id: &str) -> Result<Vec<u8>> {
        Ok(std::fs::read(self.root.join(format!("{id}.json")))?)
    }

    fn lines(&self, id: &str) -> Vec<Value> {
        std::fs::read_to_string(self.log_path(id))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// `triage` until a `transition` line says otherwise.
    pub fn category(&self, id: &str) -> (String, Option<String>) {
        self.lines(id)
            .iter()
            .rev()
            .find(|l| l["kind"] == "transition")
            .map_or(("triage".to_string(), None), |l| {
                (
                    l["category"].as_str().unwrap_or("triage").to_string(),
                    l["attention"].as_str().map(String::from),
                )
            })
    }

    fn append(&self, id: &str, line: Value, key: &str) -> Result<bool> {
        if self
            .lines(id)
            .iter()
            .any(|l| l["key"] == key && l["kind"] == line["kind"])
        {
            return Ok(false);
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.log_path(id))?;
        writeln!(f, "{line}")?;
        Ok(true)
    }

    fn base(kind: &str, key: &str) -> Value {
        json!({"at": rfc3339(std::time::SystemTime::now()), "actor": "harness", "kind": kind, "key": key})
    }

    pub fn transition(
        &self,
        id: &str,
        category: &str,
        attention: Option<&str>,
        key: &str,
    ) -> Result<bool> {
        if !["triage", "ready", "active", "done", "dropped"].contains(&category) {
            bail!("unknown category `{category}`");
        }
        let mut l = Self::base("transition", key);
        l["category"] = json!(category);
        l["attention"] = json!(attention);
        self.append(id, l, key)
    }

    pub fn comment(&self, id: &str, text: &str, key: &str) -> Result<bool> {
        let mut l = Self::base("comment", key);
        l["text"] = json!(text);
        self.append(id, l, key)
    }

    pub fn link(&self, id: &str, target: &str, text: &str, key: &str) -> Result<bool> {
        let mut l = Self::base("link", key);
        l["ref"] = json!(target);
        l["text"] = json!(text);
        self.append(id, l, key)
    }
}
