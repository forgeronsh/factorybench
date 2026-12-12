//! The state of the UI and what the keys do to it. No drawing here: `draw.rs` reads it.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers};

use super::data::{Run, Snapshot, State};
use super::icons::{Icon, IconSet};
use super::look::Look;
use super::theme::{Depth, Theme};

/// How often the files are read again.
const RELOAD: Duration = Duration::from_secs(2);

/// The narrowest content that draws the board; under it the runs are a list.
pub const BOARD_WIDTH: u16 = 92;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Runs,
    Items,
    Indicators,
    Settings,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::Home,
        Self::Runs,
        Self::Items,
        Self::Indicators,
        Self::Settings,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Runs => "Runs",
            Self::Items => "Items",
            Self::Indicators => "Indicators",
            Self::Settings => "Settings",
        }
    }

    pub const fn glyph(self) -> Icon {
        match self {
            Self::Home => Icon::Home,
            Self::Runs => Icon::Lane,
            Self::Items => Icon::File,
            Self::Indicators => Icon::Chart,
            Self::Settings => Icon::Settings,
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.title().eq_ignore_ascii_case(word))
    }

    fn at(index: isize) -> Self {
        let n = Self::ALL.len() as isize;
        let i = usize::try_from(index.rem_euclid(n)).unwrap_or(0);
        Self::ALL.get(i).copied().unwrap_or(Self::Home)
    }

    fn index(self) -> isize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0) as isize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Content,
}

/// A column of the board: the states a person acts on together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Running,
    /// Said done and failed the check, or cannot go on: someone must read it.
    Attention,
    Failed,
    Done,
}

impl Column {
    pub const ALL: [Self; 4] = [Self::Running, Self::Attention, Self::Failed, Self::Done];

    pub const fn of(state: State) -> Self {
        match state {
            State::Running => Self::Running,
            State::Unproven | State::Blocked => Self::Attention,
            State::Failed | State::Crashed | State::Stopped => Self::Failed,
            State::Done => Self::Done,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Attention => "Needs a look",
            Self::Failed => "Failed",
            Self::Done => "Done",
        }
    }
}

/// The rows of the Settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Theme,
    Icons,
    Motion,
    Backdrop,
}

impl Setting {
    pub const ALL: [Self; 4] = [Self::Theme, Self::Icons, Self::Motion, Self::Backdrop];
}

pub struct App {
    pub home: PathBuf,
    pub reports: Vec<PathBuf>,
    pub snapshot: Snapshot,
    pub look: Look,
    pub depth: Depth,
    pub page: Page,
    pub focus: Focus,
    pub help: bool,
    /// The run whose card is open.
    pub detail: Option<String>,
    pub detail_scroll: usize,
    pub column: usize,
    pub rows: [usize; 4],
    pub list_row: usize,
    pub items_row: usize,
    pub setting_row: usize,
    /// Force the list on the Runs page, even where the board fits.
    pub list_view: bool,
    /// Days the indicators look back.
    pub window: u64,
    pub status: String,
    /// Seconds the UI has been open: what the animations turn with.
    pub clock: f64,
    /// The width of the Runs page as last drawn, which decides board or list.
    pub content_width: Cell<u16>,
    opened: Instant,
    loaded: Instant,
    frozen: bool,
}

impl App {
    pub fn new(home: PathBuf, reports: Vec<PathBuf>) -> Self {
        let snapshot = Snapshot::load(&home, &reports);
        let look = Look::load(&home);
        Self {
            home,
            reports,
            snapshot,
            look,
            depth: Depth::detect(),
            page: Page::Home,
            focus: Focus::Content,
            help: false,
            detail: None,
            detail_scroll: 0,
            column: 0,
            rows: [0; 4],
            list_row: 0,
            items_row: 0,
            setting_row: 0,
            list_view: false,
            window: 14,
            status: String::new(),
            clock: 0.0,
            content_width: Cell::new(0),
            opened: Instant::now(),
            loaded: Instant::now(),
            frozen: false,
        }
    }

    /// An app at a fixed moment and depth, for a snapshot: nothing moves, nothing is read again.
    pub fn frozen(mut self, clock: f64, depth: Depth) -> Self {
        self.clock = clock;
        self.depth = depth;
        self.frozen = true;
        self
    }

    /// The clock in tenths of a second.
    pub fn tick(&self) -> u64 {
        (self.clock * 10.0) as u64
    }

    /// Moves the clock and reads the files again when it is time.
    pub fn advance(&mut self) {
        if self.frozen {
            return;
        }
        self.clock = self.opened.elapsed().as_secs_f64();
        if self.loaded.elapsed() >= RELOAD {
            self.reload();
        }
    }

    pub fn reload(&mut self) {
        self.snapshot = Snapshot::load(&self.home, &self.reports);
        self.loaded = Instant::now();
        self.clamp();
    }

    pub fn board(&self) -> bool {
        !self.list_view && self.content_width.get() >= BOARD_WIDTH
    }

    pub fn column_runs(&self, column: Column) -> Vec<&Run> {
        self.snapshot
            .runs
            .iter()
            .filter(|r| Column::of(r.state) == column)
            .collect()
    }

    /// The runs a person should read, newest first: said done and failed, blocked, failed.
    pub fn needs(&self) -> Vec<&Run> {
        self.snapshot
            .runs
            .iter()
            .filter(|r| match r.state {
                State::Unproven | State::Blocked | State::Failed | State::Crashed => true,
                State::Running | State::Done | State::Stopped => false,
            })
            .collect()
    }

    pub fn running(&self) -> Vec<&Run> {
        self.column_runs(Column::Running)
    }

    /// The rows of the list the page shows, in order.
    fn list(&self) -> Vec<&Run> {
        match self.page {
            Page::Home => self.needs().into_iter().chain(self.running()).collect(),
            Page::Runs => self.snapshot.runs.iter().collect(),
            Page::Items | Page::Indicators | Page::Settings => Vec::new(),
        }
    }

    pub fn selected_run(&self) -> Option<&Run> {
        match self.page {
            Page::Home => self.list().get(self.list_row).copied(),
            Page::Runs if self.board() => {
                let col = Column::ALL.get(self.column).copied()?;
                self.column_runs(col)
                    .get(self.rows.get(self.column).copied().unwrap_or(0))
                    .copied()
            }
            Page::Runs => self.list().get(self.list_row).copied(),
            Page::Items | Page::Indicators | Page::Settings => None,
        }
    }

    pub fn detail_run(&self) -> Option<&Run> {
        let id = self.detail.as_deref()?;
        self.snapshot.runs.iter().find(|r| r.id == id)
    }

    fn clamp(&mut self) {
        let count = |n: usize| n.saturating_sub(1);
        for (i, column) in Column::ALL.into_iter().enumerate() {
            let max = count(self.column_runs(column).len());
            if let Some(row) = self.rows.get_mut(i) {
                *row = (*row).min(max);
            }
        }
        let max = count(self.list().len());
        self.list_row = self.list_row.min(max);
        self.items_row = self.items_row.min(count(self.snapshot.items.len()));
        if self.detail.is_some() && self.detail_run().is_none() {
            self.detail = None;
        }
    }

    /// Moves the selection of the page by `by` rows.
    fn step(&mut self, by: isize) {
        let moved = |at: usize, len: usize| {
            let max = len.saturating_sub(1) as isize;
            usize::try_from((at as isize + by).clamp(0, max)).unwrap_or(0)
        };
        match self.page {
            Page::Home => self.list_row = moved(self.list_row, self.list().len()),
            Page::Runs if self.board() => {
                let len = Column::ALL
                    .get(self.column)
                    .map_or(0, |c| self.column_runs(*c).len());
                if let Some(row) = self.rows.get_mut(self.column) {
                    *row = moved(*row, len);
                }
            }
            Page::Runs => self.list_row = moved(self.list_row, self.list().len()),
            Page::Items => self.items_row = moved(self.items_row, self.snapshot.items.len()),
            Page::Settings => self.setting_row = moved(self.setting_row, Setting::ALL.len()),
            Page::Indicators => {}
        }
    }

    fn change(&mut self) {
        let Some(setting) = Setting::ALL.get(self.setting_row).copied() else {
            return;
        };
        match setting {
            Setting::Theme => {
                let at = Theme::ALL
                    .iter()
                    .position(|t| *t == self.look.theme)
                    .unwrap_or(0);
                self.look.theme = Theme::ALL
                    .get((at + 1) % Theme::ALL.len())
                    .copied()
                    .unwrap_or_default();
            }
            Setting::Icons => self.look.icons = self.look.icons.next(),
            Setting::Motion => self.look.motion = !self.look.motion,
            Setting::Backdrop => self.look.backdrop = !self.look.backdrop,
        }
        self.status = match self.look.save(&self.home) {
            Ok(()) => format!("saved {}", super::look::path(&self.home).display()),
            Err(e) => format!("could not save ui.toml: {e}"),
        };
    }

    /// Handles a key. True when the UI should close.
    pub fn key(&mut self, code: KeyCode, mods: KeyModifiers) -> bool {
        if mods.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('c') {
            return true;
        }
        if self.help {
            self.help = false;
            return false;
        }
        if self.detail.is_some() {
            match code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') | KeyCode::Left => {
                    self.detail = None;
                    self.detail_scroll = 0;
                }
                KeyCode::Down | KeyCode::Char('j') => self.detail_scroll += 1,
                KeyCode::Up | KeyCode::Char('k') => {
                    self.detail_scroll = self.detail_scroll.saturating_sub(1);
                }
                KeyCode::Char('r') => self.reload(),
                _ => {}
            }
            return false;
        }
        self.status.clear();
        match code {
            KeyCode::Char('q') => return true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('r') => self.reload(),
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::Sidebar => Focus::Content,
                    Focus::Content => Focus::Sidebar,
                };
            }
            KeyCode::Char(c @ '1'..='5') => {
                let at = isize::from(c as u8 - b'1');
                self.page = Page::at(at);
                self.focus = Focus::Content;
            }
            _ => match self.focus {
                Focus::Sidebar => self.sidebar_key(code),
                Focus::Content => self.content_key(code),
            },
        }
        self.clamp();
        false
    }

    fn sidebar_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Down | KeyCode::Char('j') => self.page = Page::at(self.page.index() + 1),
            KeyCode::Up | KeyCode::Char('k') => self.page = Page::at(self.page.index() - 1),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Enter => self.focus = Focus::Content,
            _ => {}
        }
    }

    fn content_key(&mut self, code: KeyCode) {
        let board = self.page == Page::Runs && self.board();
        match code {
            KeyCode::Down | KeyCode::Char('j') => self.step(1),
            KeyCode::Up | KeyCode::Char('k') => self.step(-1),
            KeyCode::Left | KeyCode::Char('h') => {
                if board && self.column > 0 {
                    self.column -= 1;
                } else {
                    self.focus = Focus::Sidebar;
                }
            }
            KeyCode::Right | KeyCode::Char('l') if board => {
                self.column = (self.column + 1).min(Column::ALL.len() - 1);
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ' | 'l') => match self.page {
                Page::Home | Page::Runs => {
                    self.detail = self.selected_run().map(|r| r.id.clone());
                    self.detail_scroll = 0;
                }
                Page::Settings => self.change(),
                Page::Items | Page::Indicators => {}
            },
            KeyCode::Char('v') if self.page == Page::Runs => self.list_view = !self.list_view,
            KeyCode::Char('t') if self.page == Page::Indicators => {
                self.window = match self.window {
                    7 => 14,
                    14 => 30,
                    _ => 7,
                };
            }
            KeyCode::Esc => self.focus = Focus::Sidebar,
            _ => {}
        }
    }

    pub fn ascii(&self) -> bool {
        self.look.icons == IconSet::Ascii
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::data::Run;

    fn run(id: &str, state: State) -> Run {
        Run {
            id: id.into(),
            item: "item".into(),
            title: None,
            agent: "coder".into(),
            model: None,
            state,
            started: Some(100),
            elapsed_s: 1.0,
            check: None,
            tokens: None,
            cost_usd: None,
            change: None,
            conclusion: String::new(),
            phases: vec![],
            warnings: vec![],
            dir: None,
        }
    }

    fn app() -> App {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().to_path_buf(), vec![]);
        app.snapshot.runs = vec![
            run("a", State::Running),
            run("b", State::Done),
            run("c", State::Unproven),
            run("d", State::Failed),
        ];
        app
    }

    #[test]
    fn columns_group_the_states() {
        assert_eq!(Column::of(State::Blocked), Column::Attention);
        assert_eq!(Column::of(State::Stopped), Column::Failed);
        assert_eq!(Column::of(State::Done), Column::Done);
    }

    #[test]
    fn digits_and_tab_move_between_pages_and_focus() {
        let mut a = app();
        let none = KeyModifiers::NONE;
        a.key(KeyCode::Char('4'), none);
        assert_eq!(a.page, Page::Indicators);
        a.key(KeyCode::Tab, none);
        assert_eq!(a.focus, Focus::Sidebar);
        a.key(KeyCode::Up, none);
        assert_eq!(a.page, Page::Items);
        assert!(!a.key(KeyCode::Char('?'), none));
        assert!(a.help);
        a.key(KeyCode::Char('x'), none);
        assert!(!a.help);
        assert!(a.key(KeyCode::Char('q'), none));
    }

    #[test]
    fn board_moves_by_column_and_opens_the_card() {
        let mut a = app();
        let none = KeyModifiers::NONE;
        a.content_width.set(120);
        a.key(KeyCode::Char('2'), none);
        assert!(a.board());
        a.key(KeyCode::Right, none);
        assert_eq!(a.selected_run().map(|r| r.id.as_str()), Some("c"));
        a.key(KeyCode::Enter, none);
        assert_eq!(a.detail.as_deref(), Some("c"));
        a.key(KeyCode::Esc, none);
        assert!(a.detail.is_none());
        a.key(KeyCode::Char('v'), none);
        assert!(!a.board());
    }

    #[test]
    fn home_lists_what_needs_a_look_before_what_runs() {
        let mut a = app();
        let ids: Vec<_> = a.list().iter().map(|r| r.id.clone()).collect();
        assert_eq!(ids, vec!["c", "d", "a"]);
        a.key(KeyCode::Down, KeyModifiers::NONE);
        a.key(KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(a.selected_run().map(|r| r.id.as_str()), Some("a"));
    }

    #[test]
    fn settings_change_and_are_saved() {
        let mut a = app();
        let none = KeyModifiers::NONE;
        a.key(KeyCode::Char('5'), none);
        a.key(KeyCode::Enter, none);
        assert_eq!(a.look.theme, Theme::Arc);
        assert!(a.status.starts_with("saved"));
        assert_eq!(Look::load(&a.home).theme, Theme::Arc);
    }
}
