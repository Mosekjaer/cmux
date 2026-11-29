//! The changes view: the uncommitted changes of the workspace's repository.

use std::path::PathBuf;

use adw::prelude::*;
use gtk::glib;

use super::Window;
use crate::gitdiff::{self, Change, Changes, LineKind};

impl Window {
    /// Shows `git status` and the diff against HEAD for the directory of the
    /// focused terminal.
    pub(super) fn show_changes(&self) {
        let Some(directory) = self.focused_cwd().map(PathBuf::from) else {
            self.ui.toasts.add_toast(adw::Toast::new("Ingen terminal med en mappe er i fokus"));
            return;
        };
        let title = adw::WindowTitle::new("Ændringer", "");
        let refresh = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Læs igen")
            .build();
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        header.pack_start(&refresh);

        let files = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build();
        let files_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .width_request(280)
            .child(&files)
            .build();
        let text = gtk::TextView::builder()
            .editable(false)
            .cursor_visible(false)
            .monospace(true)
            .left_margin(10)
            .right_margin(10)
            .top_margin(8)
            .bottom_margin(8)
            .build();
        let buffer = text.buffer();
        buffer.create_tag(Some("added"), &[("foreground", &"#3fb950")]);
        buffer.create_tag(Some("removed"), &[("foreground", &"#f85149")]);
        buffer.create_tag(Some("hunk"), &[("foreground", &"#58a6ff")]);
        buffer.create_tag(Some("header"), &[("weight", &700)]);
        let text_scroll = gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).child(&text).build();
        let panes = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(&files_scroll)
            .end_child(&text_scroll)
            .resize_start_child(false)
            .shrink_start_child(false)
            .build();
        let empty = adw::StatusPage::builder().icon_name("emblem-ok-symbolic").build();
        let stack = gtk::Stack::new();
        stack.add_named(&panes, Some("changes"));
        stack.add_named(&empty, Some("empty"));

        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&stack));
        let dialog = adw::Dialog::builder()
            .title("Ændringer")
            .content_width(1100)
            .content_height(720)
            .child(&view)
            .build();

        // The changes last read, for the row that gets selected.
        let shown: std::rc::Rc<std::cell::RefCell<Vec<Change>>> = Default::default();
        let on_select = (shown.clone(), buffer.clone());
        files.connect_row_selected(move |_, row| {
            let (shown, buffer) = &on_select;
            let Some(index) = row.and_then(|row| usize::try_from(row.index()).ok()) else { return };
            if let Some(change) = shown.borrow().get(index) {
                fill_diff(buffer, change);
            }
        });

        let load = {
            let (files, stack, empty, title, buffer) =
                (files.clone(), stack.clone(), empty.clone(), title.clone(), buffer.clone());
            move || {
                let (results, results_rx) = async_channel::bounded(1);
                let directory = directory.clone();
                std::thread::spawn(move || {
                    let _ = results.send_blocking(gitdiff::read(&directory));
                });
                let (files, stack, empty, title, buffer, shown) = (
                    files.clone(),
                    stack.clone(),
                    empty.clone(),
                    title.clone(),
                    buffer.clone(),
                    shown.clone(),
                );
                glib::spawn_future_local(async move {
                    let Ok(result) = results_rx.recv().await else { return };
                    files.remove_all();
                    buffer.set_text("");
                    match result {
                        Ok(changes) => show(&changes, &files, &stack, &empty, &title, &shown),
                        Err(message) => {
                            shown.borrow_mut().clear();
                            title.set_subtitle("");
                            empty.set_icon_name(Some("dialog-warning-symbolic"));
                            empty.set_title("Kan ikke læse ændringer");
                            empty.set_description(Some(&message));
                            stack.set_visible_child_name("empty");
                        }
                    }
                });
            }
        };
        load();
        refresh.connect_clicked(move |_| load());
        dialog.present(Some(&self.ui.window));
    }
}

fn show(
    changes: &Changes,
    files: &gtk::ListBox,
    stack: &gtk::Stack,
    empty: &adw::StatusPage,
    title: &adw::WindowTitle,
    shown: &std::cell::RefCell<Vec<Change>>,
) {
    let root = super::shorten_home(&changes.root.display().to_string());
    title.set_subtitle(&if changes.branch.is_empty() {
        root
    } else {
        format!("{root} · {}", changes.branch)
    });
    *shown.borrow_mut() = changes.files.clone();
    if changes.files.is_empty() {
        empty.set_icon_name(Some("emblem-ok-symbolic"));
        empty.set_title("Ingen ændringer");
        empty.set_description(Some("Arbejdstræet svarer til HEAD."));
        stack.set_visible_child_name("empty");
        return;
    }
    for change in &changes.files {
        let status = gtk::Label::builder()
            .label(change.status.trim())
            .width_chars(2)
            .css_classes(["monospace", "dim-label"])
            .build();
        let path = gtk::Label::builder().label(&change.path).xalign(0.0).hexpand(true).build();
        path.set_ellipsize(gtk::pango::EllipsizeMode::Start);
        path.set_tooltip_text(Some(&change.path));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&status);
        row.append(&path);
        files.append(&row);
    }
    stack.set_visible_child_name("changes");
    files.select_row(files.row_at_index(0).as_ref());
}

fn fill_diff(buffer: &gtk::TextBuffer, change: &Change) {
    buffer.set_text("");
    if change.diff.is_empty() {
        buffer.set_text("Ingen tekstforskel at vise (binær eller stor fil, eller diffen blev afkortet).");
        return;
    }
    let mut end = buffer.end_iter();
    for line in change.diff.split_inclusive('\n') {
        let tag = match gitdiff::line_kind(line) {
            LineKind::Added => Some("added"),
            LineKind::Removed => Some("removed"),
            LineKind::Hunk => Some("hunk"),
            LineKind::Header => Some("header"),
            LineKind::Context => None,
        };
        match tag {
            Some(tag) => buffer.insert_with_tags_by_name(&mut end, line, &[tag]),
            None => buffer.insert(&mut end, line),
        }
    }
}
