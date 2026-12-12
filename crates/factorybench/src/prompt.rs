//! The prompt of a role, rendered from the method spec: what `fb run` gives an agent, and what
//! `fb prompt` prints for a skill that drives subagents by hand, so both use one source.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use crate::engine::LoadedMethod;
use crate::text;

#[derive(Debug, Clone)]
pub struct Rendered {
    pub prompt: String,
    /// Instruction files of the role, to append to the system prompt (None: no file).
    pub system: Option<String>,
    pub add_dirs: Vec<PathBuf>,
}

/// The placeholders of a run directory: `dir/repo`, `dir/tickets/<task>.md` and friends.
pub fn values(
    method: &LoadedMethod,
    task: &str,
    n: u32,
    role: &str,
    round: u32,
    dir: &Path,
    model: &str,
) -> BTreeMap<String, String> {
    let tickets = dir.join("tickets");
    let p = |p: &Path| p.to_string_lossy().into_owned();
    let mut v = BTreeMap::new();
    v.insert("task".to_owned(), task.to_owned());
    v.insert("run".to_owned(), p(dir));
    v.insert("repo".to_owned(), p(&dir.join("repo")));
    v.insert("tickets".to_owned(), p(&tickets));
    v.insert("ticket".to_owned(), p(&tickets.join(format!("{task}.md"))));
    v.insert("n".to_owned(), n.to_string());
    v.insert("round".to_owned(), round.to_string());
    v.insert("branch".to_owned(), format!("nf-{n}"));
    v.insert(
        "instructions".to_owned(),
        method.instructions.get(role).cloned().unwrap_or_default(),
    );
    v.insert("model".to_owned(), model.to_owned());
    v.insert(
        "review".to_owned(),
        p(&tickets.join(format!("{task}.Review.md"))),
    );
    v.insert(
        "comments".to_owned(),
        p(&tickets.join(format!("{task}.comments.md"))),
    );
    v.insert(
        "report".to_owned(),
        p(&tickets.join(format!("{task}.raw.md"))),
    );
    v.insert("ticket_out".to_owned(), p(&dir.join("ticket-out.md")));
    for (k, val) in &method.vars {
        v.insert(k.clone(), val.clone());
    }
    v
}

pub fn render_role(
    method: &LoadedMethod,
    task: &str,
    n: u32,
    role: &str,
    round: u32,
    dir: &Path,
    model: &str,
) -> Result<Rendered> {
    let spec = method
        .spec
        .roles
        .get(role)
        .with_context(|| format!("no role {role}"))?;
    let owned = values(method, task, n, role, round, dir, model);
    let map: BTreeMap<&str, String> = owned.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let prompt =
        text::render(&spec.prompt, &map).map_err(|e| anyhow!("roles.{role}.prompt {e}"))?;
    let add_dirs = spec
        .add_dirs
        .iter()
        .map(|d| {
            text::render(d, &map)
                .map(PathBuf::from)
                .map_err(|e| anyhow!("roles.{role}.add_dirs {e}"))
        })
        .collect::<Result<Vec<_>>>()?;
    let system = method
        .instructions
        .get(role)
        .filter(|s| !s.trim().is_empty())
        .cloned();
    Ok(Rendered {
        prompt,
        system,
        add_dirs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::MethodSpec;

    #[test]
    fn renders_a_role_with_vars() {
        let spec = MethodSpec::parse(
            "name = \"m\"\n[vars]\nplugin = \"/p\"\n[roles.coder]\nadd_dirs = [\"{plugin}\"]\nprompt = \"{task} {n} {repo} {plugin} {ticket}\"\n",
        )
        .unwrap();
        let (m, _) = LoadedMethod::load(spec, &|_| None, false).unwrap();
        let r = render_role(&m, "ts-01", 2, "coder", 1, Path::new("/run/x"), "sonnet").unwrap();
        assert_eq!(r.prompt, "ts-01 2 /run/x/repo /p /run/x/tickets/ts-01.md");
        assert_eq!(r.add_dirs, [PathBuf::from("/p")]);
        assert!(r.system.is_none());
    }
}
