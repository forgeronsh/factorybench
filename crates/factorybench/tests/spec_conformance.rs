//! Every example of `spec/` against its schema and rules, as `spec/conformance/*.json` says.
//! Rules that only the Python reference checks (item gate, run overlap, cell C1 to C5) are
//! skipped here: an example that expects one of those is accepted when the schema passes.

use std::path::PathBuf;

use factorybench::loopless::schema;
use serde_json::Value;

fn spec() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spec")
}

#[test]
fn examples_match_the_manifests() {
    let mut checked = 0;
    for m in ["manifest.json", "manifest.item.json"] {
        let text = std::fs::read_to_string(spec().join("conformance").join(m)).expect("manifest");
        let manifest: Value = serde_json::from_str(&text).expect("manifest json");
        for e in manifest["examples"].as_array().expect("examples") {
            let file = e["file"].as_str().expect("file");
            let doc: Value =
                serde_json::from_str(&std::fs::read_to_string(spec().join(file)).expect("example"))
                    .expect("example json");
            let kind = e["schema"]
                .as_str()
                .expect("schema")
                .trim_end_matches(".schema.json");
            let problems = schema::check_as(kind, &doc).expect("check");
            let valid = e["valid"].as_bool().expect("valid");
            let rule = e.get("rule").and_then(Value::as_str);
            let rust_rules = matches!(rule, Some(r) if kind == "session" && r.starts_with('R'));
            let ok = match (valid, rule) {
                (true, _) => problems.is_empty(),
                (false, None) => !problems.is_empty(),
                (false, Some(r)) if rust_rules => problems == [r.to_string()],
                // a rule only the Python reference implements: the schema must pass
                (false, Some(_)) => problems.is_empty(),
            };
            assert!(
                ok,
                "{file}: expected valid={valid} rule={rule:?}, got {problems:?}"
            );
            checked += 1;
        }
    }
    assert!(checked >= 58, "only {checked} examples checked");
}
