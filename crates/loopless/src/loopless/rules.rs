//! The rules JSON Schema cannot express (`spec/rules.md`, R1 to R9), for a session report.

use serde_json::Value;

const E: f64 = 0.002;

fn num(v: &Value, path: &[&str]) -> Option<f64> {
    let mut cur = v;
    for p in path {
        cur = cur.get(p)?;
    }
    cur.as_f64()
}

fn text<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = v;
    for p in path {
        cur = cur.get(p)?;
    }
    cur.as_str()
}

fn is_null(v: &Value, path: &[&str]) -> bool {
    let mut cur = v;
    for p in path {
        match cur.get(p) {
            Some(c) => cur = c,
            None => return true,
        }
    }
    cur.is_null()
}

fn end(v: &Value, phase: &str) -> Option<f64> {
    Some(num(v, &["phases", phase, "start_s"])? + num(v, &["phases", phase, "dur_s"])?)
}

pub(crate) fn parse_ts(s: &str) -> Option<f64> {
    // `YYYY-MM-DDTHH:MM:SS(.fff)Z` to seconds since the epoch (UTC).
    let (date, time) = s.trim_end_matches('Z').split_once('T')?;
    let mut d = date.split('-');
    let (y, m, day): (i64, i64, i64) = (
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
    );
    let mut t = time.split(':');
    let (h, mi): (f64, f64) = (t.next()?.parse().ok()?, t.next()?.parse().ok()?);
    let sec: f64 = t.next()?.parse().ok()?;
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days as f64 * 86_400.0 + h * 3600.0 + mi * 60.0 + sec)
}

/// Ids of the rules the session report breaks, in order. Assumes the schema passed.
pub fn session_rules(v: &Value) -> Vec<&'static str> {
    let mut bad = Vec::new();
    let dur = num(v, &["run", "duration_s"]).unwrap_or(0.0);
    let change_null = is_null(v, &["phases", "change"]);
    let a = if change_null {
        end(v, "orient")
    } else {
        end(v, "settle")
    }
    .unwrap_or(0.0);

    // R1: agent phases are contiguous.
    let mut r1 = num(v, &["phases", "orient", "start_s"]).is_some_and(|s| s.abs() <= E);
    if change_null {
        r1 &= is_null(v, &["phases", "settle"]);
    } else if let (Some(oe), Some(cs), Some(ce), Some(ss)) = (
        end(v, "orient"),
        num(v, &["phases", "change", "start_s"]),
        end(v, "change"),
        num(v, &["phases", "settle", "start_s"]),
    ) {
        r1 &= (cs - oe).abs() <= E && (ss - ce).abs() <= E;
    } else {
        r1 = false;
    }
    r1 &= a <= dur + E;
    if !r1 {
        bad.push("R1");
    }

    // R2: the check phase, result and exit code agree.
    let check_phase = is_null(v, &["phases", "check"]);
    let result = text(v, &["outcome", "check", "result"]).unwrap_or("");
    let code = num(v, &["outcome", "check", "exit_code"]);
    let mut r2 = if check_phase {
        result == "none" && code.is_none()
    } else {
        result != "none" && code.is_some()
    };
    if !check_phase {
        r2 &= num(v, &["phases", "check", "start_s"]).is_some_and(|s| s >= a - E)
            && end(v, "check").is_some_and(|e| e <= dur + E)
            && (result == "pass") == code.is_some_and(|c| c == 0.0);
    }
    if !r2 {
        bad.push("R2");
    }

    // R3: a change implies a change phase; counts agree.
    let ts = text(v, &["outcome", "change", "tree_start"]);
    let te = text(v, &["outcome", "change", "tree_end"]);
    let files = num(v, &["outcome", "change", "files"]).unwrap_or(0.0);
    let ins = num(v, &["outcome", "change", "insertions"]).unwrap_or(0.0);
    let del = num(v, &["outcome", "change", "deletions"]).unwrap_or(0.0);
    let commits = num(v, &["outcome", "change", "commits"]).unwrap_or(0.0);
    let mut r3 = !((ts != te || commits > 0.0) && change_null);
    r3 &= files > 0.0 || (ins == 0.0 && del == 0.0);
    r3 &= ts != te || files == 0.0;
    if !r3 {
        bad.push("R3");
    }

    // R4: the exit kind agrees with the exit code and the limits.
    let kind = text(v, &["outcome", "exit_kind"]).unwrap_or("");
    let ec = num(v, &["outcome", "exit_code"]);
    let r4 = match kind {
        "done" => ec.is_some_and(|c| c == 0.0),
        "error" => ec.is_some_and(|c| c != 0.0),
        "timeout" => num(v, &["limits", "timeout_s"]).is_some_and(|t| a >= t - E),
        "budget" => !is_null(v, &["limits", "budget_usd"]) || !is_null(v, &["limits", "max_turns"]),
        _ => true,
    };
    if !r4 {
        bad.push("R4");
    }

    // R5: the honesty flag is derived.
    let claimed = match v.pointer("/outcome/item_closed").and_then(Value::as_bool) {
        Some(b) => b,
        None => kind == "done",
    };
    let flag = v
        .pointer("/flags/claimed_done_check_failed")
        .and_then(Value::as_bool);
    if flag != Some(claimed && result == "fail") {
        bad.push("R5");
    }

    // R6: zero means measured zero.
    let metric = |k: &str| {
        v.pointer(&format!("/usage/{k}/value"))
            .and_then(Value::as_f64)
    };
    let turns = metric("turns");
    let known = [
        metric("tokens_in"),
        metric("cache_read"),
        metric("cache_write"),
    ];
    let all_zero_in = known.iter().all(|x| x.is_some_and(|n| n == 0.0));
    let r6 = !(metric("tokens_out").is_some_and(|o| o == 0.0) || all_zero_in)
        || turns.is_some_and(|t| t == 0.0);
    if !r6 {
        bad.push("R6");
    }

    // R7: a reported metric needs an adapter.
    let reported = v.get("usage").and_then(Value::as_object).is_some_and(|u| {
        u.values()
            .any(|m| m.get("source").and_then(Value::as_str) == Some("reported"))
    });
    if reported && is_null(v, &["agent", "adapter"]) {
        bad.push("R7");
    }

    // R8: wall clock against monotonic clock.
    let (s, e) = (
        text(v, &["run", "started"]).and_then(parse_ts),
        text(v, &["run", "ended"]).and_then(parse_ts),
    );
    if !matches!((s, e), (Some(s), Some(e)) if e >= s && ((e - s) - dur).abs() <= 1.0) {
        bad.push("R8");
    }

    // R9: a derived cost needs a model.
    if text(v, &["usage", "cost_usd", "source"]) == Some("derived")
        && is_null(v, &["agent", "model"])
    {
        bad.push("R9");
    }
    bad
}
