//! Where `agent start` puts an agent when the caller names no place: the
//! caller keeps the left half of its screen and the agents fill the right
//! half as two columns of equal rows (a master pane and a two-column stack).
//!
//! The plan is read from the screen's layout tree, so panes the person
//! closed or moved are taken as they are. It applies only when the caller's
//! pane is the left child of the screen's root split; any other layout
//! keeps the plain split to the right.

use serde_json::Value;

use super::daemon::Daemon;
use super::plan as request;

/// One placement: the pane to split, the side, and the ratios that make the
/// rows of the column equal once the new pane is there.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::cli) struct Tile {
    pub pane: String,
    pub direction: &'static str,
    /// `(split id, share of its first child)`.
    pub ratios: Vec<(String, f64)>,
}

fn is_split(node: &Value, direction: &str) -> bool {
    node["kind"] == "split" && node["direction"] == direction
}

fn leaves(node: &Value) -> usize {
    if node["kind"] == "split" { leaves(&node["first"]) + leaves(&node["second"]) } else { 1 }
}

/// A new row at the bottom of `column`.
fn row(column: &Value) -> Option<Tile> {
    let mut ratios = Vec::new();
    let mut node = column;
    while node["kind"] == "split" {
        if node["direction"] == "vertical"
            && let Some(id) = node["split_id"].as_str()
        {
            let first = leaves(&node["first"]) as f64;
            ratios.push((id.to_owned(), first / (leaves(node) + 1) as f64));
        }
        node = &node["second"];
    }
    Some(Tile { pane: node["pane_id"].as_str()?.to_owned(), direction: "down", ratios })
}

/// Where the next agent of the screen that shows `lead` goes; `None` when
/// the screen is not a lead pane on the left with agents on the right.
pub(in crate::cli) fn plan(snapshot: &Value, lead: &str) -> Option<Tile> {
    let root = snapshot["screens"]
        .as_array()?
        .iter()
        .map(|screen| &screen["layout"]["root"])
        .find(|root| is_split(root, "horizontal") && root["first"]["pane_id"] == lead)?;
    let stack = &root["second"];
    if stack["kind"] != "split" {
        // One agent so far: the second column.
        let pane = stack["pane_id"].as_str()?.to_owned();
        return Some(Tile { pane, direction: "right", ratios: Vec::new() });
    }
    if !is_split(stack, "horizontal") {
        return row(stack);
    }
    let (left, right) = (&stack["first"], &stack["second"]);
    row(if leaves(right) < leaves(left) { right } else { left })
}

/// Makes the rows of the column equal after the split. A ratio the session
/// refuses leaves that divider where it is.
pub(in crate::cli) fn settle<D: Daemon + ?Sized>(daemon: &D, pane: &str, tile: &Tile) {
    for (split, ratio) in &tile.ratios {
        let ratio = format!("{ratio:.4}");
        let words = ["pane", pane, "split", "ratio", "set", "--split", split, "--ratio", &ratio];
        if let Ok(set) = request(&words) {
            let _ = daemon.request(None, set);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Tile, plan};
    use serde_json::{Value, json};

    fn leaf(pane: &str) -> Value {
        json!({"kind": "leaf", "pane_id": pane})
    }

    fn split(id: &str, direction: &str, first: Value, second: Value) -> Value {
        json!({"kind": "split", "split_id": id, "direction": direction, "ratio": 0.5,
               "first": first, "second": second})
    }

    fn screen(root: Value) -> Value {
        json!({"screens": [{"layout": {"root": root}}]})
    }

    fn tile(pane: &str, direction: &'static str, ratios: &[(&str, f64)]) -> Option<Tile> {
        let ratios = ratios.iter().map(|(id, ratio)| ((*id).to_owned(), *ratio)).collect();
        Some(Tile { pane: pane.to_owned(), direction, ratios })
    }

    #[test]
    fn agents_fill_two_columns_of_equal_rows_right_of_the_lead() {
        // The lead alone, or not on the left: the plain split.
        assert_eq!(plan(&screen(leaf("lead")), "lead"), None);
        let other = split("s", "horizontal", leaf("x"), leaf("lead"));
        assert_eq!(plan(&screen(other), "lead"), None);
        // One agent: the second column.
        let one = split("s", "horizontal", leaf("lead"), leaf("a"));
        assert_eq!(plan(&screen(one), "lead"), tile("a", "right", &[]));
        // Two columns of one: a row under the left one.
        let columns = |left, right| {
            split("s", "horizontal", leaf("lead"), split("c", "horizontal", left, right))
        };
        assert_eq!(plan(&screen(columns(leaf("a"), leaf("b"))), "lead"), tile("a", "down", &[]));
        // The left column is longer: the right one gets the row.
        let left = split("l", "vertical", leaf("a"), leaf("c"));
        assert_eq!(plan(&screen(columns(left.clone(), leaf("b"))), "lead"), tile("b", "down", &[]));
        // Both have two: a third row on the left, each a third high.
        let right = split("r", "vertical", leaf("b"), leaf("d"));
        assert_eq!(
            plan(&screen(columns(left, right)), "lead"),
            tile("c", "down", &[("l", 1.0 / 3.0)])
        );
    }
}
