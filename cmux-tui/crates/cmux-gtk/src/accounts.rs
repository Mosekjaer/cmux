//! Claude Code accounts per workspace.
//!
//! An account is a Claude Code profile folder (`CLAUDE_CONFIG_DIR`). The
//! choice is stored where the session's `claude` wrapper reads it
//! (`cmux-tui/claude-accounts.json`), so it applies to every `claude` started
//! in the workspace's terminals, also while this window is closed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub dir: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accounts {
    pub default: Option<String>,
    pub workspaces: BTreeMap<String, String>,
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"))
}

fn path() -> PathBuf {
    config_home().join("cmux-tui").join("claude-accounts.json")
}

/// The display name of a profile folder: `.claude` is "standard",
/// `.claude-work` is "work".
pub fn profile_name(dir: &str) -> String {
    let base = Path::new(dir).file_name().and_then(|name| name.to_str()).unwrap_or(dir);
    match base.strip_prefix(".claude") {
        Some("") => "standard".to_owned(),
        Some(rest) => rest.trim_start_matches(['-', '_', '.']).to_owned(),
        None => base.to_owned(),
    }
}

/// Profile folders in the home directory: `.claude` and `.claude-<name>`.
pub fn profiles() -> Vec<Profile> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
    let mut found: Vec<Profile> = std::fs::read_dir(&home)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name == ".claude" || name.starts_with(".claude-"))
        .map(|name| {
            let dir = home.join(&name).display().to_string();
            Profile { name: profile_name(&dir), dir }
        })
        .collect();
    found.sort_by(|a, b| a.dir.cmp(&b.dir));
    found
}

impl Accounts {
    pub fn load() -> Self {
        std::fs::read_to_string(path()).map(|text| Self::parse(&text)).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let dir = |value: &Value| value.as_str().filter(|dir| !dir.is_empty()).map(str::to_owned);
        Self {
            default: dir(&value["default"]),
            workspaces: value["workspaces"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(id, value)| Some((id.clone(), dir(value)?)))
                .collect(),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let value = json!({"default": self.default, "workspaces": self.workspaces});
        std::fs::write(path, format!("{value:#}\n"))
    }

    /// The profile a `claude` in this workspace starts with, if any is set.
    pub fn effective(&self, workspace: &str) -> Option<&str> {
        self.workspaces.get(workspace).or(self.default.as_ref()).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::{Accounts, profile_name};

    #[test]
    fn names_come_from_the_folder() {
        assert_eq!(profile_name("/home/u/.claude"), "standard");
        assert_eq!(profile_name("/home/u/.claude-5x"), "5x");
        assert_eq!(profile_name("/srv/profiles/work"), "work");
    }

    #[test]
    fn workspace_choice_overrides_the_default() {
        let accounts = Accounts::parse(
            r#"{"default": "/a", "workspaces": {"ws_1": "/b", "ws_2": ""}}"#,
        );
        assert_eq!(accounts.effective("ws_1"), Some("/b"));
        assert_eq!(accounts.effective("ws_2"), Some("/a"));
        assert_eq!(Accounts::parse("{}").effective("ws_1"), None);
        assert_eq!(Accounts::parse("not json"), Accounts::default());
    }
}
