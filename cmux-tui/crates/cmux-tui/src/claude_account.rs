//! Picks the Claude Code profile (`CLAUDE_CONFIG_DIR`) for a launch from the
//! workspace the calling terminal belongs to.
//!
//! A frontend writes `$XDG_CONFIG_HOME/cmux-tui/claude-accounts.json`:
//!
//! ```json
//! { "default": "/home/me/.claude", "workspaces": { "ws_…": "/home/me/.claude-work" } }
//! ```
//!
//! A launch that already has `CLAUDE_CONFIG_DIR` keeps it. Without the file
//! nothing is looked up, so the launch costs nothing extra.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const FILE: &str = "cmux-tui/claude-accounts.json";

fn accounts_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join(FILE))
}

/// The profile folder for `workspace` in the accounts document: the
/// workspace's own entry, else the default. Empty values count as unset.
fn select(accounts: &Value, workspace: Option<&str>) -> Option<PathBuf> {
    let text = |value: &Value| value.as_str().filter(|dir| !dir.is_empty()).map(PathBuf::from);
    workspace
        .and_then(|id| accounts.get("workspaces")?.get(id))
        .and_then(text)
        .or_else(|| accounts.get("default").and_then(text))
}

fn caller_workspace(cmux: &Path) -> Option<String> {
    let output = Command::new(cmux).args(["identify", "--json"]).output().ok()?;
    let identity: Value = serde_json::from_slice(&output.stdout).ok()?;
    identity.get("caller")?.get("workspace")?.as_str().map(str::to_owned)
}

/// The profile folder this launch should use, when the launch has none and
/// the accounts file names one.
pub(crate) fn config_dir(cmux: Option<&Path>) -> Option<PathBuf> {
    if std::env::var_os("CLAUDE_CONFIG_DIR").is_some_and(|value| !value.is_empty()) {
        return None;
    }
    let accounts: Value = serde_json::from_slice(&std::fs::read(accounts_path()?).ok()?).ok()?;
    let workspace = cmux.and_then(caller_workspace);
    select(&accounts, workspace.as_deref())
}

#[cfg(test)]
mod tests {
    use super::select;
    use serde_json::json;
    use std::path::PathBuf;

    #[test]
    fn workspace_entry_wins_over_default() {
        let accounts = json!({"default": "/a", "workspaces": {"ws_1": "/b", "ws_2": ""}});
        assert_eq!(select(&accounts, Some("ws_1")), Some(PathBuf::from("/b")));
        assert_eq!(select(&accounts, Some("ws_2")), Some(PathBuf::from("/a")));
        assert_eq!(select(&accounts, Some("ws_3")), Some(PathBuf::from("/a")));
        assert_eq!(select(&accounts, None), Some(PathBuf::from("/a")));
        assert_eq!(select(&json!({"workspaces": {}}), Some("ws_1")), None);
    }
}
