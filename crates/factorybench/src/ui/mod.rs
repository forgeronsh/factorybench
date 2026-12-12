//! What a run shows: a full-screen terminal UI, plain log lines, or one JSON event per line.

pub mod json;
pub mod plain;
pub mod tui;

use clap::ValueEnum;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum UiKind {
    /// Full-screen UI when stdout is a terminal, plain lines otherwise.
    Auto,
    Tui,
    Plain,
    /// One JSON event per line on stdout.
    Json,
    /// Nothing but errors and the final report.
    Quiet,
    /// Prints text frames of the full-screen UI (half way, at the end), for documentation.
    Snapshot,
}

pub fn fmt_duration(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}h{:02}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m{:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

pub fn fmt_tokens(t: u64) -> String {
    if t >= 1_000_000 {
        format!("{:.1}M", t as f64 / 1e6)
    } else if t >= 1000 {
        format!("{}k", t / 1000)
    } else {
        t.to_string()
    }
}

/// `hh:mm:ss` of a time in epoch milliseconds, in UTC.
pub fn clock(ms: u64) -> String {
    let s = ms / 1000 % 86400;
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(fmt_duration(5_000), "5s");
        assert_eq!(fmt_duration(125_000), "2m05s");
        assert_eq!(fmt_duration(3_900_000), "1h05m");
        assert_eq!(fmt_tokens(950), "950");
        assert_eq!(fmt_tokens(61_500), "61k");
        assert_eq!(fmt_tokens(2_500_000), "2.5M");
        assert_eq!(clock(3_661_000), "01:01:01");
    }
}
