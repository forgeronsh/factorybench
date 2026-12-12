#!/usr/bin/env python3
"""Model-choice score: which model for which kind of task, from measured runs.

Input: a JSONL file, one run per line:
  {"model": "sonnet", "type": "typescript", "task": "ts-01", "pass": true, "tokens": 82000, "seconds": 120}
Optional: --prices prices.json  {"sonnet": {"usd_per_mtok": 6.0}}  (blended USD per million tokens;
without it the cost is in tokens, the unit the harness measures).

Per (model, type), see docs/model-score.md for the reasoning:
  p            pass rate, with its Wilson 95% interval
  stability    pass^k over tasks (every one of the k runs of a task passes), k = runs per task
  cost/success mean cost of a run divided by p (a cheap failure is not a saving)
  sec/success  mean wall time divided by p
  score 0-10   40 * p + 20 * stability + 25 * cost + 15 * speed (cost and speed on log scales)
  pareto       no other model is both cheaper per success and at least as often right
Usage: modelscore.py runs.jsonl [--prices prices.json] [--md out.md]
"""
import json, math, sys, collections, statistics as st

COST_ANCHORS = (60_000, 400_000)   # tokens per success: 10 points at or below, 0 at or above
TIME_ANCHORS = (30, 600)           # seconds per success
W = {"success": 40, "stability": 20, "cost": 25, "speed": 15}

def wilson(k, n, z=1.96):
    if n == 0: return (float("nan"),) * 2
    p = k / n; d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return max(0.0, c - h), min(1.0, c + h)

def logscore(x, hi, lo):
    if x != x or x == float("inf"): return 0.0
    if x <= hi: return 10.0
    if x >= lo: return 0.0
    return 10.0 * (math.log(lo) - math.log(x)) / (math.log(lo) - math.log(hi))

def load(path):
    return [json.loads(l) for l in open(path) if l.strip()]

def cells(rows, prices):
    g = collections.defaultdict(list)
    for r in rows: g[(r["model"], r.get("type", "all"))].append(r)
    out = []
    for (m, ty), rs in sorted(g.items()):
        n = len(rs); k = sum(1 for r in rs if r["pass"]); p = k / n
        lo, hi = wilson(k, n)
        bytask = collections.defaultdict(list)
        for r in rs: bytask[r.get("task", "?")].append(bool(r["pass"]))
        stab = st.mean(1.0 if all(v) else 0.0 for v in bytask.values())
        per_mtok = prices.get(m, {}).get("usd_per_mtok")
        cost_run = st.mean(r["tokens"] for r in rs)
        unit = cost_run * per_mtok / 1e6 if per_mtok else cost_run
        cps = unit / p if p else float("inf")
        tps = st.mean(r.get("seconds", 0) for r in rs) / p if p else float("inf")
        tok_ps = cost_run / p if p else float("inf")
        score = (W["success"] * p + W["stability"] * stab
                 + W["cost"] * logscore(tok_ps, *COST_ANCHORS) / 10
                 + W["speed"] * logscore(tps, *TIME_ANCHORS) / 10) / 10
        out.append(dict(model=m, type=ty, n=n, p=p, lo=lo, hi=hi, stability=stab, cost_per_success=cps,
                        sec_per_success=tps, score=score, unit="USD" if per_mtok else "tokens"))
    for ty in {c["type"] for c in out}:
        grp = [c for c in out if c["type"] == ty]
        for c in grp:
            c["pareto"] = not any(o is not c and o["cost_per_success"] <= c["cost_per_success"] and o["p"] >= c["p"]
                                  and (o["cost_per_success"] < c["cost_per_success"] or o["p"] > c["p"]) for o in grp)
            c["quality_per_price"] = c["p"] / c["cost_per_success"] * 1e5 if c["cost_per_success"] else float("nan")
    return out

def render(cs):
    lines = ["| type | model | n | pass (95% interval) | stability | cost per success | sec per success | score | pareto |",
             "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"]
    for c in sorted(cs, key=lambda c: (c["type"], -c["score"])):
        lines.append(f"| {c['type']} | {c['model']} | {c['n']} | {c['p']:.2f} ({c['lo']:.2f} to {c['hi']:.2f}) | {c['stability']:.2f} "
                     f"| {c['cost_per_success']:.4g} {c['unit']} | {c['sec_per_success']:.0f} | {c['score']:.1f} | {'yes' if c['pareto'] else 'no'} |")
    return "\n".join(lines)

def main(a):
    if not a: print(__doc__); return
    prices = json.load(open(a[a.index("--prices") + 1])) if "--prices" in a else {}
    t = render(cells(load(a[0]), prices)); print(t)
    if "--md" in a: open(a[a.index("--md") + 1], "w").write(t + "\n")

if __name__ == "__main__":
    main(sys.argv[1:])
