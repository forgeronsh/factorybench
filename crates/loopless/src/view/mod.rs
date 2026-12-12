//! `loopless ui`: a local, read-only view of what loopless did on this machine. A full-screen
//! terminal UI with a sidebar, the runs of a home as a board, the items, a few light
//! indicators and a settings page. It reads files and writes only `<home>/ui.toml`.

mod app;
pub mod data;
mod draw;
mod forge;
mod icons;
pub mod kpi;
mod look;
mod theme;

#[cfg(test)]
mod tests;

pub use app::{App, Page};
pub use draw::snapshot;

use theme::Depth;

use std::io::IsTerminal;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Result, bail};
use crossterm::event::{self, Event, KeyEventKind};

/// How the UI starts: where it reads, and what it draws.
pub struct Options {
    pub home: PathBuf,
    /// Folders searched for loose session reports, besides the runs of the home.
    pub reports: Vec<PathBuf>,
}

/// Opens the full-screen UI and runs it until the person leaves.
pub fn run(opts: Options) -> Result<()> {
    if !std::io::stdout().is_terminal() {
        bail!("`loopless ui` needs a terminal (use `loopless runs` in a script, or `--snapshot`)");
    }
    let mut app = App::new(opts.home, opts.reports);
    let mut terminal = ratatui::init();
    let result = (|| -> Result<()> {
        loop {
            app.advance();
            terminal.draw(|frame| draw::draw(frame, &app))?;
            if event::poll(Duration::from_millis(100))?
                && let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
                && app.key(key.code, key.modifiers)
            {
                break;
            }
        }
        Ok(())
    })();
    ratatui::restore();
    result
}

/// One frame as text, for `loopless ui --snapshot`: `size` is `WIDTHxHEIGHT`, `at` the moment
/// of the animation in seconds, `run` a run whose card is open.
pub fn frame(
    home: &std::path::Path,
    reports: &[PathBuf],
    page: &str,
    size: &str,
    ansi: bool,
    at: f64,
    run: Option<String>,
) -> Result<String> {
    let Some((w, h)) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u16>().ok()?, h.parse::<u16>().ok()?)))
    else {
        bail!("not a size: {size} (use WIDTHxHEIGHT, like 120x36)");
    };
    let Some(page) = Page::parse(page) else {
        bail!("unknown page: {page} (home, runs, items, indicators, settings)");
    };
    let depth = if ansi { Depth::Rich } else { Depth::Off };
    let mut app = App::new(home.to_path_buf(), reports.to_vec()).frozen(at, depth);
    app.page = page;
    if let Some(id) = run {
        if app.snapshot.runs.iter().all(|r| r.id != id) {
            bail!("no such run: {id}");
        }
        app.detail = Some(id);
    }
    // The Runs page learns the width it has when it is drawn once: draw twice so the board shows.
    let _ = snapshot(&app, w, h, false);
    Ok(snapshot(&app, w, h, ansi))
}
