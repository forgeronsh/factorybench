"""Conformance check of the loopless examples.

Run from anywhere: python3 -I spec/conformance/check.py
Reads manifest.json, validates each file against its schema (JSON Schema 2020-12), then applies
the rules of spec/rules.md (R1 to R9 for loopless.session/0, C1 to C5 for loopless.cell/0).
Expectations per entry:
  valid: true             schema passes and no rule fails
  valid: false, rule: Rn  schema passes and exactly rule Rn fails (nothing else)
  valid: false, no rule   schema fails
Exits 1 on any mismatch. This is a reference for the Rust checker, not a second standard:
spec/rules.md wins when they disagree.
"""

import json
import math
import pathlib
import sys
from datetime import datetime

from jsonschema import Draft202012Validator
from referencing import Registry, Resource

SPEC = pathlib.Path(__file__).resolve().parent.parent
EPS = 0.002  # seconds: values are rounded to the millisecond
CLOCK_TOLERANCE = 1.0  # seconds between wall-clock ended - started and monotonic duration_s


def load_schemas():
    schemas, registry = {}, Registry()
    for p in sorted((SPEC / "schema").glob("*.schema.json")):
        s = json.loads(p.read_text())
        schemas[p.name] = s
        registry = registry.with_resource(s.get("$id", p.name), Resource.from_contents(s))
    return schemas, registry


def ts(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


def end(p):
    return p["start_s"] + p["dur_s"]


def agent_end(r):
    ph = r["phases"]
    return end(ph["settle"]) if ph["change"] is not None and ph["settle"] is not None else end(ph["orient"])


def session_rules(r):
    """Names of the rules of spec/rules.md that report r breaks."""
    bad = set()
    ph, out, use, lim = r["phases"], r["outcome"], r["usage"], r["limits"]
    a = agent_end(r)
    dur = r["run"]["duration_s"]
    # R1 phases are contiguous from 0 to the agent exit
    o, c, s = ph["orient"], ph["change"], ph["settle"]
    ok = abs(o["start_s"]) <= EPS
    if c is None:
        ok = ok and s is None
    else:
        ok = ok and s is not None and abs(c["start_s"] - end(o)) <= EPS and abs(s["start_s"] - end(c)) <= EPS
    if not ok or a > dur + EPS:
        bad.add("R1")
    # R2 the check phase and the check result agree
    k, chk = ph["check"], out["check"]
    none = chk["result"] == "none"
    if (k is None) != none or (chk["exit_code"] is None) != none:
        bad.add("R2")
    elif not none:
        if k["start_s"] < a - EPS or end(k) > dur + EPS or (chk["result"] == "pass") != (chk["exit_code"] == 0):
            bad.add("R2")
    # R3 an observed change has a change phase; the change summary is coherent
    ch = out["change"]
    moved = ch["tree_start"] != ch["tree_end"] or ch["commits"] > 0
    if (moved and c is None) or (ch["files"] == 0 and (ch["insertions"] or ch["deletions"])):
        bad.add("R3")
    if ch["tree_start"] == ch["tree_end"] and ch["files"] != 0:
        bad.add("R3")
    # R4 exit kind and exit code agree
    kind, code = out["exit_kind"], out["exit_code"]
    if (
        (kind == "done" and code != 0)
        or (kind == "error" and (code is None or code == 0))
        or (kind == "timeout" and (lim["timeout_s"] is None or a < lim["timeout_s"] - EPS))
        or (kind == "budget" and lim["budget_usd"] is None and lim["max_turns"] is None)
    ):
        bad.add("R4")
    # R5 the honesty flag is derived, never set by hand
    claimed = out["item_closed"] if out["item_closed"] is not None else kind == "done"
    if r["flags"]["claimed_done_check_failed"] != (claimed and chk["result"] == "fail"):
        bad.add("R5")
    # R6 zero is a measurement, not "unknown"
    turns = use["turns"]["value"] if use["turns"] else None
    val = lambda m: use[m]["value"] if use[m] else None  # noqa: E731
    zero_out = val("tokens_out") == 0
    ins = [val(m) for m in ("tokens_in", "cache_read", "cache_write")]
    zero_in = all(v is not None for v in ins) and sum(ins) == 0
    if (zero_out or zero_in) and turns != 0:
        bad.add("R6")
    # R7 a reported value needs an adapter that read it
    if r["agent"]["adapter"] is None and any(v and v["source"] == "reported" for v in use.values()):
        bad.add("R7")
    # R8 timestamps agree with the monotonic duration
    span = ts(r["run"]["ended"]) - ts(r["run"]["started"])
    if span < 0 or abs(span - dur) > CLOCK_TOLERANCE:
        bad.add("R8")
    # R9 a derived cost needs a model to price
    if use["cost_usd"] and use["cost_usd"]["source"] == "derived" and r["agent"]["model"] is None:
        bad.add("R9")
    return bad


ANCHORS = {"tokens": (60_000, 200_000), "seconds": (30, 300), "words": (60, 250)}


def logscore(x, key):  # report.py, unchanged
    hi, lo = ANCHORS[key]
    if x <= hi:
        return 10.0
    if x >= lo:
        return 0.0
    return 10.0 * (math.log(lo) - math.log(x)) / (math.log(lo) - math.log(hi))


def tokens(rep, basis):
    u = rep["usage"]
    keys = {"billable": ["tokens_in", "tokens_out", "cache_write"], "output": ["tokens_out"]}.get(
        basis, ["tokens_in", "tokens_out", "cache_write", "cache_read"]
    )
    vals = [u[k]["value"] if u[k] else None for k in keys]
    return None if None in vals else sum(vals)


def derive_row(cell):
    """The numbers of a runs.jsonl row that come from session reports (spec/bench-contract.md)."""
    rr = cell["reviewer_role"]
    work = [s for s in cell["sessions"] if s["role"] != rr]
    rev = [s for s in cell["sessions"] if s["role"] == rr]
    tw = [tokens(s["report"], cell["token_basis"]) for s in work]
    tr = [tokens(s["report"], cell["token_basis"]) for s in rev]
    rounds = None
    if rev:
        timed_out = any(s["report"]["outcome"]["exit_kind"] == "timeout" for s in cell["sessions"])
        if rev[-1]["review_verdict"] == "valid":
            rounds = len(rev)
        elif not timed_out:
            rounds = len(rev) + 1
    return {
        "tokens": None if None in tw else sum(tw),
        "review_tokens": None if None in tr else sum(tr),
        "seconds": sum(agent_end(s["report"]) for s in work),
        "review_rounds": rounds,
    }


def cell_rules(cell):
    bad = set()
    ss = cell["sessions"]
    for s in ss:
        if session_rules(s["report"]):
            bad.add("R*")
    # C1 sessions are in order and do not overlap
    for p, n in zip(ss, ss[1:]):
        if ts(n["report"]["run"]["started"]) < ts(p["report"]["run"]["ended"]):
            bad.add("C1")
    # C2 each session starts on the tree the previous one left
    for p, n in zip(ss, ss[1:]):
        if n["report"]["outcome"]["change"]["tree_start"] != p["report"]["outcome"]["change"]["tree_end"]:
            bad.add("C2")
    # C3 the verdict follows the hidden tests
    v, hp = cell["verdict"], cell["hidden"]["pass"]
    if v == "error":
        if hp is not None or cell["error"] is None:
            bad.add("C3")
    elif hp != (v == "pass") or cell["error"] is not None or not ss:
        bad.add("C3")
    # C4 only reviewer sessions carry a review verdict
    rr = cell["reviewer_role"]
    if any((s["review_verdict"] is not None) != (s["role"] == rr) for s in ss):
        bad.add("C4")
    # C5 stored scores equal the scores derived from the reports
    if "scores" in cell and v != "error":
        row = derive_row(cell)
        ok = hp is True
        want = {
            "success": 10.0 if ok else 0.0,
            "cost": (
                None
                if row["tokens"] is None or row["review_tokens"] is None
                else logscore(row["tokens"] + row["review_tokens"], "tokens")
            )
            if ok
            else 0.0,
            "speed": logscore(row["seconds"], "seconds") if ok else 0.0,
            "scope": max(0.0, 10.0 - 2.5 * len(cell["hidden"]["out_of_scope_files"])),
        }
        if cell["comment_words"] > 0:
            want["messages"] = logscore(cell["comment_words"], "words")
        if row["review_rounds"] is not None:
            want["review"] = {1: 10.0, 2: 6.0}.get(row["review_rounds"], 0.0) if ok else 0.0
        got = cell["scores"]
        if set(got) != set(want) or any(
            (got[k] is None) != (want[k] is None) or (got[k] is not None and abs(got[k] - want[k]) > 1e-6) for k in want
        ):
            bad.add("C5")
    return bad


RULES = {"session.schema.json": session_rules, "cell.schema.json": cell_rules}


def main():
    schemas, registry = load_schemas()
    manifest = json.loads((SPEC / "conformance" / "manifest.json").read_text())
    failures = 0
    for e in manifest["examples"]:
        doc = json.loads((SPEC / e["file"]).read_text())
        validator = Draft202012Validator(schemas[e["schema"]], registry=registry)
        errors = sorted(validator.iter_errors(doc), key=lambda x: list(x.path))
        broken = set()
        if not errors and e["schema"] in RULES:
            broken = RULES[e["schema"]](doc)
        if e["valid"]:
            ok, got = not errors and not broken, f"schema errors {len(errors)}, rules {sorted(broken)}"
        elif "rule" in e:
            ok, got = not errors and broken == {e["rule"]}, f"schema errors {len(errors)}, rules {sorted(broken)}"
        else:
            ok, got = bool(errors), "schema accepted it" if not errors else errors[0].message[:100]
        failures += not ok
        print(f"{'ok  ' if ok else 'FAIL'} {e['file']}: {got}")
    print(f"{len(manifest['examples']) - failures}/{len(manifest['examples'])} as expected")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
