//! Plain log lines, one per event that matters, and a progress line from time to time. For a
//! CI log, a pipe, a terminal that cannot draw.

use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedReceiver;

use crate::events::{Event, RunView, Status};
use crate::store::now_ms;
use crate::ui::{clock, fmt_duration, fmt_tokens};

pub async fn run(mut rx: UnboundedReceiver<Event>, verbose: bool, parallel: usize) {
    let mut view = RunView::default();
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_secs(15));
    tick.tick().await;
    loop {
        tokio::select! {
            e = rx.recv() => {
                let Some(e) = e else { break };
                view.now_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                view.apply(&e);
                if let Some(line) = describe(&view, &e, verbose) {
                    println!("{} {line}", clock(now_ms()));
                }
            }
            _ = tick.tick() => {
                view.now_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                println!("{} {}", clock(now_ms()), progress_line(&view, parallel));
            }
        }
    }
}

pub fn progress_line(v: &RunView, parallel: usize) -> String {
    let eta = v.eta_ms(parallel).map_or("?".to_owned(), fmt_duration);
    format!(
        "progress {}/{} done, {} running, {} pass, {} fail, {} error, ${:.2}, {} tokens, ETA {eta}",
        v.done(),
        v.cells.len(),
        v.running(),
        v.count(|s| s == Status::Pass),
        v.count(|s| s == Status::Fail),
        v.count(|s| s == Status::Error),
        v.total_cost(),
        fmt_tokens(v.total_tokens()),
    )
}

fn describe(v: &RunView, e: &Event, verbose: bool) -> Option<String> {
    Some(match e {
        Event::RunStarted {
            name,
            agent,
            cells,
            cached,
            ..
        } => format!(
            "run {name}: {} cells ({} already done), agent {agent}",
            cells.len(),
            cached.len()
        ),
        Event::CellStarted { id } => format!("START  {id}"),
        Event::Stage {
            id,
            role,
            round,
            model,
        } => format!("stage  {id} {role} round {round} on {model}"),
        Event::Log { id, line } if verbose => format!("log    {id}: {line}"),
        Event::Log { .. } | Event::Progress { .. } => return None,
        Event::Retry { id, attempt, error } => format!("RETRY  {id} (attempt {attempt}): {error}"),
        Event::CellFinished { id, result } => {
            let tag = match result.verdict {
                crate::store::Verdict::Pass => "PASS ",
                crate::store::Verdict::Fail => "FAIL ",
                crate::store::Verdict::Error => "ERROR",
            };
            let extra = result
                .error
                .as_ref()
                .map_or_else(String::new, |e| format!(" {}", crate::text::clip(e, 120)));
            let t = result
                .row
                .as_ref()
                .map_or(0, |r| (r.tokens + r.review_tokens) as u64);
            format!(
                "{tag}  {id}{} {} tokens, ${:.3}, {}{extra} [{}/{}]",
                if result.timed_out { " (timeout)" } else { "" },
                fmt_tokens(t),
                result.cost_usd,
                fmt_duration((result.wall_seconds * 1000.0) as u64),
                v.done(),
                v.cells.len()
            )
        }
        Event::CellStopped { id } => format!("STOP   {id} (no result, it runs again on resume)"),
        Event::Note { text } => format!("note   {text}"),
        Event::Paused { paused } => {
            format!("note   {}", if *paused { "paused" } else { "resumed" })
        }
        Event::RunFinished {
            cancelled,
            budget_stop,
        } => format!(
            "run finished{}{}",
            if *cancelled { ", cancelled" } else { "" },
            if *budget_stop { ", budget reached" } else { "" }
        ),
    })
}
