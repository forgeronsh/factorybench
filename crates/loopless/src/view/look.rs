//! What the person chose about how the UI looks: the theme, the icon set and two switches.
//! They are kept in `<home>/ui.toml`, the only file the UI ever writes.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::icons::IconSet;
use super::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub theme: Theme,
    pub icons: IconSet,
    /// The forge, the shimmer and the spinners move.
    pub motion: bool,
    /// The dithered forge behind the home page.
    pub backdrop: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            icons: IconSet::default(),
            motion: true,
            backdrop: true,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Raw {
    theme: Option<String>,
    icons: Option<String>,
    motion: Option<bool>,
    backdrop: Option<bool>,
}

pub fn path(home: &Path) -> PathBuf {
    home.join("ui.toml")
}

impl Look {
    /// The look kept in `ui.toml`; anything missing or unknown stays at its default.
    pub fn load(home: &Path) -> Self {
        let raw: Raw = std::fs::read_to_string(path(home))
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default();
        let base = Self::default();
        Self {
            theme: raw
                .theme
                .as_deref()
                .and_then(Theme::parse)
                .unwrap_or(base.theme),
            icons: raw
                .icons
                .as_deref()
                .and_then(IconSet::parse)
                .unwrap_or(base.icons),
            motion: raw.motion.unwrap_or(base.motion),
            backdrop: raw.backdrop.unwrap_or(base.backdrop),
        }
    }

    pub fn text(self) -> String {
        format!(
            "theme = \"{}\"\nicons = \"{}\"\nmotion = {}\nbackdrop = {}\n",
            self.theme.name(),
            self.icons.key(),
            self.motion,
            self.backdrop
        )
    }

    /// Writes `ui.toml`, making the home if it is not there yet.
    pub fn save(self, home: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(home)?;
        std::fs::write(path(home), self.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let look = Look {
            theme: Theme::Arc,
            icons: IconSet::Ascii,
            motion: false,
            backdrop: false,
        };
        look.save(dir.path()).unwrap();
        assert_eq!(Look::load(dir.path()), look);
    }

    #[test]
    fn unknown_or_missing_values_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(path(dir.path()), "theme = \"Nope\"\nmotion = false\n").unwrap();
        let look = Look::load(dir.path());
        assert_eq!(look.theme, Theme::Ember);
        assert!(!look.motion);
        assert!(Look::load(&dir.path().join("none")).motion);
    }
}
