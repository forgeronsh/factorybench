//! Draws the shell with ratatui: a sidebar of pages, the page in a rounded frame under a
//! title bar, and a key line. The accent is the theme's seventh step; without colour the
//! layout is the same and the glyphs carry the state.
//
// The shell, the palette and the home page follow forgeronsh/minifactory,
// crates/minifactory-cli/src/view/draw.rs (Apache-2.0, same organisation); the pages are
// loopless's own.

use ratatui::Frame;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::border::Set;
use ratatui::widgets::{Block, Borders, Clear};

use super::app::{App, Column, Focus, Page, Setting};
use super::data::{Run, State};
use super::forge;
use super::icons::{Icon, IconSet, ascii_of, spinner};
use super::kpi;
use super::look::Look;
use super::theme::{Depth, Meaning, Theme, meaning, selection};
use crate::ui::{fmt_duration, fmt_tokens};

/// The smallest terminal the shell draws in.
pub const MIN_WIDTH: u16 = 80;
pub const MIN_HEIGHT: u16 = 20;

/// The width of the sidebar: 22 columns below 140 columns of terminal, 28 below 190, 32 above.
pub const fn sidebar_width(terminal: u16) -> u16 {
    if terminal < 140 {
        22
    } else if terminal < 190 {
        28
    } else {
        32
    }
}

/// The styles of the shell, none of them when colour is off.
#[derive(Clone, Copy)]
struct Pal {
    depth: Depth,
    theme: Theme,
    icons: IconSet,
    motion: bool,
    /// The clock in tenths of a second: what the spinner turns with.
    tick: u64,
}

impl Pal {
    const fn new(depth: Depth, look: Look, tick: u64) -> Self {
        Self {
            depth,
            theme: look.theme,
            icons: look.icons,
            motion: look.motion,
            tick,
        }
    }

    const fn icon(&self, icon: Icon) -> &'static str {
        icon.glyph(self.icons)
    }

    fn frame(&self) -> Set<'static> {
        Set {
            top_left: self.icon(Icon::Tl),
            top_right: self.icon(Icon::Tr),
            bottom_left: self.icon(Icon::Bl),
            bottom_right: self.icon(Icon::Br),
            vertical_left: self.icon(Icon::V),
            vertical_right: self.icon(Icon::V),
            horizontal_top: self.icon(Icon::H),
            horizontal_bottom: self.icon(Icon::H),
        }
    }

    fn spin(&self) -> &'static str {
        spinner(self.icons, self.motion, self.tick)
    }

    fn colour(&self) -> bool {
        self.depth != Depth::Off
    }

    fn painted(colour: Option<Color>) -> Style {
        colour.map_or_else(Style::new, |c| Style::new().fg(c))
    }

    fn means(&self, what: Meaning) -> Style {
        Self::painted(meaning(self.depth, what))
    }

    fn fg(&self) -> Style {
        Style::new()
    }

    fn bold(&self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }

    fn dim(&self) -> Style {
        self.means(Meaning::Secondary)
    }

    fn faint(&self) -> Style {
        self.means(Meaning::Faint)
    }

    fn accent(&self) -> Style {
        Self::painted(self.theme.accent(self.depth))
    }

    fn yellow(&self) -> Style {
        self.means(Meaning::Running)
    }

    fn green(&self) -> Style {
        self.means(Meaning::Done)
    }

    fn red(&self) -> Style {
        self.means(Meaning::Problem)
    }

    fn violet(&self) -> Style {
        self.means(Meaning::Review)
    }

    fn orange(&self) -> Style {
        self.means(Meaning::Held)
    }

    fn sel(&self) -> Style {
        match selection(self.depth) {
            Some((fg, bg)) => Style::new().fg(fg).bg(bg),
            None => Style::new().add_modifier(Modifier::REVERSED),
        }
    }

    /// Step `step` of the theme's gradient, bold at the hot end.
    fn gradient(&self, step: u8) -> Style {
        let style = Self::painted(self.theme.step(self.depth, usize::from(step)));
        if step >= 8 {
            style.add_modifier(Modifier::BOLD)
        } else {
            style
        }
    }

    fn backdrop(&self) -> Style {
        if self.colour() {
            self.faint()
        } else {
            Style::new().add_modifier(Modifier::DIM)
        }
    }

    /// The tone of a state, and nothing else decides it.
    fn of_state(&self, state: State) -> Style {
        match state {
            State::Running => self.yellow(),
            State::Done => self.green(),
            State::Unproven => self.violet(),
            State::Blocked => self.orange(),
            State::Failed | State::Crashed => self.red(),
            State::Stopped => self.faint(),
        }
    }

    fn glyph_of(&self, state: State) -> &'static str {
        match state {
            State::Running => self.spin(),
            State::Done => self.icon(Icon::Done),
            State::Unproven => self.icon(Icon::Review),
            State::Blocked => self.icon(Icon::Held),
            State::Failed | State::Crashed => self.icon(Icon::Problem),
            State::Stopped => self.icon(Icon::Abandoned),
        }
    }
}

/// `text` cut to `n` characters, with `…` where it was cut.
fn clip(text: &str, n: usize) -> String {
    if text.chars().count() <= n {
        text.to_owned()
    } else {
        let kept: String = text.chars().take(n.saturating_sub(1)).collect();
        format!("{kept}…").chars().take(n).collect()
    }
}

/// Writes `text` at (`x`, `y`) of `area`, cut at its edge.
fn put(frame: &mut Frame<'_>, area: Rect, x: u16, y: u16, text: &str, style: Style) {
    if x >= area.width || y >= area.height {
        return;
    }
    frame.buffer_mut().set_stringn(
        area.x + x,
        area.y + y,
        text,
        usize::from(area.width - x),
        style,
    );
}

fn width_of(text: &str) -> u16 {
    u16::try_from(text.chars().count()).unwrap_or(u16::MAX)
}

/// A frame over `area` in the current set, cleared first.
fn boxed(frame: &mut Frame<'_>, area: Rect, pal: Pal, style: Style, title: Option<&str>) {
    frame.render_widget(Clear, area);
    let mut block = Block::new()
        .borders(Borders::ALL)
        .border_set(pal.frame())
        .border_style(style);
    if let Some(title) = title {
        block = block.title(format!(" {title} "));
    }
    frame.render_widget(block, area);
}

/// A row of `area` in the selection's style.
fn bar(frame: &mut Frame<'_>, area: Rect, y: u16, from: u16, pal: Pal) {
    let room = usize::from(area.width.saturating_sub(from * 2));
    put(frame, area, from, y, &" ".repeat(room), pal.sel());
}

/// A rule that touches the frame on both sides, `width` columns wide.
fn rule_of(pal: Pal, width: u16) -> String {
    format!(
        "{}{}{}",
        pal.icon(Icon::Lt),
        pal.icon(Icon::H)
            .repeat(usize::from(width.saturating_sub(2))),
        pal.icon(Icon::Rt)
    )
}

fn ago(secs: u64) -> String {
    match secs {
        0..=59 => "now".to_owned(),
        60..=3599 => format!("{}m ago", secs / 60),
        3600..=86_399 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86_400),
    }
}

fn age_of(app: &App, run: &Run) -> String {
    run.started
        .map_or_else(String::new, |t| ago(app.snapshot.at.saturating_sub(t)))
}

fn money(v: f64) -> String {
    if v >= 100.0 {
        format!("${v:.0}")
    } else if v >= 1.0 {
        format!("${v:.2}")
    } else {
        format!("${v:.3}")
    }
}

fn dur(s: f64) -> String {
    fmt_duration((s.max(0.0) * 1000.0) as u64)
}

fn percent(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_owned(), |r| format!("{:.0}%", r * 100.0))
}

fn short_home(app: &App) -> String {
    let parts: Vec<String> = app
        .home
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let keep = parts.len().saturating_sub(2);
    parts.get(keep..).unwrap_or_default().join("/")
}

/// Draws the screen at the terminal's depth, or without colour when `NO_COLOR` says so.
pub fn draw(frame: &mut Frame<'_>, app: &App) {
    let depth = if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        Depth::Off
    } else {
        app.depth
    };
    draw_at(frame, app, depth);
}

fn draw_at(frame: &mut Frame<'_>, app: &App, depth: Depth) {
    let pal = Pal::new(depth, app.look, app.tick());
    let area = frame.area();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        put(
            frame,
            area,
            0,
            0,
            "Make the terminal at least 80x20.",
            pal.red(),
        );
        return;
    }
    let nw = sidebar_width(area.width);
    draw_sidebar(frame, area, nw, app, pal);
    let shell = Rect::new(
        area.x + nw,
        area.y,
        area.width - nw - 1,
        area.height.saturating_sub(1),
    );
    boxed(frame, shell, pal, pal.faint(), None);
    let win = Rect::new(
        shell.x + 2,
        shell.y + 1,
        shell.width.saturating_sub(4),
        shell.height.saturating_sub(2),
    );
    draw_page(frame, win, app, pal);
    if app.page != Page::Home {
        put(frame, shell, 0, 2, &rule_of(pal, shell.width), pal.faint());
    }
    draw_keys(frame, area, nw, app, pal);
    if app.detail.is_some() {
        draw_detail(frame, area, app, pal);
    }
    if app.help {
        draw_help(frame, area, pal);
    }
    if pal.icons == IconSet::Ascii {
        for cell in &mut frame.buffer_mut().content {
            if !cell.symbol().is_ascii() {
                let folded = ascii_of(cell.symbol());
                cell.set_symbol(&folded);
            }
        }
    }
}

fn draw_sidebar(frame: &mut Frame<'_>, area: Rect, nw: u16, app: &App, pal: Pal) {
    let side = Rect::new(area.x, area.y, nw, area.height);
    put(
        frame,
        side,
        2,
        1,
        pal.icon(Icon::Logo),
        pal.accent().add_modifier(Modifier::BOLD),
    );
    put(frame, side, 4, 1, "loopless", pal.bold());
    put(frame, side, 2, 3, pal.icon(Icon::Drive), pal.faint());
    put(
        frame,
        side,
        4,
        3,
        &clip(&short_home(app), usize::from(nw).saturating_sub(7)),
        pal.dim(),
    );
    let needs = app.needs().len();
    let mut y = 5;
    for page in Page::ALL {
        if page == Page::Settings {
            y += 1;
        }
        let on = page == app.page;
        let hl = on && app.focus == Focus::Sidebar;
        let attr = if hl {
            pal.sel()
        } else if on {
            pal.bold()
        } else {
            pal.dim()
        };
        if hl {
            bar(frame, side, y, 1, pal);
        }
        put(frame, side, 2, y, pal.icon(page.glyph()), attr);
        put(frame, side, 4, y, page.title(), attr);
        let count = match page {
            Page::Home => Some((needs, true)),
            Page::Runs => Some((app.snapshot.runs.len(), false)),
            Page::Items => Some((app.snapshot.items.len(), false)),
            Page::Indicators | Page::Settings => None,
        };
        if let Some((n, hot)) = count.filter(|(n, _)| *n > 0) {
            let text = n.to_string();
            let style = if hl {
                pal.sel()
            } else if hot {
                pal.accent()
            } else {
                pal.faint()
            };
            put(
                frame,
                side,
                nw.saturating_sub(2 + width_of(&text)),
                y,
                &text,
                style,
            );
        }
        y += 1;
    }
    let low = area.height;
    if y + 2 <= low.saturating_sub(2) {
        put(
            frame,
            side,
            2,
            low.saturating_sub(3),
            &format!(
                "{} {} running",
                pal.icon(Icon::Running),
                app.snapshot.count(State::Running)
            ),
            pal.yellow(),
        );
        put(
            frame,
            side,
            2,
            low.saturating_sub(2),
            &format!("{} {} need a look", pal.icon(Icon::Needs), needs),
            if needs > 0 { pal.accent() } else { pal.dim() },
        );
    }
}

/// The key line under the frame: what the keys do here.
fn draw_keys(frame: &mut Frame<'_>, area: Rect, nw: u16, app: &App, pal: Pal) {
    let line = Rect::new(
        area.x + nw,
        area.bottom().saturating_sub(1),
        area.width - nw,
        1,
    );
    let text = if !app.status.is_empty() {
        app.status.clone()
    } else {
        let here = match (app.page, app.focus) {
            (_, Focus::Sidebar) => "↑↓ page  → open",
            (Page::Home, Focus::Content) => "↑↓ move  ⏎ open  ← menu",
            (Page::Runs, Focus::Content) if app.board() => "←→↑↓ move  ⏎ open  v list",
            (Page::Runs, Focus::Content) => "↑↓ move  ⏎ open  v board",
            (Page::Indicators, Focus::Content) => "t window  ← menu",
            (Page::Settings, Focus::Content) => "↑↓ move  ⏎ change  ← menu",
            (Page::Items, Focus::Content) => "↑↓ move  ← menu",
        };
        format!("{here}  r reload  ? help  q quit")
    };
    put(
        frame,
        line,
        2,
        0,
        &clip(&text, usize::from(line.width).saturating_sub(3)),
        pal.faint(),
    );
}

fn draw_page(frame: &mut Frame<'_>, win: Rect, app: &App, pal: Pal) {
    if app.page == Page::Home {
        draw_home(frame, win, app, pal);
        return;
    }
    let (title, hint) = match app.page {
        Page::Runs => (
            "Runs",
            format!("{} in {}", app.snapshot.runs.len(), short_home(app)),
        ),
        Page::Items => (
            "Items",
            format!("{} in {}/items", app.snapshot.items.len(), short_home(app)),
        ),
        Page::Indicators => ("Indicators", format!("last {} days", app.window)),
        Page::Settings => ("Settings", String::new()),
        Page::Home => ("", String::new()),
    };
    put(frame, win, 0, 0, title, pal.bold());
    put(
        frame,
        win,
        win.width.saturating_sub(width_of(&hint)),
        0,
        &hint,
        pal.faint(),
    );
    let body = Rect::new(win.x, win.y + 2, win.width, win.height.saturating_sub(2));
    match app.page {
        Page::Runs => draw_runs(frame, body, app, pal),
        Page::Items => draw_items(frame, body, app, pal),
        Page::Indicators => draw_indicators(frame, body, app, pal),
        Page::Settings => draw_settings(frame, body, app, pal),
        Page::Home => {}
    }
}

/// The forge over all of `win` at `moment` seconds.
fn draw_forge(frame: &mut Frame<'_>, win: Rect, pal: Pal, moment: f64) {
    let cells = forge::forge(win.width, win.height, moment, pal.icons == IconSet::Ascii);
    for (i, cell) in cells.iter().enumerate() {
        let Some(cell) = cell else { continue };
        let x = u16::try_from(i % usize::from(win.width)).unwrap_or(0);
        let y = u16::try_from(i / usize::from(win.width)).unwrap_or(0);
        let style = if cell.faint {
            pal.backdrop()
        } else {
            pal.gradient(cell.step)
        };
        put(frame, win, x, y, &cell.ch.to_string(), style);
    }
}

/// Clears `width + 4` cells of row `y`, so text over the forge reads.
fn clear_around(frame: &mut Frame<'_>, win: Rect, x: u16, y: u16, width: u16) {
    let left = x.saturating_sub(2);
    let area = Rect::new(
        win.x + left,
        win.y + y,
        (width + 4).min(win.width.saturating_sub(left)),
        1,
    );
    frame.render_widget(Clear, area.intersection(win));
}

const fn first_of(selected: usize, rows: usize) -> usize {
    if rows == 0 {
        0
    } else {
        (selected + 1).saturating_sub(rows)
    }
}

/// One card of the home page: rows of (mark, mark style, id, text, right, right style).
struct Line5 {
    mark: &'static str,
    tone: Style,
    id: String,
    text: String,
    right: String,
}

fn home_line(pal: Pal, app: &App, run: &Run) -> Line5 {
    let who = match &run.title {
        Some(t) if !t.is_empty() => format!("{} · {t}", run.agent),
        Some(_) | None => run.agent.clone(),
    };
    let right = if run.state == State::Running {
        dur(app.snapshot.elapsed(run))
    } else {
        format!("{} · {}", run.state.label(), age_of(app, run))
    };
    Line5 {
        mark: pal.glyph_of(run.state),
        tone: pal.of_state(run.state),
        id: if run.item.is_empty() {
            run.id.clone()
        } else {
            run.item.clone()
        },
        text: who,
        right,
    }
}

fn draw_card_rows(
    frame: &mut Frame<'_>,
    card: Rect,
    rows: &[Line5],
    first: usize,
    shown: usize,
    selected: Option<usize>,
    pal: Pal,
) {
    for (i, row) in rows.iter().skip(first).take(shown).enumerate() {
        let y = u16::try_from(2 + i).unwrap_or(2);
        let on = selected == Some(first + i);
        if on {
            bar(frame, card, y, 1, pal);
        }
        let (mark, id, text, right) = if on {
            (pal.sel(), pal.sel(), pal.sel(), pal.sel())
        } else {
            (row.tone, pal.dim(), pal.fg(), pal.faint())
        };
        put(frame, card, 2, y, row.mark, mark);
        put(frame, card, 4, y, &clip(&row.id, 16), id);
        let right_x = card
            .width
            .saturating_sub(2 + width_of(&clip(&row.right, 24)));
        put(
            frame,
            card,
            22.min(right_x.saturating_sub(2)),
            y,
            &clip(&row.text, usize::from(right_x.saturating_sub(24)).max(8)),
            text,
        );
        put(frame, card, right_x, y, &clip(&row.right, 24), right);
    }
}

fn draw_home(frame: &mut Frame<'_>, win: Rect, app: &App, pal: Pal) {
    let snap = &app.snapshot;
    let needs = app.needs();
    let live = app.running();
    let stats = [
        (
            format!("{} {} running", pal.icon(Icon::Running), live.len()),
            pal.yellow(),
        ),
        (
            format!("{} {} need a look", pal.icon(Icon::Needs), needs.len()),
            pal.accent(),
        ),
        (
            format!("{} {} done", pal.icon(Icon::Done), snap.count(State::Done)),
            pal.green(),
        ),
        (
            format!("{} {} runs", pal.icon(Icon::Dot), snap.runs.len()),
            pal.dim(),
        ),
    ];
    let ascii = pal.icons == IconSet::Ascii;
    let shape = |header: u16| {
        let budget = usize::from(win.height).saturating_sub(12 + usize::from(header));
        let live_shown = live.len().min(2.max(budget.saturating_sub(needs.len())));
        let needs_shown = needs.len().min(budget.saturating_sub(live_shown).max(1));
        let needs_h = u16::try_from(needs_shown.max(1) + 4).unwrap_or(5);
        let live_h = u16::try_from(live_shown.max(1) + 4).unwrap_or(5);
        (
            needs_shown,
            live_shown,
            needs_h,
            live_h,
            header + 2 + needs_h + 1 + live_h,
        )
    };
    let large = forge::banner(win.width, ascii);
    let fits = |header: u16| shape(header).4 + 2 <= win.height;
    let large_rows = u16::try_from(large.len()).unwrap_or(1);
    let (name, with_line) = if fits(large_rows + 3) {
        (large, true)
    } else if fits(large_rows + 1) {
        (large, false)
    } else {
        (forge::banner(win.width, true), false)
    };
    let name_rows = u16::try_from(name.len()).unwrap_or(1);
    let header = name_rows + 1 + if with_line { 2 } else { 0 };
    let (needs_shown, live_shown, needs_h, live_h, block) = shape(header);
    let y0 = std::cmp::max(1, win.height.saturating_sub(block) / 2);
    let moment = if pal.motion { app.clock } else { 0.0 };
    if app.look.backdrop {
        draw_forge(frame, win, pal, if pal.motion { moment } else { 1000.0 });
    }
    let steps = forge::banner_steps(&name, moment);
    for (r, (line, row)) in name.iter().zip(&steps).enumerate() {
        let y = y0 + u16::try_from(r).unwrap_or(0);
        let x = win.width.saturating_sub(width_of(line)) / 2;
        clear_around(frame, win, x, y, width_of(line));
        for (i, (ch, step)) in line.chars().zip(row).enumerate() {
            if let Some(step) = step {
                let at = x + u16::try_from(i).unwrap_or(0);
                put(frame, win, at, y, &ch.to_string(), pal.gradient(*step));
            }
        }
    }
    let mut y = y0 + name_rows + 1;
    if with_line {
        let text = "agents run, you watch";
        let x = win.width.saturating_sub(width_of(text)) / 2;
        clear_around(frame, win, x, y, width_of(text));
        put(frame, win, x, y, text, pal.dim());
        y += 2;
    }
    let gap = 4;
    let mut shown = stats.len();
    let total = |n: usize| {
        stats.iter().take(n).map(|(t, _)| width_of(t)).sum::<u16>()
            + gap * u16::try_from(n.saturating_sub(1)).unwrap_or(0)
    };
    while shown > 1 && total(shown) > win.width {
        shown -= 1;
    }
    let mut x = win.width.saturating_sub(total(shown)) / 2;
    clear_around(frame, win, x, y, total(shown));
    for (text, style) in stats.iter().take(shown) {
        put(frame, win, x, y, text, *style);
        x += width_of(text) + gap;
    }
    let cw = win.width.saturating_sub(8).min(84);
    let cx = win.width.saturating_sub(cw) / 2;
    let card = Rect::new(win.x + cx, win.y + y + 2, cw, needs_h).intersection(win);
    let focus = app.focus == Focus::Content;
    let selected = app.list_row;
    let on_live = !live.is_empty() && selected >= needs.len();
    boxed(
        frame,
        card,
        pal,
        if focus && !on_live {
            pal.accent()
        } else {
            pal.faint()
        },
        Some("Need a look"),
    );
    if needs.is_empty() {
        put(frame, card, 2, 2, "Nothing needs a look.", pal.dim());
    }
    let first = if on_live {
        0
    } else {
        first_of(selected, needs_shown)
    };
    let rows: Vec<Line5> = needs.iter().map(|r| home_line(pal, app, r)).collect();
    draw_card_rows(
        frame,
        card,
        &rows,
        first,
        needs_shown,
        (focus && !on_live).then_some(selected),
        pal,
    );
    if rows.len() > needs_shown + first {
        let at = u16::try_from(2 + needs_shown).unwrap_or(2);
        put(
            frame,
            card,
            4,
            at,
            &format!("+{} more", rows.len() - needs_shown - first),
            pal.faint(),
        );
    }
    let top = y + 2 + needs_h + 1;
    if top + 4 > win.height {
        return;
    }
    let card2 = Rect::new(win.x + cx, win.y + top, cw, live_h).intersection(win);
    boxed(
        frame,
        card2,
        pal,
        if focus && on_live {
            pal.accent()
        } else {
            pal.faint()
        },
        Some("Running now"),
    );
    if live.is_empty() {
        put(frame, card2, 2, 2, "Nothing runs.", pal.dim());
    }
    let live_selected = selected.checked_sub(needs.len()).filter(|_| on_live);
    let live_first = live_selected.map_or(0, |at| first_of(at, live_shown));
    let rows: Vec<Line5> = live.iter().map(|r| home_line(pal, app, r)).collect();
    draw_card_rows(
        frame,
        card2,
        &rows,
        live_first,
        live_shown,
        live_selected.filter(|_| focus),
        pal,
    );
    if rows.len() > live_shown + live_first {
        let at = u16::try_from(2 + live_shown).unwrap_or(2);
        put(
            frame,
            card2,
            4,
            at,
            &format!("+{} more", rows.len() - live_shown - live_first),
            pal.faint(),
        );
    }
}

const CARD_H: u16 = 5;

fn draw_runs(frame: &mut Frame<'_>, body: Rect, app: &App, pal: Pal) {
    app.content_width.set(body.width);
    if app.snapshot.runs.is_empty() {
        put(frame, body, 0, 1, "No run yet.", pal.dim());
        put(
            frame,
            body,
            0,
            2,
            &format!(
                "Start one with `loopless start ITEM --agent NAME` (home: {}).",
                app.home.display()
            ),
            pal.faint(),
        );
        put(
            frame,
            body,
            0,
            3,
            "Or try `loopless demo`, then `loopless ui --reports <the demo folder>`.",
            pal.faint(),
        );
        return;
    }
    if app.board() {
        draw_board(frame, body, app, pal);
    } else {
        draw_list(frame, body, app, pal);
    }
}

fn draw_board(frame: &mut Frame<'_>, body: Rect, app: &App, pal: Pal) {
    let n = Column::ALL.len() as u16;
    let gap = 2;
    let cw = (body.width.saturating_sub(gap * (n - 1))) / n;
    let focus = app.focus == Focus::Content;
    for (c, column) in Column::ALL.into_iter().enumerate() {
        let x = u16::try_from(c).unwrap_or(0) * (cw + gap);
        let col_area = Rect::new(body.x + x, body.y, cw, body.height);
        let runs = app.column_runs(column);
        let (mark, tone) = match column {
            Column::Running => (pal.spin(), pal.yellow()),
            Column::Attention => (pal.icon(Icon::Needs), pal.accent()),
            Column::Failed => (pal.icon(Icon::Problem), pal.red()),
            Column::Done => (pal.icon(Icon::Done), pal.green()),
        };
        put(frame, col_area, 0, 0, mark, tone);
        put(
            frame,
            col_area,
            2,
            0,
            column.title(),
            if app.column == c {
                pal.bold()
            } else {
                pal.dim()
            },
        );
        let count = runs.len().to_string();
        put(
            frame,
            col_area,
            cw.saturating_sub(width_of(&count)),
            0,
            &count,
            pal.faint(),
        );
        let fit = usize::from(body.height.saturating_sub(2) / CARD_H).max(1);
        let selected = app.rows.get(c).copied().unwrap_or(0);
        let first = first_of(selected, fit);
        if runs.is_empty() {
            put(frame, col_area, 2, 2, "·", pal.faint());
        }
        for (i, run) in runs.iter().skip(first).take(fit).enumerate() {
            let y = 2 + u16::try_from(i).unwrap_or(0) * CARD_H;
            let card = Rect::new(col_area.x, col_area.y + y, cw, CARD_H).intersection(body);
            let on = focus && app.column == c && first + i == selected;
            boxed(
                frame,
                card,
                pal,
                if on { pal.accent() } else { pal.faint() },
                None,
            );
            let inner = usize::from(cw).saturating_sub(4);
            let id = if run.item.is_empty() {
                &run.id
            } else {
                &run.item
            };
            put(
                frame,
                card,
                2,
                1,
                pal.glyph_of(run.state),
                pal.of_state(run.state),
            );
            let time = if run.state == State::Running {
                dur(app.snapshot.elapsed(run))
            } else {
                dur(run.elapsed_s)
            };
            let tw = width_of(&time);
            put(
                frame,
                card,
                4,
                1,
                &clip(id, inner.saturating_sub(usize::from(tw) + 3)),
                pal.bold(),
            );
            put(
                frame,
                card,
                cw.saturating_sub(2 + tw),
                1,
                &time,
                pal.faint(),
            );
            let head = run.title.as_deref().unwrap_or(&run.agent);
            put(frame, card, 2, 2, &clip(head, inner), pal.fg());
            let facts = facts_of(run);
            put(frame, card, 2, 3, &clip(&facts, inner), pal.dim());
        }
        if runs.len() > first + fit {
            let y = 2 + u16::try_from(fit).unwrap_or(0) * CARD_H;
            put(
                frame,
                col_area,
                2,
                y,
                &format!("+{} more", runs.len() - first - fit),
                pal.faint(),
            );
        }
    }
}

/// `agent · model · $cost`, whatever is known.
fn facts_of(run: &Run) -> String {
    let mut parts = vec![run.agent.clone()];
    parts.extend(run.model.clone());
    parts.extend(run.cost_usd.map(money));
    parts.join(" · ")
}

/// A column of the list: kept in order of priority while the width allows.
struct Col {
    name: &'static str,
    width: usize,
    right: bool,
    priority: u8,
}

fn draw_list(frame: &mut Frame<'_>, body: Rect, app: &App, pal: Pal) {
    let w = usize::from(body.width);
    let all = [
        Col {
            name: "state",
            width: 9,
            right: false,
            priority: 1,
        },
        Col {
            name: "time",
            width: 7,
            right: true,
            priority: 2,
        },
        Col {
            name: "agent",
            width: 10,
            right: false,
            priority: 3,
        },
        Col {
            name: "check",
            width: 6,
            right: false,
            priority: 4,
        },
        Col {
            name: "cost",
            width: 8,
            right: true,
            priority: 5,
        },
        Col {
            name: "started",
            width: 8,
            right: true,
            priority: 6,
        },
        Col {
            name: "tokens",
            width: 7,
            right: true,
            priority: 7,
        },
    ];
    // The item keeps at least 12 cells; columns join by priority while that holds.
    let mut taken = 0;
    let mut keep = Vec::new();
    for col in &all {
        if 2 + 12 + taken + col.width < w {
            taken += col.width + 1;
            keep.push(col.priority);
        }
    }
    let item_w = (w.saturating_sub(2 + taken)).clamp(12, 30);
    let cols: Vec<&Col> = all.iter().filter(|c| keep.contains(&c.priority)).collect();
    let cell = |col: &Col, run: &Run| -> String {
        match col.name {
            "state" => run.state.label().to_owned(),
            "time" => dur(app.snapshot.elapsed(run)),
            "agent" => clip(&run.agent, col.width),
            "check" => run.check.clone().unwrap_or_else(|| "-".into()),
            "cost" => run.cost_usd.map_or_else(|| "-".into(), money),
            "started" => age_of(app, run),
            _ => run.tokens.map_or_else(|| "-".into(), fmt_tokens),
        }
    };
    let put_cols = |frame: &mut Frame<'_>,
                    y: u16,
                    texts: Vec<(String, &Col)>,
                    style: &dyn Fn(&Col) -> Style| {
        let mut x = 2 + item_w + 1;
        for (text, col) in texts {
            let at = if col.right {
                x + col.width - text.chars().count().min(col.width)
            } else {
                x
            };
            put(
                frame,
                body,
                u16::try_from(at).unwrap_or(0),
                y,
                &clip(&text, col.width),
                style(col),
            );
            x += col.width + 1;
        }
    };
    put(frame, body, 2, 0, "item", pal.faint());
    put_cols(
        frame,
        0,
        cols.iter().map(|c| (c.name.to_owned(), *c)).collect(),
        &|_| pal.faint(),
    );
    let rows = usize::from(body.height.saturating_sub(1));
    let first = first_of(app.list_row, rows);
    let focus = app.focus == Focus::Content;
    for (i, run) in app.snapshot.runs.iter().skip(first).take(rows).enumerate() {
        let y = 1 + u16::try_from(i).unwrap_or(0);
        let on = focus && first + i == app.list_row;
        if on {
            bar(frame, body, y, 0, pal);
        }
        let item = if run.item.is_empty() {
            &run.id
        } else {
            &run.item
        };
        let (mark, plain) = if on {
            (pal.sel(), pal.sel())
        } else {
            (pal.of_state(run.state), pal.fg())
        };
        put(frame, body, 0, y, pal.glyph_of(run.state), mark);
        put(frame, body, 2, y, &clip(item, item_w), plain);
        let texts = cols.iter().map(|c| (cell(c, run), *c)).collect();
        put_cols(frame, y, texts, &|c| {
            if on {
                pal.sel()
            } else if c.name == "state" {
                pal.of_state(run.state)
            } else if c.name == "agent" {
                pal.dim()
            } else {
                pal.faint()
            }
        });
    }
}

fn draw_items(frame: &mut Frame<'_>, body: Rect, app: &App, pal: Pal) {
    if app.snapshot.items.is_empty() {
        put(frame, body, 0, 1, "No item.", pal.dim());
        put(
            frame,
            body,
            0,
            2,
            &format!(
                "An item is a JSON file in {}/items (spec/item.md).",
                app.home.display()
            ),
            pal.faint(),
        );
        return;
    }
    let w = usize::from(body.width);
    put(
        frame,
        body,
        0,
        0,
        &clip(&format!("{:<2}{:<24}{:<}", "", "id", "title"), w),
        pal.faint(),
    );
    let rows = usize::from(body.height.saturating_sub(1));
    let first = first_of(app.items_row, rows);
    let focus = app.focus == Focus::Content;
    for (i, item) in app.snapshot.items.iter().skip(first).take(rows).enumerate() {
        let y = 1 + u16::try_from(i).unwrap_or(0);
        let on = focus && first + i == app.items_row;
        if on {
            bar(frame, body, y, 0, pal);
        }
        let (mark, id, title, side) = if on {
            (pal.sel(), pal.sel(), pal.sel(), pal.sel())
        } else if item.ready {
            (pal.green(), pal.dim(), pal.fg(), pal.faint())
        } else {
            (pal.orange(), pal.dim(), pal.fg(), pal.faint())
        };
        put(
            frame,
            body,
            0,
            y,
            pal.icon(if item.ready { Icon::Check } else { Icon::Held }),
            mark,
        );
        put(frame, body, 2, y, &clip(&item.id, 22), id);
        let right = format!(
            "{}{}",
            if item.ready { "" } else { "not ready · " },
            match item.runs {
                0 => "no run".to_owned(),
                1 => "1 run".to_owned(),
                n => format!("{n} runs"),
            }
        );
        let rx = body.width.saturating_sub(width_of(&right) + 1);
        put(
            frame,
            body,
            26,
            y,
            &clip(&item.title, usize::from(rx.saturating_sub(28))),
            title,
        );
        put(frame, body, rx, y, &right, side);
    }
}

fn draw_indicators(frame: &mut Frame<'_>, body: Rect, app: &App, pal: Pal) {
    let runs = &app.snapshot.runs;
    if runs.is_empty() {
        put(frame, body, 0, 1, "No run to measure yet.", pal.dim());
        return;
    }
    let t = kpi::totals(runs);
    let tiles = [
        (
            "Pass rate",
            percent(t.pass_rate),
            format!("{} of {} ended", t.done, t.ended),
        ),
        (
            "Median time",
            t.median_duration_s.map_or_else(|| "-".into(), dur),
            "per ended run".to_owned(),
        ),
        (
            "Median cost",
            t.median_cost_usd.map_or_else(|| "-".into(), money),
            format!("{} in all", money(t.total_cost_usd)),
        ),
        (
            "Cost per pass",
            t.cost_per_pass_usd.map_or_else(|| "-".into(), money),
            "failures included".to_owned(),
        ),
    ];
    let n = tiles.len() as u16;
    let tw = body.width.saturating_sub(2 * (n - 1)) / n;
    for (i, (label, value, note)) in tiles.iter().enumerate() {
        let x = u16::try_from(i).unwrap_or(0) * (tw + 2);
        let card = Rect::new(body.x + x, body.y, tw, 5).intersection(body);
        boxed(frame, card, pal, pal.faint(), None);
        put(frame, card, 2, 1, label, pal.dim());
        put(
            frame,
            card,
            2,
            2,
            value,
            pal.accent().add_modifier(Modifier::BOLD),
        );
        put(
            frame,
            card,
            2,
            3,
            &clip(note, usize::from(tw).saturating_sub(4)),
            pal.faint(),
        );
    }
    let mut y = 6;
    let ascii = pal.icons == IconSet::Ascii;
    let days = kpi::trend(runs, app.snapshot.at, app.window);
    let ended: Vec<usize> = days.iter().map(|d| d.ended).collect();
    let done: Vec<usize> = days.iter().map(|d| d.done).collect();
    put(frame, body, 0, y, "Ended runs", pal.dim());
    put(frame, body, 14, y, &kpi::spark(&ended, ascii), pal.yellow());
    put(
        frame,
        body,
        14 + width_of(&kpi::spark(&ended, ascii)) + 2,
        y,
        &format!("{} in {} days", ended.iter().sum::<usize>(), app.window),
        pal.faint(),
    );
    y += 1;
    put(frame, body, 0, y, "Passed", pal.dim());
    put(frame, body, 14, y, &kpi::spark(&done, ascii), pal.green());
    put(
        frame,
        body,
        14 + width_of(&kpi::spark(&done, ascii)) + 2,
        y,
        &format!("{} passed", done.iter().sum::<usize>()),
        pal.faint(),
    );
    y += 1;
    let span = usize::try_from(app.window).unwrap_or(14);
    if span >= 12 {
        let axis = format!("oldest{}today", " ".repeat(span - 11));
        put(frame, body, 14, y, &axis, pal.faint());
    }
    y += 2;
    if t.unproven > 0 {
        put(
            frame,
            body,
            0,
            y,
            &format!(
                "{} {} said done and the check disagreed",
                pal.icon(Icon::Review),
                t.unproven
            ),
            pal.violet(),
        );
        y += 2;
    }
    put(
        frame,
        body,
        0,
        y,
        &format!(
            "{:<18}{:>6}{:>8}{:>10}{:>10}",
            "agent", "runs", "pass", "time", "cost"
        ),
        pal.faint(),
    );
    y += 1;
    for row in kpi::by_agent(runs)
        .iter()
        .take(usize::from(body.height.saturating_sub(y)))
    {
        let line = format!(
            "{:<18}{:>6}{:>8}{:>10}{:>10}",
            clip(
                if row.agent.is_empty() {
                    "(none)"
                } else {
                    &row.agent
                },
                17
            ),
            row.runs,
            percent(row.pass_rate),
            row.median_duration_s.map_or_else(|| "-".into(), dur),
            row.median_cost_usd.map_or_else(|| "-".into(), money),
        );
        put(frame, body, 0, y, &line, pal.fg());
        y += 1;
    }
}

fn draw_settings(frame: &mut Frame<'_>, body: Rect, app: &App, pal: Pal) {
    let focus = app.focus == Focus::Content;
    let theme = app.look.theme;
    for (i, setting) in Setting::ALL.into_iter().enumerate() {
        let y = 1 + u16::try_from(i).unwrap_or(0) * 2;
        let on = focus && app.setting_row == i;
        if on {
            bar(frame, body, y, 0, pal);
        }
        let (label, value) = match setting {
            Setting::Theme => ("Theme", theme.name().to_owned()),
            Setting::Icons => ("Icons", app.look.icons.label().to_owned()),
            Setting::Motion => (
                "Motion",
                if app.look.motion { "on" } else { "off" }.to_owned(),
            ),
            Setting::Backdrop => (
                "Backdrop",
                if app.look.backdrop { "on" } else { "off" }.to_owned(),
            ),
        };
        put(
            frame,
            body,
            2,
            y,
            label,
            if on { pal.sel() } else { pal.dim() },
        );
        put(
            frame,
            body,
            16,
            y,
            &value,
            if on { pal.sel() } else { pal.bold() },
        );
        if setting == Setting::Theme {
            for step in 0..10_u8 {
                put(
                    frame,
                    body,
                    30 + u16::from(step),
                    y,
                    pal.icon(Icon::On),
                    pal.gradient(step),
                );
            }
            put(
                frame,
                body,
                42,
                y,
                theme.words(),
                if on { pal.sel() } else { pal.faint() },
            );
        }
    }
    let mut y = 11;
    put(frame, body, 2, y, "Reads", pal.faint());
    let reads = format!("{}/runs, {}/items", app.home.display(), app.home.display());
    put(
        frame,
        body,
        16,
        y,
        &clip(&reads, usize::from(body.width).saturating_sub(18)),
        pal.dim(),
    );
    y += 1;
    for path in &app.reports {
        put(
            frame,
            body,
            16,
            y,
            &clip(
                &format!("reports in {}", path.display()),
                usize::from(body.width).saturating_sub(18),
            ),
            pal.dim(),
        );
        y += 1;
    }
    put(frame, body, 2, y, "Writes", pal.faint());
    put(
        frame,
        body,
        16,
        y,
        &clip(
            &format!("{} only", super::look::path(&app.home).display()),
            usize::from(body.width).saturating_sub(18),
        ),
        pal.dim(),
    );
    y += 1;
    put(frame, body, 2, y, "Network", pal.faint());
    put(
        frame,
        body,
        16,
        y,
        "none: the UI opens no connection",
        pal.dim(),
    );
}

/// The lines of a run's card, each a list of styled pieces.
fn detail_lines(app: &App, run: &Run, width: usize, pal: Pal) -> Vec<Vec<(String, Style)>> {
    let mut out: Vec<Vec<(String, Style)>> = Vec::new();
    let kv = |k: &str, v: String| vec![(format!("{k:<10}"), pal.faint()), (v, pal.fg())];
    out.push(vec![
        (
            format!("{} ", pal.glyph_of(run.state)),
            pal.of_state(run.state),
        ),
        (
            run.state.label().to_owned(),
            pal.of_state(run.state).add_modifier(Modifier::BOLD),
        ),
        (format!("   {}", age_of(app, run)), pal.faint()),
    ]);
    out.push(vec![]);
    out.push(kv(
        "item",
        format!(
            "{}{}",
            run.item,
            run.title
                .as_ref()
                .map_or_else(String::new, |t| format!("  {t}"))
        ),
    ));
    out.push(kv("agent", facts_of(run)));
    out.push(kv("time", dur(app.snapshot.elapsed(run))));
    if let Some(check) = &run.check {
        out.push(kv("check", check.clone()));
    }
    if let Some(tokens) = run.tokens {
        out.push(kv("tokens", fmt_tokens(tokens)));
    }
    if let Some((f, i, d)) = run.change {
        out.push(kv(
            "change",
            format!("{f} {}, +{i} -{d}", if f == 1 { "file" } else { "files" }),
        ));
    }
    if !run.phases.is_empty() {
        out.push(vec![]);
        let total: f64 = run.phases.iter().map(|(_, d)| d).sum::<f64>().max(0.001);
        let bar_w = width.saturating_sub(12).max(10);
        let mut cells = Vec::new();
        for (i, (_, d)) in run.phases.iter().enumerate() {
            let n = ((d / total) * bar_w as f64).round() as usize;
            let step = u8::try_from(2 + i * 2).unwrap_or(9).min(9);
            cells.push((pal.icon(Icon::On).repeat(n.max(1)), pal.gradient(step)));
        }
        let mut line = vec![(format!("{:<10}", "phases"), pal.faint())];
        line.extend(cells);
        out.push(line);
        for (i, (name, d)) in run.phases.iter().enumerate() {
            let step = u8::try_from(2 + i * 2).unwrap_or(9).min(9);
            out.push(vec![
                (format!("{:<10}", ""), pal.faint()),
                (pal.icon(Icon::On).to_owned(), pal.gradient(step)),
                (format!(" {name:<8} {}", dur(*d)), pal.dim()),
            ]);
        }
    }
    for w in &run.warnings {
        out.push(vec![]);
        out.push(vec![(
            format!("{} {w}", pal.icon(Icon::Needs)),
            pal.accent(),
        )]);
    }
    if !run.conclusion.trim().is_empty() {
        out.push(vec![]);
        out.push(vec![("conclusion".to_owned(), pal.faint())]);
        for line in wrap(&run.conclusion, width) {
            out.push(vec![(line, pal.fg())]);
        }
    }
    if run.state == State::Running {
        let tail = super::data::tail(run, 8);
        if !tail.is_empty() {
            out.push(vec![]);
            out.push(vec![("last things the agent did".to_owned(), pal.faint())]);
            for l in tail {
                out.push(vec![(clip(&l, width), pal.dim())]);
            }
        }
    }
    if let Some(dir) = &run.dir {
        out.push(vec![]);
        out.push(vec![(clip(&dir.display().to_string(), width), pal.faint())]);
    }
    out
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.lines() {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let word: String = word.chars().take(width).collect();
            if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > width {
                lines.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(&word);
        }
        lines.push(cur);
    }
    lines
}

fn draw_detail(frame: &mut Frame<'_>, area: Rect, app: &App, pal: Pal) {
    let Some(run) = app.detail_run() else {
        return;
    };
    let nw = sidebar_width(area.width);
    let shell_w = area.width - nw - 1;
    let w = shell_w.saturating_sub(6).min(100);
    let inner = usize::from(w).saturating_sub(4);
    let lines = detail_lines(app, run, inner, pal);
    let wanted = u16::try_from(lines.len() + 2).unwrap_or(u16::MAX);
    let h = wanted.min(area.height.saturating_sub(4)).max(8);
    let card = Rect::new(area.x + nw + (shell_w - w) / 2, area.y + 2, w, h);
    boxed(
        frame,
        card,
        pal,
        pal.accent(),
        Some(&clip(&run.id, usize::from(w).saturating_sub(6))),
    );
    let room = usize::from(h.saturating_sub(2));
    let max = lines.len().saturating_sub(room);
    let first = app.detail_scroll.min(max);
    for (i, line) in lines.iter().skip(first).take(room).enumerate() {
        let mut x = 2;
        let y = 1 + u16::try_from(i).unwrap_or(0);
        for (text, style) in line {
            put(frame, card, x, y, text, *style);
            x += width_of(text);
        }
    }
    if lines.len() > room {
        put(
            frame,
            card,
            w.saturating_sub(12),
            h - 1,
            &format!(" {}/{} ", first + 1, lines.len().saturating_sub(room) + 1),
            pal.faint(),
        );
    }
}

fn draw_help(frame: &mut Frame<'_>, area: Rect, pal: Pal) {
    let rows = [
        ("1-5, Tab", "page, menu or page"),
        ("↑ ↓ ← →", "move (h j k l too)"),
        ("Enter", "open a run, change a setting"),
        ("Esc", "close, or back to the menu"),
        ("v", "board or list (Runs)"),
        ("t", "7, 14 or 30 days (Indicators)"),
        ("r", "read the files again"),
        ("q", "quit"),
    ];
    let w = 52;
    let h = u16::try_from(rows.len() + 4).unwrap_or(12);
    let card = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    boxed(frame, card, pal, pal.accent(), Some("Keys"));
    for (i, (k, what)) in rows.iter().enumerate() {
        let y = 2 + u16::try_from(i).unwrap_or(0);
        put(frame, card, 3, y, k, pal.accent());
        put(frame, card, 15, y, what, pal.fg());
    }
}

/// A text frame of the UI at `width` by `height`, for documentation and tests. With `ansi`
/// the colours are kept as escape sequences.
pub fn snapshot(app: &App, width: u16, height: u16, ansi: bool) -> String {
    let backend = TestBackend::new(width, height);
    let Ok(mut terminal) = ratatui::Terminal::new(backend);
    let depth = app.depth;
    if terminal.draw(|f| draw_at(f, app, depth)).is_err() {
        return String::new();
    }
    dump(terminal.backend().buffer(), ansi)
}

fn sgr(style: Style) -> String {
    let mut codes: Vec<String> = vec!["0".into()];
    if let Some(Color::Indexed(n)) = style.fg {
        codes.push(format!("38;5;{n}"));
    }
    if let Some(Color::Indexed(n)) = style.bg {
        codes.push(format!("48;5;{n}"));
    }
    if style.add_modifier.contains(Modifier::BOLD) {
        codes.push("1".into());
    }
    if style.add_modifier.contains(Modifier::REVERSED) {
        codes.push("7".into());
    }
    format!("\x1b[{}m", codes.join(";"))
}

fn dump(buf: &Buffer, ansi: bool) -> String {
    let mut out = String::new();
    for y in 0..buf.area.height {
        let mut last = Style::new();
        let mut line = String::new();
        for x in 0..buf.area.width {
            let cell = &buf[(x, y)];
            if ansi {
                let style = Style::new()
                    .fg(cell.fg)
                    .bg(cell.bg)
                    .add_modifier(cell.modifier);
                if style != last {
                    line.push_str(&sgr(style));
                    last = style;
                }
            }
            line.push_str(cell.symbol());
        }
        if ansi {
            out.push_str(&line);
            out.push_str("\x1b[0m\n");
        } else {
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
    out
}
