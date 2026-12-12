//! The light indicators: what the runs say about themselves, nothing more. Pure functions of
//! the runs and a clock, so they are tested without a terminal.

use std::collections::BTreeMap;

use super::data::{Run, State};

/// Seconds in a day.
const DAY: u64 = 86_400;

#[derive(Debug, Clone, PartialEq)]
pub struct Totals {
    pub runs: usize,
    pub ended: usize,
    pub done: usize,
    /// Said done, the check disagreed.
    pub unproven: usize,
    /// Share of ended runs that are done, 0 to 1.
    pub pass_rate: Option<f64>,
    pub median_duration_s: Option<f64>,
    pub median_cost_usd: Option<f64>,
    pub median_tokens: Option<f64>,
    pub total_cost_usd: f64,
    /// Total cost over the runs that passed: what a passing run costs, failures included.
    pub cost_per_pass_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentRow {
    pub agent: String,
    pub runs: usize,
    pub pass_rate: Option<f64>,
    pub median_duration_s: Option<f64>,
    pub median_cost_usd: Option<f64>,
}

/// One day of the trend, `days_ago` 0 being today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub days_ago: u64,
    pub ended: usize,
    pub done: usize,
}

/// The middle value of `values`, or the mean of the two in the middle. `None` when empty.
pub fn median(values: &[f64]) -> Option<f64> {
    let mut v: Vec<f64> = values.iter().copied().filter(|x| x.is_finite()).collect();
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    if v.is_empty() {
        None
    } else if v.len() % 2 == 1 {
        v.get(mid).copied()
    } else {
        Some((v.get(mid.checked_sub(1)?)? + v.get(mid)?) / 2.0)
    }
}

fn rate(done: usize, ended: usize) -> Option<f64> {
    (ended > 0).then(|| done as f64 / ended as f64)
}

pub fn totals(runs: &[Run]) -> Totals {
    let ended: Vec<&Run> = runs.iter().filter(|r| r.state.ended()).collect();
    let done = ended.iter().filter(|r| r.state == State::Done).count();
    let total_cost: f64 = runs.iter().filter_map(|r| r.cost_usd).sum();
    let durations: Vec<f64> = ended.iter().map(|r| r.elapsed_s).collect();
    let costs: Vec<f64> = runs.iter().filter_map(|r| r.cost_usd).collect();
    let tokens: Vec<f64> = runs
        .iter()
        .filter_map(|r| r.tokens)
        .map(|t| t as f64)
        .collect();
    Totals {
        runs: runs.len(),
        ended: ended.len(),
        done,
        unproven: ended.iter().filter(|r| r.state == State::Unproven).count(),
        pass_rate: rate(done, ended.len()),
        median_duration_s: median(&durations),
        median_cost_usd: median(&costs),
        median_tokens: median(&tokens),
        total_cost_usd: total_cost,
        cost_per_pass_usd: (done > 0 && !costs.is_empty()).then(|| total_cost / done as f64),
    }
}

/// One row per agent name, the busiest first.
pub fn by_agent(runs: &[Run]) -> Vec<AgentRow> {
    let mut groups: BTreeMap<&str, Vec<&Run>> = BTreeMap::new();
    for run in runs {
        groups.entry(run.agent.as_str()).or_default().push(run);
    }
    let mut rows: Vec<AgentRow> = groups
        .into_iter()
        .map(|(agent, rs)| {
            let ended: Vec<&&Run> = rs.iter().filter(|r| r.state.ended()).collect();
            let done = ended.iter().filter(|r| r.state == State::Done).count();
            let durations: Vec<f64> = ended.iter().map(|r| r.elapsed_s).collect();
            let costs: Vec<f64> = rs.iter().filter_map(|r| r.cost_usd).collect();
            AgentRow {
                agent: agent.to_owned(),
                runs: rs.len(),
                pass_rate: rate(done, ended.len()),
                median_duration_s: median(&durations),
                median_cost_usd: median(&costs),
            }
        })
        .collect();
    rows.sort_by(|a, b| b.runs.cmp(&a.runs).then_with(|| a.agent.cmp(&b.agent)));
    rows
}

/// The last `days` days, oldest first, counting the runs that started each day (UTC).
pub fn trend(runs: &[Run], now: u64, days: u64) -> Vec<Day> {
    let today = now / DAY;
    (0..days)
        .rev()
        .map(|ago| {
            let on_day = |r: &&Run| r.started.is_some_and(|t| t / DAY + ago == today);
            let ended = runs
                .iter()
                .filter(on_day)
                .filter(|r| r.state.ended())
                .count();
            let done = runs
                .iter()
                .filter(on_day)
                .filter(|r| r.state == State::Done)
                .count();
            Day {
                days_ago: ago,
                ended,
                done,
            }
        })
        .collect()
}

/// Eight levels of a bar, for a sparkline.
const LEVELS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// A sparkline of `values`, the tallest filling the row; a zero is a dot, so a gap shows.
pub fn spark(values: &[usize], ascii: bool) -> String {
    let top = values.iter().copied().max().unwrap_or(0);
    values
        .iter()
        .map(|&v| {
            if v == 0 || top == 0 {
                if ascii { '.' } else { '·' }
            } else if ascii {
                '#'
            } else {
                let at = (v * LEVELS.len()).div_ceil(top).clamp(1, LEVELS.len()) - 1;
                LEVELS.get(at).copied().unwrap_or('█')
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::data::State;

    fn run(id: &str, agent: &str, state: State, started: u64, secs: f64, cost: Option<f64>) -> Run {
        Run {
            id: id.into(),
            item: "i".into(),
            title: None,
            agent: agent.into(),
            model: None,
            state,
            started: Some(started),
            elapsed_s: secs,
            check: None,
            tokens: Some(1000),
            cost_usd: cost,
            change: None,
            conclusion: String::new(),
            phases: vec![],
            warnings: vec![],
            dir: None,
        }
    }

    #[test]
    fn median_of_odd_even_and_empty() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[f64::NAN, 5.0]), Some(5.0));
    }

    #[test]
    fn totals_count_only_ended_runs_in_the_rate() {
        let runs = vec![
            run("a", "x", State::Done, 0, 10.0, Some(0.2)),
            run("b", "x", State::Unproven, 0, 30.0, Some(0.4)),
            run("c", "x", State::Running, 0, 5.0, None),
        ];
        let t = totals(&runs);
        assert_eq!((t.runs, t.ended, t.done, t.unproven), (3, 2, 1, 1));
        assert_eq!(t.pass_rate, Some(0.5));
        assert_eq!(t.median_duration_s, Some(20.0));
        assert!((t.total_cost_usd - 0.6).abs() < 1e-9);
        assert!((t.cost_per_pass_usd.unwrap_or(0.0) - 0.6).abs() < 1e-9);
    }

    #[test]
    fn no_runs_means_no_numbers() {
        let t = totals(&[]);
        assert_eq!(
            (t.pass_rate, t.median_cost_usd, t.cost_per_pass_usd),
            (None, None, None)
        );
    }

    #[test]
    fn agents_are_grouped_and_ordered_by_runs() {
        let runs = vec![
            run("a", "coder", State::Done, 0, 10.0, None),
            run("b", "reviewer", State::Failed, 0, 10.0, None),
            run("c", "coder", State::Failed, 0, 10.0, None),
        ];
        let rows = by_agent(&runs);
        assert_eq!(rows.first().map(|r| r.agent.as_str()), Some("coder"));
        assert_eq!(rows.first().and_then(|r| r.pass_rate), Some(0.5));
    }

    #[test]
    fn trend_buckets_by_day() {
        let now = 10 * DAY + 5;
        let runs = vec![
            run("a", "x", State::Done, 10 * DAY + 1, 1.0, None),
            run("b", "x", State::Failed, 9 * DAY + 1, 1.0, None),
            run("c", "x", State::Done, 9 * DAY + 2, 1.0, None),
        ];
        let days = trend(&runs, now, 3);
        assert_eq!(
            days.iter().map(|d| d.ended).collect::<Vec<_>>(),
            vec![0, 2, 1]
        );
        assert_eq!(
            days.iter().map(|d| d.done).collect::<Vec<_>>(),
            vec![0, 1, 1]
        );
    }

    #[test]
    fn spark_shows_gaps_and_scales_to_the_tallest() {
        assert_eq!(spark(&[0, 1, 8], false), "·▁█");
        assert_eq!(spark(&[0, 2], true), ".#");
        assert_eq!(spark(&[], false), "");
    }
}
