//! Small text helpers: strict placeholder rendering, `${VAR}` expansion and `*` globs.
//!
//! The strict `{placeholder}` rendering follows `minifactory run` (forgeronsh/minifactory,
//! `crates/minifactory-cli/src/run.rs`, `render`): a `{word}` that is no known placeholder
//! is refused, since it is most likely a typo; other braces stay as they are.

use std::collections::BTreeMap;

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RenderError {
    #[error("uses {{{0}}}, which is not one of: {1}")]
    Unknown(String, String),
}

/// The names `{name}` a template uses, in order, without duplicates.
pub fn placeholders(template: &str) -> Vec<String> {
    let mut found = Vec::new();
    scan(template, |name| {
        if !found.iter().any(|n| n == name) {
            found.push(name.to_owned());
        }
        None
    });
    found
}

/// Walks `{name}` tokens. `f` returns the replacement, or `None` to keep the token as is.
/// `{{` and `}}` are literal braces and are emitted as one brace.
fn scan(template: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '{' if matches!(chars.peek(), Some((_, '{'))) => {
                chars.next();
                out.push('{');
            }
            '}' if matches!(chars.peek(), Some((_, '}'))) => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let rest = template.get(i + 1..).unwrap_or_default();
                let name = rest.split('}').next().filter(|n| {
                    rest.len() > n.len()
                        && !n.is_empty()
                        && n.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                });
                match name {
                    Some(name) => {
                        match f(name) {
                            Some(value) => out.push_str(&value),
                            None => {
                                out.push('{');
                                out.push_str(name);
                                out.push('}');
                            }
                        }
                        for _ in 0..name.chars().count() + 1 {
                            chars.next();
                        }
                    }
                    None => out.push('{'),
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Replaces each `{name}` by its value; a name without a value is an error.
pub fn render(template: &str, values: &BTreeMap<&str, String>) -> Result<String, RenderError> {
    let mut error = None;
    let out = scan(template, |name| match values.get(name) {
        Some(v) => Some(v.clone()),
        None => {
            error.get_or_insert_with(|| {
                RenderError::Unknown(
                    name.to_owned(),
                    values.keys().copied().collect::<Vec<_>>().join(", "),
                )
            });
            None
        }
    });
    match error {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// Expands `${VAR}` and `${VAR:-default}` with `lookup`. An unset variable without a default
/// is an error that names it.
pub fn expand(s: &str, lookup: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            return Err(format!("unterminated ${{ in {s:?}"));
        };
        let spec = &after[..end];
        let (name, default) = match spec.split_once(":-") {
            Some((n, d)) => (n, Some(d)),
            None => (spec, None),
        };
        match lookup(name)
            .filter(|v| !v.is_empty())
            .or(default.map(str::to_owned))
        {
            Some(v) => out.push_str(&v),
            None => return Err(format!("${{{name}}} is not set")),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// `*` matches any run of characters, `?` one character; everything else is literal.
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// True when `text` matches any pattern, or when there is no pattern.
pub fn glob_any(patterns: &[String], text: &str) -> bool {
    patterns.is_empty() || patterns.iter().any(|p| glob(p, text))
}

/// A string cut to `max` characters with an ellipsis.
pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let cut: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vals() -> BTreeMap<&'static str, String> {
        BTreeMap::from([("task", "ts-01".to_owned()), ("n", "2".to_owned())])
    }

    #[test]
    fn renders_known_placeholders() {
        assert_eq!(
            render("do {task} run {n}", &vals()).unwrap(),
            "do ts-01 run 2"
        );
    }

    #[test]
    fn refuses_unknown_placeholder() {
        let err = render("do {taks}", &vals()).unwrap_err();
        assert!(err.to_string().contains("{taks}"));
    }

    #[test]
    fn keeps_other_braces_and_escapes() {
        assert_eq!(
            render("if (a) { b } {{task}} {Task} {task}", &vals()).unwrap(),
            "if (a) { b } {task} {Task} ts-01"
        );
    }

    #[test]
    fn lists_placeholders() {
        assert_eq!(placeholders("{a} {b} {a} {{c}}"), ["a", "b"]);
    }

    #[test]
    fn expands_variables() {
        let l = |n: &str| (n == "HOME").then(|| "/h".to_owned());
        assert_eq!(expand("${HOME}/x", l).unwrap(), "/h/x");
        assert_eq!(expand("${NOPE:-../nf}/x", l).unwrap(), "../nf/x");
        assert!(expand("${NOPE}", l).unwrap_err().contains("NOPE"));
    }

    #[test]
    fn globs() {
        assert!(glob("ts-*", "ts-01-x"));
        assert!(glob("*-rs-*", "a-rs-b"));
        assert!(glob("ts-0?", "ts-01"));
        assert!(!glob("rs-*", "ts-01"));
        assert!(glob_any(&[], "anything"));
    }
}
