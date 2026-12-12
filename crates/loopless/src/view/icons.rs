// Adapted from forgeronsh/minifactory, crates/minifactory-cli/src/view/icons.rs (Apache-2.0,
// same organisation): the three sets and the spinner are kept, only the marks loopless draws.
//! The three icon sets and the one place that knows every glyph the UI draws. Each glyph is
//! one cell wide in the set it belongs to.

/// The set the UI draws with, chosen in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconSet {
    /// Font Awesome and Octicons glyphs as Nerd Fonts patch them.
    #[default]
    Nerd,
    Unicode,
    Ascii,
}

impl IconSet {
    pub const ALL: [Self; 3] = [Self::Nerd, Self::Unicode, Self::Ascii];

    /// The word `ui.toml` keeps.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Nerd => "nerd",
            Self::Unicode => "unicode",
            Self::Ascii => "ascii",
        }
    }

    /// The name Settings shows.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Nerd => "Nerd Font",
            Self::Unicode => "Unicode",
            Self::Ascii => "ASCII",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|set| set.key() == key)
    }

    /// The next set, around.
    pub const fn next(self) -> Self {
        match self {
            Self::Nerd => Self::Unicode,
            Self::Unicode => Self::Ascii,
            Self::Ascii => Self::Nerd,
        }
    }
}

/// A mark the UI draws: a page, a state or a line of a frame, not a character. The set
/// decides the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Ready,
    Running,
    Review,
    Done,
    Held,
    Problem,
    Abandoned,
    Needs,
    Check,
    Fail,
    Dot,
    On,
    Off,
    File,
    Home,
    Lane,
    Chart,
    Settings,
    Logo,
    Drive,
    Tl,
    Tr,
    Bl,
    Br,
    H,
    V,
    Lt,
    Rt,
}

impl Icon {
    #[cfg(test)]
    pub const ALL: [Self; 28] = [
        Self::Ready,
        Self::Running,
        Self::Review,
        Self::Done,
        Self::Held,
        Self::Problem,
        Self::Abandoned,
        Self::Needs,
        Self::Check,
        Self::Fail,
        Self::Dot,
        Self::On,
        Self::Off,
        Self::File,
        Self::Home,
        Self::Lane,
        Self::Chart,
        Self::Settings,
        Self::Logo,
        Self::Drive,
        Self::Tl,
        Self::Tr,
        Self::Bl,
        Self::Br,
        Self::H,
        Self::V,
        Self::Lt,
        Self::Rt,
    ];

    /// The glyph in `set`.
    pub const fn glyph(self, set: IconSet) -> &'static str {
        let (nerd, unicode, ascii) = self.glyphs();
        match set {
            IconSet::Nerd => nerd,
            IconSet::Unicode => unicode,
            IconSet::Ascii => ascii,
        }
    }

    /// The glyph in Nerd Font, Unicode and ASCII.
    const fn glyphs(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Ready => ("○", "○", "o"),
            Self::Running => ("◍", "◍", "~"),
            Self::Review => ("◉", "◉", "@"),
            Self::Done => ("●", "●", "*"),
            Self::Held => ("\u{f04c}", "‖", "|"),
            Self::Problem => ("✕", "✕", "x"),
            Self::Abandoned => ("⊘", "⊘", "x"),
            Self::Needs => ("\u{f06a}", "◆", "!"),
            Self::Check => ("\u{f00c}", "✓", "v"),
            Self::Fail => ("\u{f00d}", "✗", "x"),
            Self::Dot => ("·", "·", "-"),
            Self::On => ("▮", "▮", "#"),
            Self::Off => ("▯", "▯", "."),
            Self::File => ("\u{f016}", "▤", "#"),
            Self::Home => ("\u{f015}", "⌂", "^"),
            Self::Lane => ("\u{f0c9}", "≡", "="),
            Self::Chart => ("\u{f080}", "▂", "="),
            Self::Settings => ("\u{f013}", "◈", "*"),
            Self::Logo => ("▟", "▟", "#"),
            Self::Drive => ("\u{f0a0}", "▣", "D"),
            Self::Tl => ("╭", "╭", "+"),
            Self::Tr => ("╮", "╮", "+"),
            Self::Bl => ("╰", "╰", "+"),
            Self::Br => ("╯", "╯", "+"),
            Self::H => ("─", "─", "-"),
            Self::V => ("│", "│", "|"),
            Self::Lt => ("├", "├", "+"),
            Self::Rt => ("┤", "┤", "+"),
        }
    }
}

/// The running spinner's ten frames.
pub const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// The mark of a live run: the spinner at `tick` (a tenth of a second each), or the running
/// glyph when nothing moves, in ASCII and with motion off.
pub fn spinner(set: IconSet, motion: bool, tick: u64) -> &'static str {
    if !motion || set == IconSet::Ascii {
        return Icon::Running.glyph(set);
    }
    let frames = u64::try_from(SPINNER.len()).unwrap_or(1);
    let at = usize::try_from(tick % frames).unwrap_or(0);
    SPINNER.get(at).copied().unwrap_or(Icon::Running.glyph(set))
}

/// `text` for an ASCII terminal: typographic characters become their ASCII counterparts and
/// any other character a `?`. Only the ASCII set uses it, on the whole screen.
pub fn ascii_of(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            c if c.is_ascii() => c,
            '·' => '-',
            '…' => '.',
            '›' | '→' | '▸' => '>',
            '‹' | '←' => '<',
            '↑' => '^',
            '↓' => 'v',
            '▮' | '█' => '#',
            '▯' => '.',
            '─' => '-',
            '│' => '|',
            '╭' | '╮' | '╰' | '╯' | '├' | '┤' => '+',
            _ => '?',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_one_cell_wide_in_every_set() {
        for icon in Icon::ALL {
            for set in IconSet::ALL {
                assert_eq!(icon.glyph(set).chars().count(), 1, "{icon:?} in {set:?}");
            }
        }
    }

    #[test]
    fn ascii_set_is_ascii() {
        for icon in Icon::ALL {
            assert!(icon.glyph(IconSet::Ascii).is_ascii(), "{icon:?}");
        }
        assert_eq!(ascii_of("a·b…"), "a-b.");
    }

    #[test]
    fn spinner_stands_still_without_motion() {
        assert_eq!(spinner(IconSet::Unicode, false, 3), "◍");
        assert_ne!(
            spinner(IconSet::Unicode, true, 1),
            spinner(IconSet::Unicode, true, 2)
        );
    }
}
