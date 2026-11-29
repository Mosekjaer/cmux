//! Command palette: every window action and every workspace, by typing.

use adw::prelude::*;
use gtk::glib;

pub struct Entry {
    pub label: String,
    /// Shortcut shown on the right, already formatted for reading.
    pub shortcut: String,
    pub run: Box<dyn Fn()>,
}

/// True when every character of `query` appears in `text` in order,
/// ignoring case. An empty query matches everything.
pub fn matches(query: &str, text: &str) -> bool {
    let mut haystack = text.chars().flat_map(char::to_lowercase);
    query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .all(|needle| haystack.any(|c| c == needle))
}

pub fn present(parent: &adw::ApplicationWindow, entries: Vec<Entry>) {
    let search = gtk::SearchEntry::builder().placeholder_text("Kommando eller workspace").build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Browse)
        .css_classes(["boxed-list"])
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(380)
        .child(&list)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content.append(&search);
    content.append(&scroll);
    let dialog = adw::Dialog::builder().content_width(520).child(&content).build();

    let entries = std::rc::Rc::new(entries);
    for (index, entry) in entries.iter().enumerate() {
        let label = gtk::Label::builder().label(&entry.label).xalign(0.0).hexpand(true).build();
        let shortcut = gtk::Label::builder().label(&entry.shortcut).css_classes(["dim-label"]).build();
        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row_box.set_margin_top(8);
        row_box.set_margin_bottom(8);
        row_box.set_margin_start(10);
        row_box.set_margin_end(10);
        row_box.append(&label);
        row_box.append(&shortcut);
        let row = gtk::ListBoxRow::builder().child(&row_box).name(index.to_string()).build();
        list.append(&row);
    }

    let filter_entries = entries.clone();
    let filter_search = search.clone();
    list.set_filter_func(move |row| {
        let index: usize = row.widget_name().parse().unwrap_or(usize::MAX);
        filter_entries
            .get(index)
            .is_some_and(|entry| matches(filter_search.text().as_str(), &entry.label))
    });

    let select_first = {
        let list = list.clone();
        move || {
            let mut index = 0;
            while let Some(row) = list.row_at_index(index) {
                if row.is_child_visible() {
                    list.select_row(Some(&row));
                    return;
                }
                index += 1;
            }
            list.unselect_all();
        }
    };

    let changed_list = list.clone();
    let changed_select = select_first.clone();
    search.connect_search_changed(move |_| {
        changed_list.invalidate_filter();
        // Visibility of the rows settles on the next layout pass.
        let select = changed_select.clone();
        glib::idle_add_local_once(move || select());
    });

    let run = {
        let dialog = dialog.clone();
        let entries = entries.clone();
        move |row: &gtk::ListBoxRow| {
            let index: usize = row.widget_name().parse().unwrap_or(usize::MAX);
            dialog.close();
            if let Some(entry) = entries.get(index) {
                (entry.run)();
            }
        }
    };
    let activate_list = list.clone();
    let activate_run = run.clone();
    let activate_entries = entries.clone();
    search.connect_activate(move |search| {
        // The filter and the selection follow the text with a delay, so Enter
        // right after typing must not trust a selection made for older text.
        let text = search.text();
        let shown = |row: &gtk::ListBoxRow| {
            let index: usize = row.widget_name().parse().unwrap_or(usize::MAX);
            activate_entries.get(index).is_some_and(|entry| matches(text.as_str(), &entry.label))
        };
        let first = || (0..).map_while(|index| activate_list.row_at_index(index)).find(|row| shown(row));
        if let Some(row) = activate_list.selected_row().filter(|row| shown(row)).or_else(first) {
            activate_run(&row);
        }
    });
    list.connect_row_activated(move |_, row| run(row));

    // Arrow keys move the selection while the text field keeps the keyboard.
    let keys = gtk::EventControllerKey::new();
    let key_list = list.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        let step = match key {
            gtk::gdk::Key::Down => 1,
            gtk::gdk::Key::Up => -1,
            _ => return glib::Propagation::Proceed,
        };
        let mut index = key_list.selected_row().map_or(-1, |row| row.index());
        loop {
            index += step;
            match key_list.row_at_index(index) {
                Some(row) if row.is_child_visible() => {
                    key_list.select_row(Some(&row));
                    break;
                }
                Some(_) => {}
                None => break,
            }
        }
        glib::Propagation::Stop
    });
    search.add_controller(keys);

    dialog.present(Some(parent));
    search.grab_focus();
    glib::idle_add_local_once(move || select_first());
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn subsequence_match_ignores_case_and_spaces() {
        assert!(matches("", "Split højre"));
        assert!(matches("sph", "Split højre"));
        assert!(matches("SPLIT h", "Split højre"));
        assert!(matches("kno", "Gå til workspace: knotdock-web"));
        assert!(!matches("hs", "Split højre"));
        assert!(!matches("x", "Split højre"));
    }
}
