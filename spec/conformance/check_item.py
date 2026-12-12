"""Conformance check of the item, run and event examples.

Run from anywhere: python3 -I spec/conformance/check_item.py
Reads manifest.item.json, validates each file against its schema (JSON Schema 2020-12, all
schemas of spec/schema in one registry, so event.schema.json can use the session usage), then
applies the rules below that a machine can check on one file. Expectations per entry:
  valid: true             schema passes and no rule fails
  valid: false, rule: X   schema passes and exactly rule X fails
  valid: false, no rule   schema fails
For item files it also prints the intake gate (I10), as information. Exits 1 on any mismatch.
The docs win when they disagree with this file: spec/item.md, spec/harness.md, spec/adapters.md.
"""

import json
import pathlib
import posixpath
import sys

from jsonschema import Draft202012Validator
from referencing import Registry, Resource

SPEC = pathlib.Path(__file__).resolve().parent.parent


def load_schemas():
    schemas, registry = {}, Registry()
    for p in sorted((SPEC / "schema").glob("*.schema.json")):
        s = json.loads(p.read_text())
        schemas[p.name] = s
        registry = registry.with_resource(s["$id"], Resource.from_contents(s))
    return schemas, registry


def inside(child, parent):
    """Lexical containment of absolute or relative POSIX paths (the harness also resolves links)."""
    c, p = posixpath.normpath(child), posixpath.normpath(parent)
    return c == p or c.startswith(p.rstrip("/") + "/")


def item_rules(d):
    ids = [c["id"] for c in d.get("acceptance", []) if "id" in c]
    return ["I8"] if len(ids) != len(set(ids)) else []


def run_rules(d):
    failed = []
    ws = d.get("workspace", {}).get("dir")
    overlay = d.get("check", {}).get("overlay")
    if ws and overlay and (inside(overlay, ws) or inside(ws, overlay)):
        failed.append("H2")
    if ws and inside(d["out"], ws):
        failed.append("H3")
    return failed


RULES = {"item.schema.json": item_rules, "run.schema.json": run_rules}


def gate(d):
    """I10. Structural only: no keyword search in the text."""
    crit = d.get("acceptance", [])
    n = len(d["intention"])
    g = {
        "has_acceptance": len(crit) > 0,
        "has_proof": any("proof" in c for c in crit),
        "length_ok": 40 <= n <= 4000,
    }
    g["ready"] = all(g.values())
    return g


def main():
    schemas, registry = load_schemas()
    manifest = json.loads((SPEC / "conformance" / "manifest.item.json").read_text())
    failures = 0
    for e in manifest["examples"]:
        doc = json.loads((SPEC / e["file"]).read_text())
        errors = list(Draft202012Validator(schemas[e["schema"]], registry=registry).iter_errors(doc))
        rules = [] if errors else RULES.get(e["schema"], lambda _: [])(doc)
        if e["valid"]:
            ok = not errors and not rules
        elif "rule" in e:
            ok = not errors and rules == [e["rule"]]
        else:
            ok = bool(errors)
        if not ok:
            failures += 1
            got = errors[0].message if errors else (",".join(rules) or "valid")
            print(f"MISMATCH {e['file']}: expected valid={e['valid']} rule={e.get('rule')}, got {got}")
        if e["schema"] == "item.schema.json" and not errors:
            print(f"gate {e['file']}: {json.dumps(gate(doc))}")
    print(f"{len(manifest['examples']) - failures}/{len(manifest['examples'])} as expected")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
