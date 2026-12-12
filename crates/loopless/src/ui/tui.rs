//! The full-screen terminal UI.
//!
//! Layout, from what works in the tools it takes after: a header with the progress bar, the
//! counts, the ETA and the cost (cargo-nextest, hyperfine); a live table of cells that can be
//! filtered and sorted, selection kept by cell and not by row (k9s, lazygit); the log of the
//! selected cell below or beside it, following its tail (k9s logs); a second tab with the live
//! scores (Inspect's viewer, Terminal-Bench's dashboard); one line of keys at the bottom and a
//! help overlay (lazygit, btop).
//!
//! Everything is drawn from a `RunView` by `draw`, which a test renders on a fake terminal.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::{self, Event as Key, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, Cell as TCell, Clear, Gauge, Paragraph, Row, Table, TableState, Wrap,
};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

use crate::engine::Control;
use crate::events::{CellView, Event, RunView, Status};
use crate::report;
use crate::store::Verdict;
use crate::ui::{fmt_duration, fmt_tokens};

const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Active,
    Problems,
    Done,
    Queued,
}

impl Filter {
    fn next(self) -> Self {
        match self {
            Filter::All => Filter::Active,
            Filter::Active => Filter::Problems,
            Filter::Problems => Filter::Done,
            Filter::Done => Filter::Queued,
            Filter::Queued => Filter::All,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::Active => "running",
            Filter::Problems => "fail+error",
            Filter::Done => "done",
            Filter::Queued => "queued",
        }
    }

    fn keep(self, s: Status) -> bool {
        match self {
            Filter::All => true,
            Filter::Active => s.is_active(),
            Filter::Problems => matches!(s, Status::Fail | Status::Error),
            Filter::Done => s.is_done(),
            Filter::Queued => s == Status::Queued,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Status,
    Matrix,
    Time,
    Cost,
}

impl Sort {
    fn next(self) -> Self {
        match self {
            Sort::Status => Sort::Matrix,
            Sort::Matrix => Sort::Time,
            Sort::Time => Sort::Cost,
            Sort::Cost => Sort::Status,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Sort::Status => "status",
            Sort::Matrix => "matrix",
            Sort::Time => "time",
            Sort::Cost => "cost",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Cells,
    Results,
}

pub struct App {
    pub view: RunView,
    pub selected: Option<String>,
    pub filter: Filter,
    pub sort: Sort,
    pub tab: Tab,
    pub help: bool,
    pub log_full: bool,
    /// Lines scrolled up from the tail of the log; 0 follows it.
    pub log_back: usize,
    pub tick: usize,
    pub parallel: usize,
    pub cancel_presses: u8,
}

impl App {
    pub fn new(parallel: usize) -> Self {
        Self {
            view: RunView::default(),
            selected: None,
            filter: Filter::All,
            sort: Sort::Status,
            tab: Tab::Cells,
            help: false,
            log_full: false,
            log_back: 0,
            tick: 0,
            parallel,
            cancel_presses: 0,
        }
    }

    /// Indices of the cells shown, in the order shown.
    pub fn visible(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.view.cells.len())
            .filter(|i| {
                self.view
                    .cells
                    .get(*i)
                    .is_some_and(|c| self.filter.keep(c.status))
            })
            .collect();
        let cells = &self.view.cells;
        let rank = |s: Status| match s {
            Status::Running | Status::Scoring | Status::Preparing => 0,
            Status::Error | Status::Fail => 1,
            Status::Queued => 2,
            Status::Stopped => 3,
            Status::Pass => 4,
        };
        let now = self.view.now_ms;
        match self.sort {
            Sort::Matrix => {}
            Sort::Status => v.sort_by_key(|i| cells.get(*i).map_or(9, |c| rank(c.status))),
            Sort::Time => {
                v.sort_by_key(|i| std::cmp::Reverse(cells.get(*i).map_or(0, |c| c.elapsed_ms(now))))
            }
            Sort::Cost => v.sort_by(|a, b| {
                let f = |i: &usize| cells.get(*i).map_or(0.0, |c| c.cost_usd);
                f(b).total_cmp(&f(a))
            }),
        }
        v
    }

    fn selected_pos(&self, vis: &[usize]) -> Option<usize> {
        let id = self.selected.as_ref()?;
        vis.iter()
            .position(|i| self.view.cells.get(*i).is_some_and(|c| &c.id == id))
    }

    fn selected_cell(&self) -> Option<&CellView> {
        let id = self.selected.as_ref()?;
        self.view
            .index
            .get(id)
            .and_then(|i| self.view.cells.get(*i))
    }

    fn move_by(&mut self, delta: isize) {
        let vis = self.visible();
        if vis.is_empty() {
            return;
        }
        let pos = self
            .selected_pos(&vis)
            .map_or(0, |p| p as isize + delta)
            .clamp(0, vis.len() as isize - 1) as usize;
        self.selected = vis
            .get(pos)
            .and_then(|i| self.view.cells.get(*i))
            .map(|c| c.id.clone());
        self.log_back = 0;
    }

    /// Returns true when the UI should end.
    pub fn key(
        &mut self,
        code: KeyCode,
        mods: KeyModifiers,
        cancel: &CancellationToken,
        control: &Control,
    ) -> bool {
        if self.help {
            self.help = false;
            return false;
        }
        let ctrl_c = code == KeyCode::Char('c') && mods.contains(KeyModifiers::CONTROL);
        match code {
            KeyCode::Char('q') | KeyCode::Esc if !self.log_full || code == KeyCode::Char('q') => {
                return self.quit(cancel);
            }
            _ if ctrl_c => return self.quit(cancel),
            KeyCode::Esc => self.log_full = false,
            KeyCode::Char('?') | KeyCode::F(1) => self.help = true,
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::PageDown => self.move_by(10),
            KeyCode::PageUp => self.move_by(-10),
            KeyCode::Home | KeyCode::Char('g') => self.move_by(-100_000),
            KeyCode::End | KeyCode::Char('G') => self.move_by(100_000),
            KeyCode::Char('f') => self.filter = self.filter.next(),
            KeyCode::Char('s') => self.sort = self.sort.next(),
            KeyCode::Tab | KeyCode::Char('r') => {
                self.tab = if self.tab == Tab::Cells {
                    Tab::Results
                } else {
                    Tab::Cells
                }
            }
            KeyCode::Char('1') => self.tab = Tab::Cells,
            KeyCode::Char('2') => self.tab = Tab::Results,
            KeyCode::Enter | KeyCode::Char('l') => self.log_full = !self.log_full,
            KeyCode::Char('[') => self.log_back = self.log_back.saturating_add(5),
            KeyCode::Char(']') => self.log_back = self.log_back.saturating_sub(5),
            KeyCode::Char('p') => {
                let paused = !control.paused.load(Ordering::SeqCst);
                control.set_paused(paused);
                self.view.paused = paused;
            }
            _ => {}
        }
        false
    }

    fn quit(&mut self, cancel: &CancellationToken) -> bool {
        if self.view.finished {
            return true;
        }
        self.cancel_presses += 1;
        if self.cancel_presses == 1 {
            cancel.cancel();
            self.view.cancelling = true;
            false
        } else {
            true
        }
    }
}

fn status_style(s: Status) -> (Style, &'static str) {
    match s {
        Status::Queued => (Style::new().fg(Color::DarkGray), "·"),
        Status::Preparing | Status::Running | Status::Scoring => {
            (Style::new().fg(Color::Yellow), "●")
        }
        Status::Pass => (Style::new().fg(Color::Green), "✓"),
        Status::Fail => (Style::new().fg(Color::Red), "✗"),
        Status::Error => (Style::new().fg(Color::Magenta), "!"),
        Status::Stopped => (Style::new().fg(Color::DarkGray), "■"),
    }
}

fn counts_line(v: &RunView) -> Line<'static> {
    let n = |f: fn(Status) -> bool| v.count(f);
    Line::from(vec![
        Span::styled(
            format!(" ● {} running ", v.running()),
            Style::new().fg(Color::Yellow),
        ),
        Span::styled(
            format!(" ✓ {} pass ", n(|s| s == Status::Pass)),
            Style::new().fg(Color::Green),
        ),
        Span::styled(
            format!(" ✗ {} fail ", n(|s| s == Status::Fail)),
            Style::new().fg(Color::Red),
        ),
        Span::styled(
            format!(" ! {} error ", n(|s| s == Status::Error)),
            Style::new().fg(Color::Magenta),
        ),
        Span::styled(
            format!(" · {} queued ", n(|s| s == Status::Queued)),
            Style::new().fg(Color::DarkGray),
        ),
    ])
}

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(5),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .areas(area);
    draw_header(f, app, header);
    match app.tab {
        Tab::Cells => draw_cells(f, app, body),
        Tab::Results => draw_results(f, app, body),
    }
    draw_footer(f, app, footer);
    if app.help {
        draw_help(f, area);
    }
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let v = &app.view;
    let state = if v.finished {
        if v.budget_stop {
            " BUDGET "
        } else if v.cancelling {
            " CANCELLED "
        } else {
            " FINISHED "
        }
    } else if v.cancelling {
        " CANCELLING "
    } else if v.paused {
        " PAUSED "
    } else {
        " RUNNING "
    };
    let title = Line::from(vec![
        Span::styled(" loopless ", Style::new().bold().reversed()),
        Span::raw(format!(" {} · {} agent · {}", v.name, v.agent, v.out)),
        Span::styled(
            state,
            Style::new().bold().fg(if v.finished {
                Color::Cyan
            } else {
                Color::Yellow
            }),
        ),
    ]);
    let block = Block::bordered().title(title);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [bar, counts, stats] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    let (done, total) = (v.done(), v.cells.len().max(1));
    let ratio = (done as f64 / total as f64).clamp(0.0, 1.0);
    f.render_widget(
        Gauge::default()
            .ratio(ratio)
            .label(format!("{done}/{total}  {:.0}%", ratio * 100.0))
            .gauge_style(Style::new().fg(Color::Green).bg(Color::DarkGray)),
        bar,
    );
    f.render_widget(Paragraph::new(counts_line(v)), counts);
    let eta = if v.finished {
        "done".to_owned()
    } else {
        v.eta_ms(app.parallel)
            .map_or("estimating".to_owned(), fmt_duration)
    };
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::raw(format!(" elapsed {}  ", fmt_duration(v.now_ms))),
            Span::styled(format!("ETA {eta}  "), Style::new().bold()),
            Span::raw(format!("tokens {}  ", fmt_tokens(v.total_tokens()))),
            Span::styled(
                format!("cost ${:.2}", v.total_cost()),
                Style::new().bold().fg(Color::Cyan),
            ),
            Span::raw(format!("  parallel {}", app.parallel)),
        ])),
        stats,
    );
}

fn draw_cells(f: &mut Frame, app: &App, area: Rect) {
    let vertical = area.width < 150;
    let [table_area, log_area] = if app.log_full {
        [Rect::new(area.x, area.y, area.width, 0), area]
    } else if vertical {
        Layout::vertical([Constraint::Percentage(58), Constraint::Percentage(42)]).areas(area)
    } else {
        Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(area)
    };
    if table_area.height > 0 {
        draw_table(f, app, table_area);
    }
    draw_log(f, app, log_area);
}

fn draw_table(f: &mut Frame, app: &App, area: Rect) {
    let vis = app.visible();
    let now = app.view.now_ms;
    let header = Row::new([
        "", "task", "method", "model", "run", "stage", "time", "tokens", "$", "tools",
    ])
    .style(Style::new().bold().fg(Color::Gray))
    .bottom_margin(0);
    let rows: Vec<Row> = vis
        .iter()
        .filter_map(|i| app.view.cells.get(*i))
        .map(|c| {
            let (style, glyph) = status_style(c.status);
            let glyph = if c.status.is_active() {
                SPINNER
                    .get(app.tick % SPINNER.len())
                    .copied()
                    .unwrap_or("●")
            } else {
                glyph
            };
            let time = if c.started_at_ms.is_some() && !c.cached {
                fmt_duration(c.elapsed_ms(now))
            } else if c.cached {
                "cached".to_owned()
            } else {
                String::new()
            };
            let stage = match c.status {
                Status::Queued => String::new(),
                s if s.is_done() && !c.timed_out => match c.result.as_ref().map(|r| r.verdict) {
                    Some(Verdict::Error) => "error".to_owned(),
                    _ => {
                        if c.attempts > 1 {
                            format!("done (try {})", c.attempts)
                        } else {
                            "done".to_owned()
                        }
                    }
                },
                _ => c.stage.clone() + if c.attempts > 1 { " (retry)" } else { "" },
            };
            Row::new(vec![
                TCell::from(glyph).style(style),
                TCell::from(crate::text::clip(&c.cell.task, 30)),
                TCell::from(c.cell.method.clone()),
                TCell::from(crate::text::clip(&c.model, 12)),
                TCell::from(format!("r{}", c.cell.run)),
                TCell::from(stage),
                TCell::from(time),
                TCell::from(if c.tokens > 0 {
                    fmt_tokens(c.tokens)
                } else {
                    String::new()
                }),
                TCell::from(if c.cost_usd > 0.0 {
                    format!("{:.2}", c.cost_usd)
                } else {
                    String::new()
                }),
                TCell::from(if c.tool_calls > 0 {
                    c.tool_calls.to_string()
                } else {
                    String::new()
                }),
            ])
            .style(if c.status == Status::Queued {
                Style::new().fg(Color::DarkGray)
            } else {
                Style::new()
            })
        })
        .collect();
    let title = format!(
        " cells · filter: {} · sort: {} · {} shown ",
        app.filter.label(),
        app.sort.label(),
        vis.len()
    );
    let table = Table::new(
        rows,
        [
            Constraint::Length(2),
            Constraint::Min(18),
            Constraint::Length(8),
            Constraint::Length(12),
            Constraint::Length(4),
            Constraint::Length(14),
            Constraint::Length(7),
            Constraint::Length(7),
            Constraint::Length(7),
            Constraint::Length(5),
        ],
    )
    .header(header)
    .block(Block::bordered().title(title))
    .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED))
    .highlight_symbol("▶");
    let mut state = TableState::default();
    state.select(
        app.selected_pos(&vis)
            .or(if vis.is_empty() { None } else { Some(0) }),
    );
    f.render_stateful_widget(table, area, &mut state);
}

fn detail_lines(c: &CellView) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    if let Some(r) = &c.result {
        let (style, _) = status_style(c.status);
        out.push(Line::from(vec![
            Span::styled(format!("{:?}", r.verdict).to_uppercase(), style.bold()),
            Span::raw(format!(
                "  {} attempt(s), ${:.3}, {} wall{}",
                r.attempts,
                r.cost_usd,
                fmt_duration((r.wall_seconds * 1000.0) as u64),
                if r.timed_out { ", TIMED OUT" } else { "" }
            )),
        ]));
        if let Some(e) = &r.error {
            out.push(Line::styled(
                format!("error: {e}"),
                Style::new().fg(Color::Magenta),
            ));
        }
        for s in &r.stages {
            out.push(Line::from(format!(
                "  {:<9} r{} {:<8} {:>7} tok ${:.3} {:>4.0}s {} tools {:?}",
                s.role,
                s.round,
                crate::text::clip(&s.model, 8),
                fmt_tokens(s.usage.tokens(crate::config::TokenBasis::Billable)),
                s.cost_usd,
                s.seconds,
                s.tool_calls,
                s.status
            )));
        }
        if let Some(row) = &r.row {
            out.push(Line::styled(
                format!(
                    "hidden tests: {}",
                    crate::text::clip(row.hidden_tail.lines().last().unwrap_or(""), 100)
                ),
                Style::new().fg(Color::Gray),
            ));
        }
        out.push(Line::raw(""));
    }
    out
}

fn draw_log(f: &mut Frame, app: &App, area: Rect) {
    let Some(c) = app
        .selected_cell()
        .or_else(|| app.visible().first().and_then(|i| app.view.cells.get(*i)))
    else {
        f.render_widget(
            Paragraph::new("no cell").block(Block::bordered().title(" log ")),
            area,
        );
        return;
    };
    let mut lines = detail_lines(c);
    lines.extend(c.logs.iter().map(|l| {
        if l.starts_with("──") {
            Line::styled(l.clone(), Style::new().fg(Color::Cyan))
        } else if l.contains("failed") || l.contains("timed out") || l.starts_with("retry") {
            Line::styled(l.clone(), Style::new().fg(Color::Red))
        } else {
            Line::raw(l.clone())
        }
    }));
    if lines.is_empty() {
        lines.push(Line::styled(
            "nothing yet",
            Style::new().fg(Color::DarkGray),
        ));
    }
    let inner_h = area.height.saturating_sub(2) as usize;
    let total = lines.len();
    let end = total.saturating_sub(app.log_back).max(inner_h.min(total));
    let start = end.saturating_sub(inner_h);
    let shown: Vec<Line> = lines.into_iter().skip(start).take(end - start).collect();
    let follow = if app.log_back == 0 {
        "following"
    } else {
        "scrolled"
    };
    f.render_widget(
        Paragraph::new(Text::from(shown))
            .block(Block::bordered().title(format!(
                " {} · {} ",
                crate::text::clip(&c.id, 56),
                follow
            )))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn draw_results(f: &mut Frame, app: &App, area: Rect) {
    let rows: Vec<crate::scoring::RunRow> = app
        .view
        .cells
        .iter()
        .filter_map(|c| c.result.as_ref()?.row.clone())
        .collect();
    let block = Block::bordered().title(" live scores (0 to 10, finished cells only) ");
    if rows.is_empty() {
        f.render_widget(Paragraph::new("No finished cell yet.").block(block), area);
        return;
    }
    let results: Vec<_> = app
        .view
        .cells
        .iter()
        .filter_map(|c| c.result.clone())
        .collect();
    let rep = report::build(&app.view.name, &rows, &results);
    let mut text = rep.terminal();
    text.push_str("\n(press 2 or tab to come back to the cells)");
    f.render_widget(Paragraph::new(text).block(block), area);
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let keys: &[(&str, &str)] = if app.view.finished {
        &[
            ("q", "quit"),
            ("tab", "scores"),
            ("j/k", "move"),
            ("f", "filter"),
            ("s", "sort"),
            ("enter", "log"),
            ("?", "help"),
        ]
    } else {
        &[
            ("q", "cancel"),
            ("p", "pause"),
            ("tab", "scores"),
            ("j/k", "move"),
            ("f", "filter"),
            ("s", "sort"),
            ("enter", "log"),
            ("?", "help"),
        ]
    };
    let mut spans = Vec::new();
    for (k, d) in keys {
        spans.push(Span::styled(
            format!(" {k} "),
            Style::new().bold().reversed(),
        ));
        spans.push(Span::raw(format!(" {d} ")));
    }
    if let Some(n) = app.view.notes.back() {
        spans.push(Span::styled(
            format!(" · {}", crate::text::clip(n, 70)),
            Style::new().fg(Color::Yellow),
        ));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_help(f: &mut Frame, area: Rect) {
    let w = 54.min(area.width);
    let h = 17.min(area.height);
    let r = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    let text = "\
 j k / ↑ ↓      move       g G   first / last
 PgUp PgDn      move by 10
 f              filter: all, running, fail+error, done, queued
 s              sort: status, matrix, time, cost
 tab 1 2        cells / live scores
 enter l        log full screen (esc back)
 [ ]            scroll the log back / forward
 p              pause or resume starting cells
 q ctrl-c       cancel (sessions stopped, results kept);
                again to leave at once. After the run: quit.
 ?              this help

 A cancelled run continues with `loopless bench resume <out>`.
 Press any key to close.";
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(text).block(Block::bordered().title(" keys ")),
        r,
    );
}

/// Renders a view as text, for tests and the documentation. No colour.
pub fn snapshot(view: &RunView, width: u16, height: u16, tab: Tab) -> String {
    let mut app = App::new(4);
    app.view = view.clone();
    app.tab = tab;
    if app.selected.is_none() {
        app.selected = app
            .visible()
            .first()
            .and_then(|i| app.view.cells.get(*i))
            .map(|c| c.id.clone());
    }
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height))
        .expect("test backend");
    term.draw(|f| draw(f, &app)).expect("draw");
    let buf = term.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..buf.area.height {
        let line: String = (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().to_owned())
            .collect();
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

pub fn run(
    mut rx: UnboundedReceiver<Event>,
    cancel: CancellationToken,
    control: Arc<Control>,
    parallel: usize,
) -> Result<()> {
    let mut terminal = ratatui::init();
    let started = Instant::now();
    let mut app = App::new(parallel);
    let result = (|| -> Result<()> {
        loop {
            app.view.now_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            app.tick = (app.view.now_ms / 100) as usize;
            let mut closed = false;
            for _ in 0..5000 {
                match rx.try_recv() {
                    Ok(e) => app.view.apply(&e),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                        closed = true;
                        break;
                    }
                }
            }
            if app.selected.is_none() {
                app.selected = app
                    .visible()
                    .first()
                    .and_then(|i| app.view.cells.get(*i))
                    .map(|c| c.id.clone());
            }
            terminal.draw(|f| draw(f, &app))?;
            if event::poll(Duration::from_millis(100))?
                && let Key::Key(k) = event::read()?
                && k.kind == KeyEventKind::Press
                && app.key(k.code, k.modifiers, &cancel, &control)
            {
                break;
            }
            // The engine is gone and nothing more will come: stay until the person leaves.
            if closed && !app.view.finished {
                app.view.finished = true;
            }
        }
        Ok(())
    })();
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matrix::Cell;
    use crate::store::CellResult;

    fn cell(t: &str, m: &str) -> Cell {
        Cell {
            task: t.into(),
            method: m.into(),
            model: "sonnet".into(),
            run: 1,
        }
    }

    fn result(c: &Cell, v: Verdict) -> CellResult {
        CellResult {
            id: c.id(),
            cell: c.clone(),
            verdict: v,
            timed_out: false,
            row: None,
            error: None,
            stages: vec![],
            cost_usd: 0.42,
            started_ms: 0,
            wall_seconds: 61.0,
            attempts: 1,
        }
    }

    fn view() -> RunView {
        let cells: Vec<Cell> = ["ts-01", "ts-02", "rs-01", "rs-02"]
            .iter()
            .map(|t| cell(t, "v2"))
            .collect();
        let mut v = RunView::default();
        v.apply(&Event::RunStarted {
            name: "demo".into(),
            agent: "mock".into(),
            out: "runs/demo".into(),
            cells: cells.clone(),
            cached: vec![],
        });
        v.now_ms = 5000;
        v.apply(&Event::CellStarted { id: cells[0].id() });
        v.apply(&Event::Stage {
            id: cells[0].id(),
            role: "coder".into(),
            round: 1,
            model: "sonnet".into(),
        });
        v.apply(&Event::Log {
            id: cells[0].id(),
            line: "Read src/index.ts".into(),
        });
        v.apply(&Event::Progress {
            id: cells[0].id(),
            tokens: 42_000,
            cost_usd: 0.31,
            tool_calls: 9,
        });
        v.apply(&Event::CellStarted { id: cells[1].id() });
        v.now_ms = 9000;
        v.apply(&Event::CellFinished {
            id: cells[1].id(),
            result: Box::new(result(&cells[1], Verdict::Fail)),
        });
        v
    }

    #[test]
    fn draws_the_cells_tab() {
        let s = snapshot(&view(), 120, 30, Tab::Cells);
        for want in [
            "loopless",
            "demo",
            "mock agent",
            "RUNNING",
            "1/4",
            "ETA",
            "cost $",
            "ts-01",
            "coder",
            "● 1 running",
            "✗ 1 fail",
            "Read src/index.ts",
            "q  cancel",
        ] {
            assert!(s.contains(want), "missing {want:?} in\n{s}");
        }
    }

    #[test]
    fn draws_the_results_tab_and_the_help() {
        let s = snapshot(&RunView::default(), 100, 24, Tab::Results);
        assert!(s.contains("No finished cell yet"));
        let mut app = App::new(2);
        app.help = true;
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        t.draw(|f| draw(f, &app)).unwrap();
        let text: String = t
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("keys"));
    }

    #[test]
    fn fits_a_small_terminal() {
        let s = snapshot(&view(), 60, 14, Tab::Cells);
        assert!(s.contains("loopless"));
    }

    #[test]
    fn keys_filter_sort_move_and_cancel() {
        let mut app = App::new(2);
        app.view = view();
        let cancel = CancellationToken::new();
        let control = Control::default();
        let none = KeyModifiers::NONE;
        assert!(!app.key(KeyCode::Char('f'), none, &cancel, &control));
        assert_eq!(app.filter, Filter::Active);
        assert_eq!(app.visible().len(), 2 - 1); // one cell is running
        app.key(KeyCode::Char('f'), none, &cancel, &control);
        assert_eq!(app.visible().len(), 1); // the failed one
        app.key(KeyCode::Char('f'), none, &cancel, &control);
        app.key(KeyCode::Char('f'), none, &cancel, &control);
        app.key(KeyCode::Char('f'), none, &cancel, &control);
        assert_eq!(app.filter, Filter::All);
        app.key(KeyCode::Char('j'), none, &cancel, &control);
        app.key(KeyCode::Char('j'), none, &cancel, &control);
        assert!(app.selected.is_some());
        app.key(KeyCode::Char('p'), none, &cancel, &control);
        assert!(control.paused.load(Ordering::SeqCst));
        // first quit cancels, second leaves
        assert!(!app.key(KeyCode::Char('q'), none, &cancel, &control));
        assert!(cancel.is_cancelled());
        assert!(app.key(KeyCode::Char('q'), none, &cancel, &control));
    }

    #[test]
    fn quit_after_the_run_leaves_at_once() {
        let mut app = App::new(2);
        app.view.finished = true;
        let cancel = CancellationToken::new();
        assert!(app.key(
            KeyCode::Char('q'),
            KeyModifiers::NONE,
            &cancel,
            &Control::default()
        ));
        assert!(!cancel.is_cancelled());
    }

    #[test]
    fn selection_follows_the_cell_when_the_order_changes() {
        let mut app = App::new(2);
        app.view = view();
        let id = app.view.cells.first().map(|c| c.id.clone());
        app.selected = id.clone();
        app.sort = Sort::Matrix;
        let a = app.selected_pos(&app.visible());
        app.sort = Sort::Cost;
        let b = app.selected_pos(&app.visible());
        assert_ne!(a, b);
        assert_eq!(app.selected, id);
    }
}
