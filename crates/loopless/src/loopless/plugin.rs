//! Plugins: how an outside system (a tracker, a CRM) meets the core without the core knowing it.
//!
//! A plugin is a folder `<home>/plugins/<name>/` with a manifest `plugin.toml` and any
//! executable. It is called as a process, one call at a time, with JSON on stdin and stdout:
//!
//! - `source get ID` prints an item (`loopless.item/0`) on stdout. Used by `--source NAME`.
//! - `hook` reads one event (`loopless.hook/0`, plus `report_file` and `item_file` paths) on stdin.
//!   Exit 0 means delivered. Used after a run, once per event not yet delivered.
//!
//! No daemon, no library, no version negotiation beyond `protocol = 0` (`docs/plugins.md`).

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use super::schema;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    protocol: u32,
    /// The command, run from the plugin folder.
    exec: Vec<String>,
    /// Present when the plugin answers `source get`.
    source: Option<toml::Table>,
    hooks: Option<HooksCfg>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HooksCfg {
    /// Event kinds the plugin wants; empty means every event.
    #[serde(default)]
    on: Vec<String>,
}

pub struct Plugin {
    dir: PathBuf,
    m: Manifest,
}

/// `<home>/config.toml`: the default source and the plugins whose hooks run after every run.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub source: Option<String>,
    #[serde(default)]
    pub plugins: Vec<String>,
}

pub fn config(home: &Path) -> Result<Config> {
    match std::fs::read_to_string(home.join("config.toml")) {
        Ok(t) => toml::from_str(&t).context("config.toml is not valid"),
        Err(_) => Ok(Config::default()),
    }
}

impl Plugin {
    pub fn load(home: &Path, name: &str) -> Result<Self> {
        ensure!(
            !name.is_empty() && !name.contains(['/', '\\']) && name != "." && name != "..",
            "not a plugin name: {name}"
        );
        let dir = home.join("plugins").join(name);
        let text = std::fs::read_to_string(dir.join("plugin.toml"))
            .with_context(|| format!("no plugin {name}: {}/plugin.toml", dir.display()))?;
        let m: Manifest = toml::from_str(&text)
            .with_context(|| format!("{}/plugin.toml is not valid", dir.display()))?;
        ensure!(
            m.protocol == 0,
            "plugin {name} speaks protocol {}, this loopless speaks 0",
            m.protocol
        );
        ensure!(!m.exec.is_empty(), "plugin {name} has an empty exec");
        ensure!(
            m.name == name,
            "plugin folder {name} holds a manifest named {}",
            m.name
        );
        Ok(Self { dir, m })
    }

    /// One call: the plugin folder is the working directory, `LOOPLESS_HOME` names the home.
    fn call(
        &self,
        home: &Path,
        args: &[&str],
        stdin: Option<&str>,
        limit_s: u64,
    ) -> Result<(bool, String, String)> {
        let (prog, rest) = self
            .m
            .exec
            .split_first()
            .ok_or_else(|| anyhow!("empty exec"))?;
        let mut c = Command::new(prog);
        c.args(rest)
            .args(args)
            .current_dir(&self.dir)
            .env("LOOPLESS_HOME", home)
            .env("LOOPLESS_PLUGIN_DIR", &self.dir)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c
            .spawn()
            .with_context(|| format!("cannot start plugin {}", self.m.name))?;
        if let (Some(data), Some(mut si)) = (stdin, child.stdin.take()) {
            let data = data.to_owned();
            std::thread::spawn(move || {
                let w = si.write_all(data.as_bytes());
                drop(w); // the plugin may exit without reading
            });
        }
        let (mut so, mut se) = (
            child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?,
            child.stderr.take().ok_or_else(|| anyhow!("no stderr"))?,
        );
        let t_out = std::thread::spawn(move || {
            let mut s = String::new();
            drop(std::io::Read::read_to_string(&mut so, &mut s));
            s
        });
        let t_err = std::thread::spawn(move || {
            let mut s = String::new();
            drop(std::io::Read::read_to_string(&mut se, &mut s));
            s
        });
        let t0 = Instant::now();
        let ok = loop {
            if let Some(st) = child.try_wait()? {
                break st.success();
            }
            if t0.elapsed() >= Duration::from_secs(limit_s) {
                drop(child.kill());
                drop(child.wait());
                bail!("plugin {} did not answer within {limit_s}s", self.m.name);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let out = t_out.join().unwrap_or_default();
        let err = t_err.join().unwrap_or_default();
        Ok((ok, out, err))
    }

    /// `source get ID`: an item, checked against its schema.
    pub fn fetch_item(&self, home: &Path, id: &str) -> Result<Value> {
        ensure!(
            self.m.source.is_some(),
            "plugin {} has no [source]",
            self.m.name
        );
        let (ok, out, err) = self.call(home, &["source", "get", id], None, 60)?;
        ensure!(ok, "{} could not get {id}: {}", self.m.name, err.trim());
        let v: Value = serde_json::from_str(&out)
            .with_context(|| format!("{} did not print JSON for {id}", self.m.name))?;
        let problems = schema::schema_errors("item", &v)?;
        ensure!(
            problems.is_empty(),
            "{} printed an invalid item for {id}: {}",
            self.m.name,
            problems.join("; ")
        );
        Ok(v)
    }

    /// Passes arguments to the plugin as they are: its own commands (`genfile`, `recordfile`...).
    pub fn passthrough(&self, home: &Path, args: &[String]) -> Result<(bool, String, String)> {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        self.call(home, &a, None, 600)
    }

    fn wants(&self, kind: &str) -> bool {
        self.m
            .hooks
            .as_ref()
            .is_some_and(|h| h.on.is_empty() || h.on.iter().any(|k| k == kind))
    }
}

/// Sends every event of a finished run, not yet delivered, to the plugin. The ledger
/// `<out>/plugin-<name>.jsonl` holds the ids delivered: a second call sends nothing twice.
/// Returns (delivered now, failed now). Never changes the session.
pub fn deliver(home: &Path, out: &Path, name: &str) -> Result<(usize, usize)> {
    let p = Plugin::load(home, name)?;
    let ledger = out.join(format!("plugin-{name}.jsonl"));
    let done: BTreeSet<String> = std::fs::read_to_string(&ledger)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|l| l["ok"] == true)
        .filter_map(|l| l["event"].as_str().map(String::from))
        .collect();
    let (report, item_file) = (out.join("report.json"), out.join("item.json"));
    let (mut sent, mut failed) = (0, 0);
    let events = std::fs::read_to_string(out.join("events.jsonl")).unwrap_or_default();
    for line in events.lines() {
        let Ok(mut e) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let (id, kind) = (
            e["event_id"].as_str().unwrap_or("").to_owned(),
            e["kind"].as_str().unwrap_or("").to_owned(),
        );
        if id.is_empty() || done.contains(&id) || !p.wants(&kind) {
            continue;
        }
        e["report_file"] = json!(report);
        e["item_file"] = json!(item_file);
        let res = p.call(home, &["hook"], Some(&e.to_string()), 60);
        let (ok, detail) = match res {
            Ok((ok, _, err)) => (ok, err.trim().chars().take(200).collect::<String>()),
            Err(x) => (false, format!("{x:#}")),
        };
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&ledger)?;
        writeln!(
            f,
            "{}",
            json!({"event": id, "kind": kind, "ok": ok, "detail": detail})
        )?;
        if ok {
            sent += 1;
        } else {
            failed += 1;
        }
    }
    Ok((sent, failed))
}

/// Runs the plugins' hooks after a session and leaves `<out>/hooks.done` for a pilot to see.
pub fn deliver_all(home: &Path, out: &Path, names: &[String]) {
    let mut summary = serde_json::Map::new();
    for n in names {
        let r = match deliver(home, out, n) {
            Ok((sent, failed)) => json!({"delivered": sent, "failed": failed}),
            Err(e) => json!({"error": format!("{e:#}")}),
        };
        summary.insert(n.clone(), r);
    }
    drop(std::fs::write(
        out.join("hooks.done"),
        Value::Object(summary).to_string(),
    ));
}
