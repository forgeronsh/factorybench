//! The method spec: a TOML file that says how a method works (roles, instruction files, a
//! model per role, budgets, tools, review policy), so the runner can run "old", "v2" or any
//! variant on the same tasks and produce comparable results.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::text;

/// Names a prompt template may use. `{instructions}` is the text of the role's instruction
/// files, for a method that wants it inline instead of in the system prompt.
pub const PLACEHOLDERS: &[&str] = &[
    "task",
    "run",
    "repo",
    "tickets",
    "ticket",
    "n",
    "round",
    "branch",
    "instructions",
    "model",
    "review",
    "comments",
    "report",
    "ticket_out",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MethodSpec {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub pipeline: Pipeline,
    /// Absent: no review, the coder's result is scored as it is.
    #[serde(default)]
    pub review: Option<ReviewPolicy>,
    pub roles: BTreeMap<String, RoleSpec>,
    /// Extra placeholders: name (lowercase and underscores) to a value. `${VAR}` and
    /// `${VAR:-default}` are expanded; a relative path is relative to the spec file.
    #[serde(default)]
    pub vars: BTreeMap<String, String>,
    /// Where the spec was read from, to resolve its relative paths. Not part of the file.
    #[serde(skip)]
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pipeline {
    /// Roles run in this order before the review: `author` (writes the ticket the coder
    /// gets) and `coder` (works it).
    #[serde(default = "default_stages")]
    pub stages: Vec<String>,
}

fn default_stages() -> Vec<String> {
    vec!["coder".to_owned()]
}

impl Default for Pipeline {
    fn default() -> Self {
        Self {
            stages: default_stages(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewPolicy {
    #[serde(default = "default_reviewer")]
    pub reviewer: String,
    /// The role that fixes a blocking review: `fixer` when the spec has one, else `coder`.
    #[serde(default)]
    pub fixer: Option<String>,
    /// Rounds of review at most; a review that is still invalid after the last one fails
    /// the review objective.
    #[serde(default = "default_rounds")]
    pub max_rounds: u32,
}

fn default_reviewer() -> String {
    "reviewer".to_owned()
}
fn default_rounds() -> u32 {
    2
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleSpec {
    /// Pins this role to a model. Without it, the model of the cell.
    #[serde(default)]
    pub model: Option<String>,
    /// Files appended to the system prompt, in order. `${VAR}` and `${VAR:-default}` are
    /// expanded; a relative path is relative to the spec file.
    #[serde(default)]
    pub instructions: Vec<String>,
    /// Template of the prompt given to the agent. See `PLACEHOLDERS`.
    pub prompt: String,
    /// Directories the agent may read besides its working directory (`--add-dir`), for
    /// example the plugin that holds the method. May use `{vars}`.
    #[serde(default)]
    pub add_dirs: Vec<String>,
    #[serde(default)]
    pub max_turns: Option<u32>,
    #[serde(default)]
    pub max_budget_usd: Option<f64>,
    #[serde(default)]
    pub allowed_tools: Vec<String>,
    #[serde(default)]
    pub disallowed_tools: Vec<String>,
    #[serde(default)]
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

impl MethodSpec {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read method spec {}", path.display()))?;
        let mut spec = Self::parse(&text).with_context(|| format!("in {}", path.display()))?;
        spec.dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        Ok(spec)
    }

    pub fn parse(text: &str) -> Result<Self> {
        let spec: Self = toml::from_str(text).context("method spec is not valid")?;
        spec.check()?;
        Ok(spec)
    }

    /// Everything that can be checked without the filesystem.
    fn check(&self) -> Result<()> {
        if self.name.trim().is_empty() || self.name.contains(['/', ' ']) {
            bail!(
                "name must be one word without / or spaces, got {:?}",
                self.name
            );
        }
        if self.pipeline.stages.is_empty() {
            bail!("pipeline.stages is empty");
        }
        for stage in &self.pipeline.stages {
            if !matches!(stage.as_str(), "author" | "coder") {
                bail!("pipeline stage {stage:?} is not author or coder");
            }
        }
        if !self.pipeline.stages.iter().any(|s| s == "coder") {
            bail!("pipeline.stages needs a coder: nothing else writes code");
        }
        let mut needed: Vec<&str> = self.pipeline.stages.iter().map(String::as_str).collect();
        if let Some(r) = &self.review {
            if r.max_rounds == 0 {
                bail!("review.max_rounds must be at least 1");
            }
            needed.push(&r.reviewer);
            if let Some(f) = &r.fixer {
                needed.push(f);
            }
        }
        for role in needed {
            if !self.roles.contains_key(role) {
                bail!("role {role:?} is used but not defined in [roles.{role}]");
            }
        }
        for k in self.vars.keys() {
            if !k.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                || PLACEHOLDERS.contains(&k.as_str())
            {
                bail!(
                    "vars.{k}: a name is lowercase letters and underscores, and not a built-in placeholder"
                );
            }
        }
        for (name, role) in &self.roles {
            let known = |p: &str| PLACEHOLDERS.contains(&p) || self.vars.contains_key(p);
            for p in text::placeholders(&role.prompt)
                .into_iter()
                .chain(role.instructions.iter().flat_map(|i| text::placeholders(i)))
                .chain(role.add_dirs.iter().flat_map(|i| text::placeholders(i)))
            {
                if !known(&p) {
                    bail!(
                        "roles.{name} uses {{{p}}}, which is not a placeholder ({}) or a [vars] entry",
                        PLACEHOLDERS.join(", ")
                    );
                }
            }
            if role.prompt.trim().is_empty() {
                bail!("roles.{name}.prompt is empty");
            }
            if let Some(b) = role.max_budget_usd
                && b <= 0.0
            {
                bail!("roles.{name}.max_budget_usd must be positive");
            }
        }
        Ok(())
    }

    /// The role a review round hands a blocking review to.
    pub fn fixer_role(&self) -> &str {
        match self.review.as_ref().and_then(|r| r.fixer.as_deref()) {
            Some(f) => f,
            None if self.roles.contains_key("fixer") => "fixer",
            None => "coder",
        }
    }

    /// The `[vars]` with `${VAR}` expanded and relative paths made absolute from the spec.
    pub fn resolved_vars(
        &self,
        lookup: &impl Fn(&str) -> Option<String>,
    ) -> Result<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        for (k, v) in &self.vars {
            let e = text::expand(v, lookup).map_err(|e| anyhow::anyhow!("vars.{k}: {e}"))?;
            let p = PathBuf::from(&e);
            let value = if (e.starts_with("./") || e.starts_with("../")) && p.is_relative() {
                self.dir.join(p).to_string_lossy().into_owned()
            } else {
                e
            };
            out.insert(k.clone(), value);
        }
        Ok(out)
    }

    /// Renders a string of the spec that may use `{vars}`.
    pub fn with_vars(&self, s: &str, vars: &BTreeMap<String, String>) -> Result<String> {
        let map: BTreeMap<&str, String> =
            vars.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        Ok(text::render(s, &map)?)
    }

    /// Reads and joins the instruction files of `role`, each under a header that names its
    /// path as written in the spec. Fails when a file or variable is missing.
    pub fn instructions_text(
        &self,
        role: &str,
        lookup: &impl Fn(&str) -> Option<String>,
    ) -> Result<String> {
        let Some(spec) = self.roles.get(role) else {
            bail!("no role {role}");
        };
        let vars = self.resolved_vars(lookup)?;
        let mut out = String::new();
        for raw in &spec.instructions {
            let expanded = text::expand(raw, lookup)
                .map_err(|e| anyhow::anyhow!("roles.{role}.instructions {raw:?}: {e}"))?;
            let expanded = self.with_vars(&expanded, &vars)?;
            let path = {
                let p = PathBuf::from(&expanded);
                if p.is_absolute() { p } else { self.dir.join(p) }
            };
            let body = std::fs::read_to_string(&path).with_context(|| {
                format!("roles.{role}.instructions: cannot read {}", path.display())
            })?;
            out.push_str(&format!("<!-- instructions: {raw} -->\n{body}\n\n"));
        }
        Ok(out)
    }

    /// A short line for lists: stages, review, models.
    pub fn summary(&self) -> String {
        let review = self.review.as_ref().map_or_else(
            || "no review".to_owned(),
            |r| format!("review x{}", r.max_rounds),
        );
        format!("{} · {}", self.pipeline.stages.join(" > "), review)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"
name = "demo"
[pipeline]
stages = ["author", "coder"]
[review]
max_rounds = 2
[roles.author]
prompt = "write the ticket for {task} in {run}"
[roles.coder]
model = "sonnet"
instructions = ["${FB_TEST_DIR:-.}/coder.md"]
prompt = "work {ticket}"
max_turns = 40
allowed_tools = ["Read", "Edit", "Bash"]
[roles.reviewer]
prompt = "review {branch} round {round}"
"#;

    #[test]
    fn parses_a_spec() {
        let s = MethodSpec::parse(GOOD).unwrap();
        assert_eq!(s.name, "demo");
        assert_eq!(s.fixer_role(), "coder");
        assert_eq!(s.summary(), "author > coder · review x2");
    }

    #[test]
    fn refuses_an_unknown_key() {
        let bad = GOOD.replace("max_turns = 40", "max_turn = 40");
        assert!(MethodSpec::parse(&bad).is_err());
    }

    #[test]
    fn refuses_a_missing_role() {
        let bad = GOOD.replace("[roles.reviewer]", "[roles.other]");
        let e = MethodSpec::parse(&bad).unwrap_err().to_string();
        assert!(e.contains("reviewer"), "{e}");
    }

    #[test]
    fn refuses_an_unknown_placeholder() {
        let bad = GOOD.replace("{ticket}", "{tiket}");
        let e = MethodSpec::parse(&bad).unwrap_err().to_string();
        assert!(e.contains("tiket"), "{e}");
    }

    #[test]
    fn reads_instruction_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("coder.md"), "be brief").unwrap();
        let mut s = MethodSpec::parse(GOOD).unwrap();
        s.dir = dir.path().to_path_buf();
        let t = s.instructions_text("coder", &|_| None).unwrap();
        assert!(t.contains("be brief"));
        assert!(t.contains("instructions: ${FB_TEST_DIR:-.}/coder.md"));
    }
}

#[cfg(test)]
mod shipped {
    use super::*;

    /// The specs of `methods/` stay valid.
    #[test]
    fn shipped_specs_parse() {
        let dir = std::path::Path::new("../../methods");
        let mut n = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "toml") {
                MethodSpec::load(&path).unwrap_or_else(|e| panic!("{}: {e:#}", path.display()));
                n += 1;
            }
        }
        assert!(n >= 3);
    }
}
