//! Reads a Claude Code conversation from its transcript file.
//!
//! Claude Code appends one JSON object per line to
//! `<profile>/projects/<project>/<session>.jsonl`. Only what a person would
//! call the conversation is kept: prompts, answers and one line per tool call.

use std::path::PathBuf;

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub role: Role,
    pub text: String,
}

/// The longest tool summary shown; a command can be pages long.
const MAX_TOOL_CHARS: usize = 160;

/// The conversation entries in one transcript line; empty for bookkeeping
/// lines, injected context and tool results.
pub fn parse_line(line: &str) -> Vec<Entry> {
    let Ok(record) = serde_json::from_str::<Value>(line) else { return Vec::new() };
    let role = match record["type"].as_str() {
        Some("user") => Role::User,
        Some("assistant") => Role::Assistant,
        _ => return Vec::new(),
    };
    // Meta lines carry injected context; side chains belong to subagents.
    if record["isMeta"] == true || record["isSidechain"] == true {
        return Vec::new();
    }
    let content = &record["message"]["content"];
    let mut entries = Vec::new();
    let mut push = |role, text: &str| {
        let text = text.trim();
        if !text.is_empty() && !is_injected(text) {
            entries.push(Entry { role, text: text.to_owned() });
        }
    };
    match content {
        Value::String(text) => push(role, text),
        Value::Array(blocks) => {
            for block in blocks {
                match block["type"].as_str() {
                    Some("text") => push(role, block["text"].as_str().unwrap_or_default()),
                    Some("tool_use") => push(Role::Tool, &tool_summary(block)),
                    _ => {}
                }
            }
        }
        _ => {}
    }
    entries
}

/// Text the harness wrote into a user turn, not the person.
fn is_injected(text: &str) -> bool {
    ["<system-reminder>", "<command-name>", "<local-command-", "<task-notification>"]
        .iter()
        .any(|tag| text.starts_with(tag))
}

fn tool_summary(block: &Value) -> String {
    let name = block["name"].as_str().unwrap_or("tool");
    let input = &block["input"];
    let detail = ["description", "command", "file_path", "pattern", "query", "url", "prompt"]
        .iter()
        .find_map(|key| input[*key].as_str())
        .unwrap_or_default();
    let detail: String = detail.lines().next().unwrap_or_default().chars().take(MAX_TOOL_CHARS).collect();
    if detail.is_empty() { name.to_owned() } else { format!("{name}: {detail}") }
}

/// Session ids are UUIDs; anything else must not become part of a path.
pub fn valid_session_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The transcript of a session, searched in every Claude Code profile of the
/// home directory.
pub fn find(session_id: &str) -> Option<PathBuf> {
    if !valid_session_id(session_id) {
        return None;
    }
    let file = format!("{session_id}.jsonl");
    crate::accounts::profiles().into_iter().find_map(|profile| {
        let projects = PathBuf::from(profile.dir).join("projects");
        std::fs::read_dir(projects)
            .ok()?
            .flatten()
            .map(|project| project.path().join(&file))
            .find(|path| path.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::{Entry, Role, parse_line, valid_session_id};

    #[test]
    fn prompts_answers_and_tool_calls_are_kept() {
        let user = r#"{"type":"user","message":{"role":"user","content":"fix the test"}}"#;
        assert_eq!(parse_line(user), vec![Entry { role: Role::User, text: "fix the test".into() }]);
        let assistant = r#"{"type":"assistant","message":{"content":[
            {"type":"thinking","thinking":"hm"},
            {"type":"text","text":"Running it."},
            {"type":"tool_use","name":"Bash","input":{"command":"cargo test\nsecond line","description":"Run the tests"}}]}}"#;
        assert_eq!(
            parse_line(&assistant.replace('\n', " ")),
            vec![
                Entry { role: Role::Assistant, text: "Running it.".into() },
                Entry { role: Role::Tool, text: "Bash: Run the tests".into() },
            ]
        );
    }

    #[test]
    fn bookkeeping_and_injected_text_are_dropped() {
        assert!(parse_line(r#"{"type":"attachment"}"#).is_empty());
        assert!(parse_line("not json").is_empty());
        assert!(parse_line(r#"{"type":"user","isMeta":true,"message":{"content":"x"}}"#).is_empty());
        assert!(parse_line(r#"{"type":"assistant","isSidechain":true,"message":{"content":"x"}}"#).is_empty());
        let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"out"}]}}"#;
        assert!(parse_line(result).is_empty());
        let reminder = r#"{"type":"user","message":{"content":"<system-reminder>x</system-reminder>"}}"#;
        assert!(parse_line(reminder).is_empty());
    }

    #[test]
    fn session_ids_cannot_leave_the_folder() {
        assert!(valid_session_id("76616fb2-ed15-4030-9110-2437cba7b603"));
        assert!(!valid_session_id("../../etc/passwd"));
        assert!(!valid_session_id(""));
    }
}
