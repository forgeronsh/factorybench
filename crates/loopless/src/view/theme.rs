// Adapted from forgeronsh/minifactory, crates/minifactory-cli/src/view/theme.rs (Apache-2.0, same
// organisation): the colours and their behaviour are kept, the names of the product are not.
//! The colours of the local UI: six themes of ten steps, the colours that keep their meaning
//! in every theme, and how many colours the terminal has.

use ratatui::style::Color;

/// How many colours the terminal shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// 256 colours or more.
    Rich,
    /// The 16 basic colours.
    Basic,
    /// None: `NO_COLOR`, or a terminal without colour.
    Off,
}

impl Depth {
    /// The depth a terminal has, from `COLORTERM` and `TERM`, read once at the start. A
    /// terminal that names neither a 256-colour type nor true colour has the 16 basic
    /// colours: the UI does not read terminfo.
    pub fn of(colorterm: Option<&str>, term: Option<&str>) -> Self {
        let truecolor = matches!(colorterm, Some("truecolor" | "24bit"));
        let term = term.unwrap_or_default();
        let known = ["256", "direct", "kitty", "alacritty", "wezterm", "foot"];
        if truecolor || known.iter().any(|word| term.contains(word)) {
            Self::Rich
        } else {
            Self::Basic
        }
    }

    /// The depth of this process's terminal.
    pub fn detect() -> Self {
        Self::of(
            std::env::var("COLORTERM").ok().as_deref(),
            std::env::var("TERM").ok().as_deref(),
        )
    }
}

/// What a colour means, which no theme changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meaning {
    Running,
    Review,
    Done,
    Problem,
    Held,
    Secondary,
    Faint,
}

/// The colour of a meaning, or none without colour.
pub const fn meaning(depth: Depth, meaning: Meaning) -> Option<Color> {
    let (rich, basic) = match meaning {
        Meaning::Running => (214, 3),
        Meaning::Review => (141, 5),
        Meaning::Done => (78, 2),
        Meaning::Problem => (203, 1),
        // Orange has no basic colour: red is the nearest.
        Meaning::Held => (209, 1),
        Meaning::Secondary => (245, 7),
        // Bright black: plain black is invisible on the dark terminals that have 16 colours.
        Meaning::Faint => (239, 8),
    };
    match depth {
        Depth::Rich => Some(Color::Indexed(rich)),
        Depth::Basic => Some(Color::Indexed(basic)),
        Depth::Off => None,
    }
}

/// The selection: its text and its background.
pub const fn selection(depth: Depth) -> Option<(Color, Color)> {
    match depth {
        Depth::Rich => Some((Color::Indexed(255), Color::Indexed(237))),
        Depth::Basic => Some((Color::Indexed(15), Color::Indexed(4))),
        Depth::Off => None,
    }
}

/// A theme: ten steps from dark to hot, the seventh of which is the accent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Ember,
    Arc,
    Quench,
    Patina,
    Temper,
    Iron,
}

impl Theme {
    pub const ALL: [Self; 6] = [
        Self::Ember,
        Self::Arc,
        Self::Quench,
        Self::Patina,
        Self::Temper,
        Self::Iron,
    ];

    /// The index of the step that is the accent.
    pub const ACCENT: usize = 6;

    pub const fn name(self) -> &'static str {
        match self {
            Self::Ember => "Ember",
            Self::Arc => "Arc",
            Self::Quench => "Quench",
            Self::Patina => "Patina",
            Self::Temper => "Temper",
            Self::Iron => "Iron",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.name() == name)
    }

    pub const fn words(self) -> &'static str {
        match self {
            Self::Ember => "the forge: coals to white heat",
            Self::Arc => "the violet of a welding arc",
            Self::Quench => "steel plunged in cold water",
            Self::Patina => "copper left to the weather",
            Self::Temper => "the straw-to-blue colours of tempered steel",
            Self::Iron => "cold metal, no colour",
        }
    }

    const fn rich(self) -> [u8; 10] {
        match self {
            Self::Ember => [52, 88, 124, 160, 166, 202, 208, 214, 220, 229],
            Self::Arc => [54, 55, 56, 93, 99, 105, 141, 147, 189, 231],
            Self::Quench => [17, 18, 19, 25, 31, 37, 44, 51, 123, 195],
            Self::Patina => [22, 22, 28, 34, 36, 42, 79, 115, 158, 194],
            Self::Temper => [53, 89, 125, 161, 197, 203, 209, 215, 221, 227],
            Self::Iron => [235, 237, 239, 241, 243, 245, 247, 250, 253, 255],
        }
    }

    const fn basic(self) -> [u8; 10] {
        match self {
            Self::Ember => [1, 1, 1, 1, 3, 3, 3, 3, 3, 7],
            Self::Arc => [5, 5, 4, 4, 5, 5, 5, 7, 7, 7],
            Self::Quench => [4, 4, 4, 4, 6, 6, 6, 6, 7, 7],
            Self::Patina => [2, 2, 2, 2, 2, 6, 6, 6, 7, 7],
            Self::Temper => [5, 5, 1, 1, 1, 3, 3, 3, 3, 7],
            Self::Iron => [0, 0, 7, 7, 7, 7, 7, 7, 7, 7],
        }
    }

    /// Step `index` (0 to 9, clamped) of the gradient, or none without colour.
    pub fn step(self, depth: Depth, index: usize) -> Option<Color> {
        let steps = match depth {
            Depth::Rich => self.rich(),
            Depth::Basic => self.basic(),
            Depth::Off => return None,
        };
        steps
            .get(index.min(steps.len() - 1))
            .map(|code| Color::Indexed(*code))
    }

    /// The accent: the step at [`Self::ACCENT`].
    pub fn accent(self, depth: Depth) -> Option<Color> {
        self.step(depth, Self::ACCENT)
    }
}
