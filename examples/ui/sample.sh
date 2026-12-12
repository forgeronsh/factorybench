#!/usr/bin/env sh
# Makes a home full of made-up runs, so `loopless ui` has something to show before you have
# run anything: two agents, ten items, about thirty runs over two weeks, two of them live.
# The reports are fabricated (spec/examples/valid/session-pass.json, varied): they prove
# nothing about any agent. The live runs are `sleep` processes that end by themselves.
# usage: examples/ui/sample.sh [HOME_DIR]     default /tmp/loopless-ui-sample
set -eu
command -v python3 > /dev/null || { echo "sample: python3 is required" >&2; exit 1; }
here="$(cd "$(dirname "$0")/../.." && pwd)"
home="${1:-/tmp/loopless-ui-sample}"
python3 - "$here" "$home" <<'P'
import json, os, random, subprocess, sys, time
here, home = sys.argv[1], sys.argv[2]
rnd = random.Random(7)
base = json.load(open(here + "/spec/examples/valid/session-pass.json"))
os.makedirs(home + "/items", exist_ok=True)
titles = [
    "Parse durations with a unit suffix", "Strip a base only on a path boundary",
    "Resolve UNC paths on Windows", "Keep fractional counts in a lazy pipeline",
    "Run sync watchers in creation order", "Read bare negations in gitignore",
    "Honour inline smart-case flags", "Print cache progress on stderr",
    "Invert max-count with context lines", "Reject unprintable input in a pattern",
]
for i, t in enumerate(titles, 1):
    ready = i != 7
    item = {"schema": "loopless.item/0", "id": f"FB-{100 + i}", "title": t,
            "intention": "A made-up item for the UI sample: " + t.lower() + ", with a test that proves it.",
            "acceptance": ([{"id": "A1", "text": t, "proof": {"command": "make test"}}] if ready else [])}
    json.dump(item, open(f"{home}/items/FB-{100 + i}.json", "w"), indent=2)
now = int(time.time())
models = ["claude-sonnet-5-5", "claude-sonnet-5-5", "claude-opus-5-5"]
conclusions = {
    "done": "Fixed the boundary check and added the regression test. The check passes.",
    "unproven": "Done, all green.",
    "blocked": "The item does not say which platform the path comes from; I need that to choose the rule.",
    "failed": "",
}
plan = []
for n in range(30):
    day = rnd.choice([0, 0, 0, 1, 1, 2, 3, 3, 4, 5, 6, 8, 9, 11, 13])
    at = now - day * 86400 - rnd.randint(600, 40000)
    agent = "coder" if n % 4 else "reviewer"
    state = rnd.choices(["done", "unproven", "blocked", "failed"], [70, 10, 8, 12])[0]
    plan.append((at, agent, state, 100 + 1 + n % 10))
plan.sort()
for k, (at, agent, state, num) in enumerate(plan, 1):
    rid = f"FB-{num}.{agent}.{k}"
    d = f"{home}/runs/{rid}"
    os.makedirs(d, exist_ok=True)
    r = json.loads(json.dumps(base))
    dur = round(rnd.uniform(40, 380), 1)
    r["run"].update(id=rid, duration_s=dur)
    r["item"].update(id=f"FB-{num}", title=titles[num - 101])
    r["agent"].update(name=agent, model=models[k % 3])
    ph = r["phases"]
    cuts = [0.12, 0.62, 0.7, 1.0]
    t0 = 0.0
    for name, cut in zip(["orient", "change", "settle", "check"], cuts):
        ph[name].update(start_s=round(t0, 1), dur_s=round(dur * cut - t0, 1)); t0 = dur * cut
    out = r["outcome"]
    out["exit_kind"] = "done" if state in ("done", "unproven") else "error"
    out["check"]["result"] = {"done": "pass", "unproven": "fail"}.get(state, "none")
    out["conclusion"] = {"text": conclusions[state]}
    out["change"].update(files=rnd.randint(1, 6), insertions=rnd.randint(4, 120), deletions=rnd.randint(0, 40))
    u = r["usage"]
    u["tokens_in"]["value"] = rnd.randint(200, 900)
    u["tokens_out"]["value"] = rnd.randint(3000, 22000)
    u["cost_usd"]["value"] = round(rnd.uniform(0.12, 1.1), 4)
    r["flags"]["claimed_done_check_failed"] = state == "unproven"
    json.dump(r, open(d + "/report.json", "w"), indent=1)
    st = {"run": rid, "item": "", "item_id": f"FB-{num}", "agent": agent, "pid": 0, "started": at, "after": None, "plugins": []}
    json.dump(st, open(d + "/state.json", "w"))
    open(d + "/events.jsonl", "w").write(json.dumps({"schema": "loopless.event/0", "kind": "work." + state, "t": dur}) + "\n")
for j, (num, agent, ago) in enumerate([(104, "coder", 95), (108, "coder", 400)], 1):
    rid = f"FB-{num}.{agent}.live{j}"
    d = f"{home}/runs/{rid}"
    os.makedirs(d, exist_ok=True)
    pid = subprocess.Popen(["sleep", "1800"], start_new_session=True).pid
    json.dump({"run": rid, "item": "", "item_id": f"FB-{num}", "agent": agent, "pid": pid,
               "started": now - ago, "after": None, "plugins": []}, open(d + "/state.json", "w"))
print(home)
P
