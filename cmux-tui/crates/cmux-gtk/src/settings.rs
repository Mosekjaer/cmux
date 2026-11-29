//! User settings, kept as a small JSON file under the config directory.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};

pub const DEFAULT_FONT_FAMILY: &str = "monospace";
pub const DEFAULT_FONT_SIZE: f64 = 11.0;
const MIN_FONT_SIZE: f64 = 6.0;
const MAX_FONT_SIZE: f64 = 40.0;

/// The colours of the window around the terminals. The terminals take their
/// colours from the session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Følg systemet",
            Self::Light => "Lyst",
            Self::Dark => "Mørkt",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub font_family: String,
    pub font_size: f64,
    pub theme: Theme,
    /// Shortcuts the user changed: action name to accelerator, empty for
    /// none. Actions that are not listed keep their default.
    pub shortcuts: BTreeMap<String, String>,
    /// Ask which Claude Code account a new workspace uses, when there are
    /// several profiles.
    pub ask_claude_account: bool,
    /// Start `claude` in the first terminal of a workspace made in Limux.
    pub auto_claude: bool,
    /// Start `claude` in new tabs and splits as well.
    pub auto_claude_tabs: bool,
    /// Start `claude` with `--dangerously-skip-permissions`, so it never asks
    /// before running a tool.
    pub claude_skip_permissions: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_family: DEFAULT_FONT_FAMILY.to_owned(),
            font_size: DEFAULT_FONT_SIZE,
            theme: Theme::default(),
            shortcuts: BTreeMap::new(),
            ask_claude_account: true,
            auto_claude: true,
            auto_claude_tabs: true,
            claude_skip_permissions: false,
        }
    }
}

impl Settings {
    /// Reads the settings file. A missing or unreadable file gives defaults,
    /// and so does each missing or out-of-range value.
    pub fn load() -> Self {
        std::fs::read_to_string(path()).map(|text| Self::parse(&text)).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let defaults = Self::default();
        Self {
            font_family: value["font_family"]
                .as_str()
                .map(str::trim)
                .filter(|family| !family.is_empty())
                .map_or(defaults.font_family, str::to_owned),
            font_size: value["font_size"]
                .as_f64()
                .filter(|size| (MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(size))
                .unwrap_or(defaults.font_size),
            theme: value["theme"]
                .as_str()
                .and_then(|key| Theme::ALL.into_iter().find(|theme| theme.key() == key))
                .unwrap_or_default(),
            shortcuts: value["shortcuts"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(action, accel)| Some((action.clone(), accel.as_str()?.to_owned())))
                .collect(),
            ask_claude_account: value["ask_claude_account"].as_bool().unwrap_or(true),
            auto_claude: value["auto_claude"].as_bool().unwrap_or(true),
            auto_claude_tabs: value["auto_claude_tabs"].as_bool().unwrap_or(true),
            claude_skip_permissions: value["claude_skip_permissions"].as_bool().unwrap_or(false),
        }
    }

    /// The line typed into a terminal to start Claude Code.
    pub fn claude_command(&self) -> &'static str {
        if self.claude_skip_permissions {
            "claude --dangerously-skip-permissions\n"
        } else {
            "claude\n"
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let value = json!({
            "font_family": self.font_family,
            "font_size": self.font_size,
            "theme": self.theme.key(),
            "shortcuts": self.shortcuts,
            "ask_claude_account": self.ask_claude_account,
            "auto_claude": self.auto_claude,
            "auto_claude_tabs": self.auto_claude_tabs,
            "claude_skip_permissions": self.claude_skip_permissions,
        });
        std::fs::write(path, format!("{value:#}\n"))
    }

    /// The Pango description of the terminal font.
    pub fn font(&self) -> String {
        format!("{} {}", self.font_family, self.font_size)
    }

    /// Changes the size by `step` points, within the allowed range.
    pub fn zoom(&mut self, step: f64) {
        self.font_size = (self.font_size + step).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
    }
}

fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("limux").join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_invalid_values_fall_back_to_defaults() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("{\"font_size\": 400, \"font_family\": \"  \"}"), Settings::default());
        let custom = Settings::parse("{\"font_size\": 13.5, \"font_family\": \"JetBrains Mono\"}");
        assert_eq!(custom.font(), "JetBrains Mono 13.5");
    }

    #[test]
    fn theme_and_shortcuts_are_read() {
        let settings = Settings::parse(
            r#"{"theme": "dark", "shortcuts": {"split-right": "<Alt>d", "copy": "", "bad": 3}}"#,
        );
        assert_eq!(settings.theme, Theme::Dark);
        assert_eq!(settings.shortcuts.get("split-right").map(String::as_str), Some("<Alt>d"));
        assert_eq!(settings.shortcuts.get("copy").map(String::as_str), Some(""));
        assert!(!settings.shortcuts.contains_key("bad"));
        assert_eq!(Settings::parse(r#"{"theme": "pink"}"#).theme, Theme::System);
    }

    #[test]
    fn zoom_stays_within_range() {
        let mut settings = Settings::default();
        settings.zoom(-100.0);
        assert_eq!(settings.font_size, MIN_FONT_SIZE);
        settings.zoom(1000.0);
        assert_eq!(settings.font_size, MAX_FONT_SIZE);
    }
}
