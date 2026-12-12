//! Keeps the hidden pack away from the agent that writes the code.
//!
//! The pack may sit in the public repository (`hidden/` next to the harness), so the
//! agent's directory must never be inside it, nor contain it, and the agent must be told
//! not to read it. Two layers: a check at build time (paths cannot overlap), and deny rules
//! given to the agent. A deny rule is not a sandbox (a shell can still `cat`): run on a
//! throwaway machine, and the first layer is what makes the default setup safe, because
//! the work directory lives in the system temp directory, outside the checkout.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::config::Config;

/// The pack the harness will read: `--hidden`, then `FACTORYBENCH_HIDDEN`, then `hidden/`
/// next to the harness.
pub fn hidden_pack(cfg: &Config) -> PathBuf {
    cfg.bench
        .hidden
        .clone()
        .or_else(|| std::env::var_os("FACTORYBENCH_HIDDEN").map(PathBuf::from))
        .unwrap_or_else(|| {
            cfg.bench
                .program
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .join("hidden")
        })
}

/// Absolute form of a path that may not exist yet: the longest existing ancestor is
/// canonicalized, the rest is appended as written.
fn absolute(p: &Path) -> PathBuf {
    let base = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(p)
    };
    let mut rest = Vec::new();
    let mut cur = base.as_path();
    loop {
        if let Ok(c) = cur.canonicalize() {
            let mut out = c;
            out.extend(rest.iter().rev());
            return out;
        }
        match (cur.file_name(), cur.parent()) {
            (Some(n), Some(parent)) => {
                rest.push(n.to_owned());
                cur = parent;
            }
            _ => return base,
        }
    }
}

fn overlaps(a: &Path, b: &Path) -> bool {
    let (a, b) = (absolute(a), absolute(b));
    a.starts_with(&b) || b.starts_with(&a)
}

/// Fails when an agent could reach the pack through the directories it is given.
pub fn check(cfg: &Config, add_dirs: &[PathBuf]) -> Result<()> {
    let hidden = hidden_pack(cfg);
    let work = cfg.work_dir();
    if overlaps(&work, &hidden) {
        bail!(
            "the work directory {} and the hidden pack {} overlap: the agent would see the pack. \
             Use --work with a directory outside the checkout (the default is in the system temp directory)",
            work.display(),
            hidden.display()
        );
    }
    for d in add_dirs {
        if overlaps(d, &hidden) {
            bail!(
                "the directory {} given to an agent overlaps the hidden pack {}",
                d.display(),
                hidden.display()
            );
        }
    }
    Ok(())
}

/// Deny rules for Claude's file tools, to add to the role's disallowed tools.
pub fn deny_rules(cfg: &Config) -> Vec<String> {
    let h = absolute(&hidden_pack(cfg));
    let h = h.to_string_lossy();
    ["Read", "Grep", "Glob", "Edit"]
        .iter()
        .map(|t| format!("{t}(/{}/**)", h.trim_start_matches('/')))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(work: &Path, hidden: &Path) -> Config {
        let mut c = Config {
            work: Some(work.to_path_buf()),
            ..Config::default()
        };
        c.bench.hidden = Some(hidden.to_path_buf());
        c
    }

    #[test]
    fn separate_directories_pass() {
        let t = tempfile::tempdir().unwrap();
        let c = cfg(&t.path().join("work"), &t.path().join("hidden"));
        check(&c, &[t.path().join("plugin")]).unwrap();
    }

    #[test]
    fn work_inside_the_pack_or_around_it_fails() {
        let t = tempfile::tempdir().unwrap();
        let inside = cfg(&t.path().join("hidden/work"), &t.path().join("hidden"));
        assert!(check(&inside, &[]).is_err());
        let around = cfg(t.path(), &t.path().join("hidden"));
        assert!(check(&around, &[]).is_err());
    }

    #[test]
    fn an_added_directory_that_holds_the_pack_fails() {
        let t = tempfile::tempdir().unwrap();
        let c = cfg(&t.path().join("w"), &t.path().join("repo/hidden"));
        assert!(check(&c, &[t.path().join("repo")]).is_err());
    }

    #[test]
    fn deny_rules_name_the_pack() {
        let t = tempfile::tempdir().unwrap();
        let c = cfg(&t.path().join("w"), &t.path().join("hidden"));
        let r = deny_rules(&c);
        assert_eq!(r.len(), 4);
        assert!(r[0].starts_with("Read(//") || r[0].starts_with("Read(/"));
        assert!(r[0].ends_with("hidden/**)"));
    }
}
