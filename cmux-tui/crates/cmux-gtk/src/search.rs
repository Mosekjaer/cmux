//! Text search over terminal rows.
//!
//! Rows are addressed absolutely: scrollback row 0 is the oldest line, and
//! the screen's rows follow the scrollback. Columns are grid cells, so a wide
//! character counts as two.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub row: u64,
    pub col: usize,
    pub len: usize,
}

/// The grid cells of a line of text: one entry per column, empty for the
/// second column of a wide character.
pub fn cells(text: &str) -> Vec<String> {
    let mut cells = Vec::new();
    for grapheme in text.graphemes(true) {
        let width = UnicodeWidthStr::width(grapheme).max(1);
        cells.push(grapheme.to_owned());
        cells.extend(std::iter::repeat_n(String::new(), width - 1));
    }
    cells
}

/// Every occurrence of `needle` (already lower-cased, not empty) in a row,
/// ignoring case, as (first column, columns).
pub fn find(cells: &[String], needle: &str) -> Vec<(usize, usize)> {
    let mut haystack = String::new();
    // The cell each byte of the lower-cased haystack came from.
    let mut origin = Vec::new();
    for (index, cell) in cells.iter().enumerate() {
        let lower = cell.to_lowercase();
        origin.extend(std::iter::repeat_n(index, lower.len()));
        haystack.push_str(&lower);
    }
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = haystack[from..].find(needle) {
        let start = from + at;
        let end = start + needle.len();
        let first = origin[start];
        let last = origin[end - 1];
        // A wide character's second column belongs to the match as well.
        let after = cells[last + 1..].iter().take_while(|cell| cell.is_empty()).count();
        found.push((first, last - first + 1 + after));
        from = end;
    }
    found
}

/// The matches of `query` in `rows`, where `rows[i]` is absolute row `i`.
pub fn find_all<'a>(rows: impl Iterator<Item = &'a str>, query: &str) -> Vec<Match> {
    let needle = query.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for (row, text) in rows.enumerate() {
        for (col, len) in find(&cells(text), &needle) {
            matches.push(Match { row: row as u64, col, len });
        }
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::{Match, cells, find, find_all};

    #[test]
    fn finds_every_occurrence_ignoring_case() {
        assert_eq!(find(&cells("Foo bar foo"), "foo"), vec![(0, 3), (8, 3)]);
        assert_eq!(find(&cells("aaaa"), "aa"), vec![(0, 2), (2, 2)]);
        assert!(find(&cells("bar"), "foo").is_empty());
    }

    #[test]
    fn wide_characters_count_two_columns() {
        // "日本" occupies columns 0..4, so "x" sits in column 4.
        assert_eq!(find(&cells("日本x"), "x"), vec![(4, 1)]);
        assert_eq!(find(&cells("a日b"), "日"), vec![(1, 2)]);
    }

    #[test]
    fn rows_are_numbered_from_the_oldest() {
        let rows = ["one", "two", "one two"];
        assert_eq!(
            find_all(rows.into_iter(), "TWO"),
            vec![Match { row: 1, col: 0, len: 3 }, Match { row: 2, col: 4, len: 3 }]
        );
        assert!(find_all(rows.into_iter(), "").is_empty());
    }
}
