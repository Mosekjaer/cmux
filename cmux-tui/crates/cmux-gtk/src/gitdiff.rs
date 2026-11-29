//! Reads a repository's uncommitted changes with `git`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Diffs larger than this are cut; a view of megabytes of text helps nobody.
const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The two status letters of `git status --porcelain`, e.g. " M" or "??".
    pub status: String,
    pub path: String,
    /// The file's diff against HEAD; empty for an untracked file.
    pub diff: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    pub root: PathBuf,
    pub branch: String,
    pub files: Vec<Change>,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Header,
    Hunk,
    Added,
    Removed,
    Context,
}

pub fn line_kind(line: &str) -> LineKind {
    if line.starts_with("@@") {
        LineKind::Hunk
    } else if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff ") {
        LineKind::Header
    } else if line.starts_with('+') {
        LineKind::Added
    } else if line.starts_with('-') {
        LineKind::Removed
    } else if line.starts_with("index ") || line.starts_with("new file") || line.starts_with("deleted file") {
        LineKind::Header
    } else {
        LineKind::Context
    }
}

/// The entries of `git status --porcelain=v1 -z`: status letters and path.
/// A rename carries its old path as a second field, which is skipped.
pub fn parse_status(output: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut fields = output.split('\0').filter(|field| !field.is_empty());
    while let Some(field) = fields.next() {
        let Some((status, path)) = field.split_at_checked(3) else { continue };
        let status = &status[..2];
        if status.contains('R') || status.contains('C') {
            fields.next();
        }
        entries.push((status.to_owned(), path.to_owned()));
    }
    entries
}

/// Splits `git diff` output into one text per file, keyed by the new path.
pub fn split_diff(diff: &str) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = Vec::new();
    for line in diff.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            // "a/old b/new": the new path follows the last " b/".
            let path = rest.trim_end().rsplit_once(" b/").map_or(rest.trim_end(), |(_, new)| new);
            files.push((path.to_owned(), String::new()));
        }
        if let Some((_, text)) = files.last_mut() {
            text.push_str(line);
        }
    }
    files
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|error| format!("Kunne ikke køre git: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A new text file shown as added lines; empty for a binary or large file.
fn untracked(path: &Path) -> String {
    const MAX_NEW_FILE_BYTES: u64 = 256 * 1024;
    if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_NEW_FILE_BYTES) {
        return String::new();
    }
    std::fs::read_to_string(path)
        .map(|text| text.lines().map(|line| format!("+{line}\n")).collect())
        .unwrap_or_default()
}

/// The branch of the repository that contains `directory`, and whether it
/// has uncommitted changes. `None` outside a repository.
pub fn summary(directory: &Path) -> Option<(String, bool)> {
    let output = git(directory, &["status", "--porcelain=v2", "--branch"]).ok()?;
    Some(parse_summary(&output))
}

fn parse_summary(output: &str) -> (String, bool) {
    let mut branch = String::new();
    let mut dirty = false;
    for line in output.lines() {
        match line.strip_prefix("# branch.head ") {
            Some(head) => branch = head.to_owned(),
            None => dirty |= !line.starts_with('#'),
        }
    }
    (branch, dirty)
}

/// The uncommitted changes of the repository that contains `directory`.
pub fn read(directory: &Path) -> Result<Changes, String> {
    let root = git(directory, &["rev-parse", "--show-toplevel"])
        .map(|text| PathBuf::from(text.trim()))
        .map_err(|_| format!("{} ligger ikke i et git-repo", directory.display()))?;
    let branch = git(&root, &["branch", "--show-current"]).unwrap_or_default().trim().to_owned();
    let status = git(&root, &["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
    // A repository without commits has no HEAD to compare with.
    let mut diff = git(&root, &["diff", "HEAD", "--no-color", "--no-ext-diff"])
        .or_else(|_| git(&root, &["diff", "--cached", "--no-color", "--no-ext-diff"]))?;
    let truncated = diff.len() > MAX_DIFF_BYTES;
    if truncated {
        let mut end = MAX_DIFF_BYTES;
        while !diff.is_char_boundary(end) {
            end -= 1;
        }
        diff.truncate(end);
    }
    let mut diffs = split_diff(&diff);
    let files = parse_status(&status)
        .into_iter()
        .map(|(status, path)| {
            let diff = diffs
                .iter()
                .position(|(file, _)| *file == path)
                .map(|index| diffs.swap_remove(index).1)
                .unwrap_or_default();
            let diff = if diff.is_empty() && status == "??" { untracked(&root.join(&path)) } else { diff };
            Change { status, path, diff }
        })
        .collect();
    Ok(Changes { root, branch, files, truncated })
}

#[cfg(test)]
mod tests {
    use super::{LineKind, line_kind, parse_status, split_diff};

    #[test]
    fn status_entries_keep_spaces_and_skip_rename_sources() {
        let output = " M src/a b.rs\0?? new.txt\0R  new name.rs\0old name.rs\0D  gone.rs\0";
        assert_eq!(
            parse_status(output),
            vec![
                (" M".to_owned(), "src/a b.rs".to_owned()),
                ("??".to_owned(), "new.txt".to_owned()),
                ("R ".to_owned(), "new name.rs".to_owned()),
                ("D ".to_owned(), "gone.rs".to_owned()),
            ]
        );
        assert!(parse_status("").is_empty());
    }

    #[test]
    fn diff_is_split_per_file() {
        let diff = "diff --git a/x.rs b/x.rs\nindex 1..2 100644\n--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/dir/y b/dir/y\n+new\n";
        let files = split_diff(diff);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].0, "x.rs");
        assert!(files[0].1.ends_with("+b\n"));
        assert_eq!(files[1].0, "dir/y");
        assert_eq!(files[1].1, "diff --git a/dir/y b/dir/y\n+new\n");
    }

    #[test]
    fn summary_has_branch_and_dirty_flag() {
        let clean = "# branch.oid abc\n# branch.head main\n";
        assert_eq!(super::parse_summary(clean), ("main".to_owned(), false));
        let dirty = "# branch.head feature/x\n1 .M N... 100644 100644 100644 a b src/a.rs\n";
        assert_eq!(super::parse_summary(dirty), ("feature/x".to_owned(), true));
        assert_eq!(super::parse_summary("# branch.head (detached)\n? new.txt\n").1, true);
    }

    #[test]
    fn lines_are_classified() {
        assert_eq!(line_kind("@@ -1 +1 @@"), LineKind::Hunk);
        assert_eq!(line_kind("+++ b/x"), LineKind::Header);
        assert_eq!(line_kind("--- a/x"), LineKind::Header);
        assert_eq!(line_kind("+added"), LineKind::Added);
        assert_eq!(line_kind("-removed"), LineKind::Removed);
        assert_eq!(line_kind(" context"), LineKind::Context);
        assert_eq!(line_kind("index 1..2"), LineKind::Header);
    }
}
