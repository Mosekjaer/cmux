//! One terminal view.
//!
//! The session renders the terminal: it sends styled rows and a cursor, and
//! this widget paints them on a cell grid. No terminal emulator runs here, so
//! the picture cannot drift from the session's Ghostty state.

use std::cell::RefCell;
use std::rc::Rc;

use cmux::{
    InputModifier, MouseButton, ReadHistoryOptions, ReadScreenOptions, RenderCursor,
    RenderCursorStyle, RenderPatch, RenderRow, RenderRun, RenderSnapshot, RenderUnderline,
    SidebarInputOptions, SidebarViewItem, Size, TerminalAttachmentItem, TerminalId,
    TerminalKeysOptions, TerminalMouseKind, TerminalMouseOptions,
};
use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib, pango};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::backend::{Backend, TerminalLink};
use crate::keys;
use crate::search::{self, Match};

type Rgb = (f64, f64, f64);

const DEFAULT_FG: Rgb = (0.85, 0.85, 0.85);
const DEFAULT_BG: Rgb = (0.075, 0.08, 0.085);
/// Space between the widget edge and the cell grid, in pixels.
const PADDING: f64 = 4.0;
/// How long a new widget size must stand before the session hears of it.
const RESIZE_SETTLE: std::time::Duration = std::time::Duration::from_millis(40);

/// What a view shows: a terminal, or the session's sidebar plugin, which is
/// a terminal program without scrollback or mouse.
#[derive(Clone)]
enum Source {
    Terminal(TerminalId),
    Sidebar,
}

struct State {
    source: Source,
    backend: Backend,
    link: Option<TerminalLink>,
    size: Size,
    /// The size the widget last asked for, and a count of such requests.
    wanted: Size,
    wanted_serial: u64,
    rows: Vec<Vec<RenderRun>>,
    cursor: Option<RenderCursor>,
    fg: Rgb,
    bg: Rgb,
    cell_width: f64,
    cell_height: f64,
    font: pango::FontDescription,
    ended: Option<String>,
    /// Anchor and head of the local text selection, as (column, row) cells.
    selection: Option<((usize, usize), (usize, usize))>,
    pointer: (f64, f64),
    /// Rows of scrollback above the screen.
    scrollback: u64,
    /// Rows the view is scrolled back from the live bottom. The session does
    /// not scroll a row-rendered attachment, so the view pages through the
    /// scrollback itself.
    back: u64,
    /// Styled scrollback rows fetched for the scrolled view;
    /// `history_start` is the absolute row of the first.
    history: Vec<Vec<RenderRun>>,
    history_start: u64,
    history_loading: bool,
    /// Search matches by absolute row, oldest first, and the selected one.
    matches: Vec<Match>,
    current_match: Option<usize>,
}

#[derive(Clone)]
pub struct TerminalView {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<State>>,
}

impl TerminalView {
    pub fn new(backend: &Backend, id: TerminalId, font: &str, on_focus: Rc<dyn Fn(&str)>) -> Self {
        Self::build(backend, Source::Terminal(id), font, on_focus)
    }

    /// A view of the session's sidebar plugin.
    pub fn new_sidebar(backend: &Backend, font: &str) -> Self {
        Self::build(backend, Source::Sidebar, font, Rc::new(|_| {}))
    }

    fn build(backend: &Backend, source: Source, font: &str, on_focus: Rc<dyn Fn(&str)>) -> Self {
        let area = gtk::DrawingArea::builder()
            .hexpand(true)
            .vexpand(true)
            .focusable(true)
            .can_focus(true)
            .build();
        area.add_css_class("tm-terminal");

        let font = pango::FontDescription::from_string(font);
        let (cell_width, cell_height) = measure_cell(&area, &font);
        let state = Rc::new(RefCell::new(State {
            source,
            backend: backend.clone(),
            link: None,
            size: Size { cols: 0, rows: 0 },
            wanted: Size { cols: 0, rows: 0 },
            wanted_serial: 0,
            rows: Vec::new(),
            cursor: None,
            fg: DEFAULT_FG,
            bg: DEFAULT_BG,
            cell_width,
            cell_height,
            font,
            ended: None,
            selection: None,
            pointer: (0.0, 0.0),
            scrollback: 0,
            back: 0,
            history: Vec::new(),
            history_start: 0,
            history_loading: false,
            matches: Vec::new(),
            current_match: None,
        }));
        let view = Self { area, state };
        view.connect_draw();
        view.connect_resize();
        view.connect_input(on_focus);
        view
    }

    pub fn apply(&self, item: TerminalAttachmentItem) {
        match item {
            TerminalAttachmentItem::Snapshot { render, .. } => self.apply_snapshot(render),
            TerminalAttachmentItem::Patch { render, .. } => self.apply_patch(render),
            TerminalAttachmentItem::Scroll { .. } | TerminalAttachmentItem::Unknown { .. } => {}
        }
    }

    pub fn apply_sidebar(&self, item: SidebarViewItem) {
        match item {
            SidebarViewItem::Snapshot { render, .. } => self.apply_snapshot(render),
            SidebarViewItem::Patch { render, .. } => self.apply_patch(render),
            SidebarViewItem::Scroll { .. } | SidebarViewItem::Unknown { .. } => {}
        }
    }

    fn apply_snapshot(&self, render: RenderSnapshot) {
        let mut state = self.state.borrow_mut();
        state.size = render.size;
        state.fg = parse_color(render.default_fg.as_str()).unwrap_or(DEFAULT_FG);
        state.bg = parse_color(render.default_bg.as_str()).unwrap_or(DEFAULT_BG);
        state.rows = vec![Vec::new(); usize::from(render.size.rows)];
        state.put_rows(render.rows);
        state.cursor = Some(render.cursor);
        state.set_scrollback(u64::from(render.scrollback_rows));
        drop(state);
        self.load_history();
        self.area.queue_draw();
    }

    fn apply_patch(&self, render: RenderPatch) {
        let mut state = self.state.borrow_mut();
        if let Some(size) = render.size {
            state.size = size;
        }
        if let Some(rows) = render.scrollback_rows {
            state.set_scrollback(u64::from(rows));
        }
        if let Some(color) = render.default_fg.as_ref() {
            state.fg = parse_color(color.as_str()).unwrap_or(DEFAULT_FG);
        }
        if let Some(color) = render.default_bg.as_ref() {
            state.bg = parse_color(color.as_str()).unwrap_or(DEFAULT_BG);
        }
        let rows = usize::from(state.size.rows);
        if render.full_reset {
            state.rows = vec![Vec::new(); rows];
        } else {
            state.rows.resize(rows, Vec::new());
        }
        state.put_rows(render.rows);
        state.cursor = Some(render.cursor);
        drop(state);
        self.load_history();
        self.area.queue_draw();
    }

    /// Switches the font and asks the session for the grid that now fits.
    pub fn set_font(&self, font: &str) {
        let font = pango::FontDescription::from_string(font);
        let (cell_width, cell_height) = measure_cell(&self.area, &font);
        let mut state = self.state.borrow_mut();
        state.font = font;
        state.cell_width = cell_width;
        state.cell_height = cell_height;
        state.selection = None;
        drop(state);
        self.allocate(self.area.width(), self.area.height());
        self.area.queue_draw();
    }

    /// The grid this view currently asks the session for.
    pub fn size(&self) -> Size {
        self.state.borrow().size
    }

    /// The selected text, lines joined with newlines, or `None` without a selection.
    pub fn selection_text(&self) -> Option<String> {
        let state = self.state.borrow();
        let (start, end) = ordered(state.selection?);
        let mut lines = Vec::new();
        for row in start.1..=end.1 {
            let cells = row_cells(state.view_row(row));
            let from = if row == start.1 { start.0 } else { 0 };
            let to = if row == end.1 { end.0 + 1 } else { cells.len() };
            let line: String =
                cells.iter().skip(from).take(to.saturating_sub(from)).map(String::as_str).collect();
            lines.push(line.trim_end().to_owned());
        }
        Some(lines.join("\n")).filter(|text| !text.is_empty())
    }

    /// Searches the scrollback and the screen for `query`. `done` gets the
    /// number of matches and the position of the selected one (the newest).
    pub fn search(&self, query: &str, done: impl Fn(usize, Option<usize>) + 'static) {
        let query = query.to_owned();
        if query.is_empty() {
            self.clear_search();
            done(0, None);
            return;
        }
        let Some(id) = self.state.borrow().terminal() else {
            done(0, None);
            return;
        };
        let (results, results_rx) = async_channel::bounded(1);
        {
            let state = self.state.borrow();
            state.backend.run(move |client| {
                let terminal = client.current_session().terminal(id);
                // Scrollback comes newest page first; `next` is the first row
                // of the page, and the page before it ends there.
                let mut pages = Vec::new();
                let mut before = None;
                loop {
                    let page = terminal.read_history(ReadHistoryOptions {
                        before,
                        limit: Some(10_000),
                        styled: Some(false),
                    })?;
                    let (start, next) = (page.start, page.next);
                    pages.push(page);
                    match next {
                        Some(next) if next > 0 && start > 0 => before = Some(next),
                        _ => break,
                    }
                }
                let mut lines: Vec<String> = Vec::new();
                for page in pages.into_iter().rev() {
                    for row in page.rows {
                        lines.push(row.runs.iter().map(|run| run.text.as_str()).collect());
                    }
                }
                let scrollback = lines.len() as u64;
                let screen = terminal.read_screen(ReadScreenOptions)?;
                lines.extend(screen.text.lines().map(str::to_owned));
                let matches = search::find_all(lines.iter().map(String::as_str), &query);
                let _ = results.send_blocking((scrollback, matches));
                Ok(())
            });
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            let Ok((scrollback, matches)) = results_rx.recv().await else {
                return;
            };
            let count = matches.len();
            let current = count.checked_sub(1);
            {
                let mut state = this.state.borrow_mut();
                // Rows are numbered against the scrollback length read with them.
                let shift = state.scrollback as i64 - scrollback as i64;
                state.matches = matches
                    .into_iter()
                    .filter_map(|found| {
                        let row = u64::try_from(found.row as i64 + shift).ok()?;
                        Some(Match { row, ..found })
                    })
                    .collect();
                state.current_match = current;
            }
            this.show_current_match();
            done(count, current);
        });
    }

    /// Selects the next older (`older`) or newer match, wrapping around.
    /// Returns the selected position and the number of matches.
    pub fn search_step(&self, older: bool) -> Option<(usize, usize)> {
        let position = {
            let mut state = self.state.borrow_mut();
            let count = state.matches.len();
            if count == 0 {
                return None;
            }
            let current = state.current_match.unwrap_or(count - 1);
            let next = if older { (current + count - 1) % count } else { (current + 1) % count };
            state.current_match = Some(next);
            (next, count)
        };
        self.show_current_match();
        Some(position)
    }

    pub fn clear_search(&self) {
        let mut state = self.state.borrow_mut();
        state.matches.clear();
        state.current_match = None;
        drop(state);
        self.area.queue_draw();
    }

    /// Scrolls the view so the selected match is on screen.
    fn show_current_match(&self) {
        {
            let mut state = self.state.borrow_mut();
            let found = state.current_match.and_then(|index| state.matches.get(index)).copied();
            if let Some(found) = found {
                let rows = u64::from(state.size.rows);
                let top = state.view_top();
                if found.row < top || found.row >= top + rows {
                    let wanted = found.row.saturating_sub(rows / 2).min(state.scrollback);
                    state.back = state.scrollback - wanted;
                }
            }
        }
        self.load_history();
        self.area.queue_draw();
    }

    /// Scrolls the view by `delta` rows; negative moves back in history.
    pub fn scroll_by(&self, delta: i64) {
        {
            let mut state = self.state.borrow_mut();
            let back = (state.back as i64 - delta).clamp(0, state.scrollback as i64) as u64;
            if back == state.back {
                return;
            }
            state.back = back;
            state.selection = None;
        }
        self.load_history();
        self.area.queue_draw();
    }

    /// Returns the view to the live screen.
    fn snap_to_bottom(&self) {
        let mut state = self.state.borrow_mut();
        if state.back == 0 {
            return;
        }
        state.back = 0;
        state.selection = None;
        drop(state);
        self.area.queue_draw();
    }

    /// Fetches the scrollback rows the scrolled view needs. One request runs
    /// at a time; the result decides whether another is due.
    fn load_history(&self) {
        let (id, backend, top) = {
            let mut state = self.state.borrow_mut();
            if state.history_loading || !state.needs_history() {
                return;
            }
            let Some(id) = state.terminal() else { return };
            state.history_loading = true;
            (id, state.backend.clone(), state.view_top())
        };
        let (results, results_rx) = async_channel::bounded(1);
        backend.run(move |client| {
            let terminal = client.current_session().terminal(id);
            // Pages arrive newest first; keep reading until the view's top
            // row is covered.
            let mut pages = Vec::new();
            let mut before = None;
            let fetched = loop {
                let page = match terminal.read_history(ReadHistoryOptions {
                    before,
                    limit: Some(10_000),
                    styled: Some(true),
                }) {
                    Ok(page) => page,
                    Err(error) => break Err(error),
                };
                let (start, next) = (page.start, page.next);
                pages.push(page);
                match next {
                    Some(next) if start > top && next > 0 => before = Some(next),
                    _ => break Ok(start),
                }
            };
            match fetched {
                Ok(start) => {
                    let rows: Vec<Vec<RenderRun>> = pages
                        .into_iter()
                        .rev()
                        .flat_map(|page| page.rows.into_iter().map(|row| row.runs))
                        .collect();
                    let _ = results.send_blocking(Some((start, rows)));
                    Ok(())
                }
                Err(error) => {
                    let _ = results.send_blocking(None);
                    Err(error)
                }
            }
        });
        let this = self.clone();
        glib::spawn_future_local(async move {
            let fetched = results_rx.recv().await.ok().flatten();
            let retry = {
                let mut state = this.state.borrow_mut();
                state.history_loading = false;
                match fetched {
                    Some((start, rows)) => {
                        state.history_start = start;
                        state.history = rows;
                        // Output that arrived meanwhile makes the rows stale.
                        state.needs_history()
                            && state.history_start + state.history.len() as u64 != state.scrollback
                    }
                    None => false,
                }
            };
            this.area.queue_draw();
            if retry {
                this.load_history();
            }
        });
    }

    /// Marks the terminal as ended, unless the stream that ended is an older
    /// one than the view's current attachment (a reconnect replaced it).
    pub fn ended(&self, attachment: u64, error: Option<String>) {
        let mut state = self.state.borrow_mut();
        if state.link.as_ref().is_none_or(|link| link.serial != attachment) {
            return;
        }
        state.link = None;
        state.ended = Some(error.unwrap_or_else(|| "terminalen er lukket".to_owned()));
        drop(state);
        self.area.queue_draw();
    }

    /// Drops the stream so the next allocation attaches again. Used after the
    /// connection to the session was lost and re-established.
    /// Ends the attachment for good; the window is closing.
    pub fn release(&self) {
        self.state.borrow_mut().link = None;
    }

    pub fn detach(&self) {
        let mut state = self.state.borrow_mut();
        state.link = None;
        state.size = Size { cols: 0, rows: 0 };
        state.ended = None;
        drop(state);
        let (width, height) = (self.area.width(), self.area.height());
        if width > 0 && height > 0 {
            self.allocate(width, height);
        }
    }

    fn connect_draw(&self) {
        let state = self.state.clone();
        self.area.set_draw_func(move |area, cr, width, height| {
            let state = state.borrow();
            let focused = area.has_focus();
            let started = std::time::Instant::now();
            // A cairo error here only loses one frame; the next delta redraws.
            let _ = draw(&state, cr, width, height, focused);
            draw_stats(started.elapsed(), state.size);
        });
    }

    fn connect_resize(&self) {
        let view = self.clone();
        self.area.connect_resize(move |_, width, height| view.allocate(width, height));
    }

    fn allocate(&self, width: i32, height: i32) {
        let mut state = self.state.borrow_mut();
        if state.ended.is_some() {
            return;
        }
        let cols = ((f64::from(width) - 2.0 * PADDING) / state.cell_width).floor();
        let rows = ((f64::from(height) - 2.0 * PADDING) / state.cell_height).floor();
        if cols < 2.0 || rows < 1.0 {
            return;
        }
        let size = Size { cols: cols.min(1000.0) as u16, rows: rows.min(500.0) as u16 };
        match &state.link {
            Some(_) => {
                // A rebuilt layout passes through sizes it does not keep.
                // Only the size that is still wanted a moment later goes to
                // the session, so programs are not redrawn for each of them.
                state.wanted = size;
                state.wanted_serial += 1;
                let serial = state.wanted_serial;
                let view = self.clone();
                glib::timeout_add_local_once(RESIZE_SETTLE, move || {
                    let state = view.state.borrow();
                    if state.wanted_serial != serial || state.wanted == state.size {
                        return;
                    }
                    if let Some(link) = &state.link {
                        link.resize(state.wanted);
                    }
                });
            }
            None => {
                state.link = Some(match &state.source {
                    Source::Terminal(id) => state.backend.attach_terminal(id.clone(), size),
                    Source::Sidebar => state.backend.attach_sidebar(size),
                });
            }
        }
    }

    fn connect_input(&self, on_focus: Rc<dyn Fn(&str)>) {
        let input_method = gtk::IMMulticontext::new();
        input_method.set_client_widget(Some(&self.area));
        let this = self.clone();
        input_method.connect_commit(move |_, text| {
            this.snap_to_bottom();
            this.state.borrow().send_text(text.to_owned());
        });

        let key_controller = gtk::EventControllerKey::new();
        key_controller.set_im_context(Some(&input_method));
        let this = self.clone();
        key_controller.connect_key_pressed(move |_, key, _, modifiers| {
            let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
            // Ctrl+Shift+letter belongs to the window's shortcuts.
            if ctrl && shift && key.to_unicode().is_some_and(char::is_alphabetic) {
                return glib::Propagation::Proceed;
            }
            // Shift+PageUp/PageDown page through the scrollback.
            if shift && !ctrl && matches!(key, gdk::Key::Page_Up | gdk::Key::Page_Down) {
                let page = i64::from(this.state.borrow().size.rows.max(2)) - 1;
                this.scroll_by(if key == gdk::Key::Page_Up { -page } else { page });
                return glib::Propagation::Stop;
            }
            let Some(chord) = keys::chord(key, modifiers) else {
                return glib::Propagation::Proceed;
            };
            this.snap_to_bottom();
            this.state.borrow().send_chord(chord);
            glib::Propagation::Stop
        });
        self.area.add_controller(key_controller);

        let focus_controller = gtk::EventControllerFocus::new();
        let area = self.area.clone();
        let state = self.state.clone();
        let method = input_method.clone();
        focus_controller.connect_enter(move |_| {
            method.focus_in();
            area.queue_draw();
            if let Some(id) = state.borrow().terminal() {
                on_focus(id.as_str());
            }
        });
        let area = self.area.clone();
        focus_controller.connect_leave(move |_| {
            input_method.focus_out();
            area.queue_draw();
        });
        self.area.add_controller(focus_controller);

        let motion = gtk::EventControllerMotion::new();
        let state = self.state.clone();
        motion.connect_motion(move |_, x, y| {
            state.borrow_mut().pointer = (x, y);
        });
        self.area.add_controller(motion);

        // A drag selects text locally; a press without movement is a click
        // for the program in the terminal (htop, vim with mouse support).
        let drag = gtk::GestureDrag::builder().button(gdk::BUTTON_PRIMARY).build();
        let area = self.area.clone();
        let state = self.state.clone();
        drag.connect_drag_begin(move |_, x, y| {
            area.grab_focus();
            let mut state = state.borrow_mut();
            let cell = state.cell_at(x, y);
            state.selection = Some((cell, cell));
            area.queue_draw();
        });
        let area = self.area.clone();
        let state = self.state.clone();
        drag.connect_drag_update(move |gesture, dx, dy| {
            let Some((x, y)) = gesture.start_point() else { return };
            let mut state = state.borrow_mut();
            let head = state.cell_at(x + dx, y + dy);
            if let Some(selection) = state.selection.as_mut() {
                selection.1 = head;
            }
            area.queue_draw();
        });
        let area = self.area.clone();
        let state = self.state.clone();
        drag.connect_drag_end(move |gesture, _, _| {
            let mut state = state.borrow_mut();
            let Some((anchor, head)) = state.selection else { return };
            if anchor != head {
                return;
            }
            state.selection = None;
            area.queue_draw();
            let modifiers = input_modifiers(gesture.current_event_state());
            state.send_mouse(TerminalMouseKind::Down, anchor, Some(MouseButton::Left), None, &modifiers);
            state.send_mouse(TerminalMouseKind::Up, anchor, Some(MouseButton::Left), None, &modifiers);
        });
        self.area.add_controller(drag);

        let menu = gio::Menu::new();
        let clipboard = gio::Menu::new();
        clipboard.append(Some("Kopiér"), Some("win.copy"));
        clipboard.append(Some("Indsæt"), Some("win.paste"));
        menu.append_section(None, &clipboard);
        let layout = gio::Menu::new();
        layout.append(Some("Split højre"), Some("win.split-right"));
        layout.append(Some("Split ned"), Some("win.split-down"));
        layout.append(Some("Ny fane"), Some("win.new-tab"));
        layout.append(Some("Luk fane"), Some("win.close-tab"));
        menu.append_section(None, &layout);
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.set_parent(&self.area);
        popover.set_has_arrow(false);
        popover.set_halign(gtk::Align::Start);
        let secondary = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let area = self.area.clone();
        secondary.connect_pressed(move |_, _, x, y| {
            area.grab_focus();
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            popover.popup();
        });
        self.area.add_controller(secondary);

        let scroll = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
        );
        let this = self.clone();
        scroll.connect_scroll(move |controller, _, dy| {
            let delta_rows = (dy * 3.0).round() as i32;
            if delta_rows == 0 {
                return glib::Propagation::Proceed;
            }
            let modifiers = controller.current_event_state();
            let state = this.state.borrow();
            // With scrollback the wheel pages through it, and Shift forces
            // that. Without (a full-screen program), the session passes the
            // wheel to the program.
            if state.scrollback > 0 || modifiers.contains(gdk::ModifierType::SHIFT_MASK) {
                drop(state);
                this.scroll_by(i64::from(delta_rows));
                return glib::Propagation::Stop;
            }
            let cell = state.cell_at(state.pointer.0, state.pointer.1);
            let modifiers = input_modifiers(modifiers);
            // One report per notch: the program decides how far that scrolls.
            let notch = delta_rows.signum();
            state.send_mouse(TerminalMouseKind::Wheel, cell, None, Some(notch), &modifiers);
            glib::Propagation::Stop
        });
        self.area.add_controller(scroll);
    }
}

impl State {
    fn cell_at(&self, x: f64, y: f64) -> (usize, usize) {
        let max_col = usize::from(self.size.cols).saturating_sub(1);
        let max_row = usize::from(self.size.rows).saturating_sub(1);
        let col = ((x - PADDING) / self.cell_width).floor().max(0.0) as usize;
        let row = ((y - PADDING) / self.cell_height).floor().max(0.0) as usize;
        (col.min(max_col), row.min(max_row))
    }

    fn send_mouse(
        &self,
        kind: TerminalMouseKind,
        cell: (usize, usize),
        button: Option<MouseButton>,
        delta_rows: Option<i32>,
        modifiers: &[InputModifier],
    ) {
        // A sidebar plugin gets no mouse input.
        let Some(id) = self.terminal() else { return };
        let options = TerminalMouseOptions {
            kind,
            row: cell.1 as u16,
            column: cell.0 as u16,
            button,
            delta_rows,
            modifiers: modifiers.to_vec(),
        };
        self.backend.run(move |client| {
            client.current_session().terminal(id).mouse(options).map(drop)
        });
    }

    fn terminal(&self) -> Option<TerminalId> {
        match &self.source {
            Source::Terminal(id) => Some(id.clone()),
            Source::Sidebar => None,
        }
    }

    /// Sends typed text to the program in the view.
    fn send_text(&self, text: String) {
        match self.terminal() {
            Some(id) => self.backend.run(move |client| {
                client.current_session().terminal(id).write_text(text).map(drop)
            }),
            None => self.send_sidebar(text.into_bytes()),
        }
    }

    /// Sends a named key chord. A terminal's session encodes it for the
    /// terminal's modes; the sidebar plugin takes bytes, encoded here.
    fn send_chord(&self, chord: String) {
        match self.terminal() {
            Some(id) => self.backend.run(move |client| {
                client
                    .current_session()
                    .terminal(id)
                    .keys(TerminalKeysOptions { keys: vec![chord] })
                    .map(drop)
            }),
            None => {
                if let Some(bytes) = keys::bytes(&chord) {
                    self.send_sidebar(bytes);
                }
            }
        }
    }

    fn send_sidebar(&self, data: Vec<u8>) {
        self.backend.run(move |client| {
            client
                .current_session()
                .current_sidebar_view()
                .input(SidebarInputOptions { data })
                .map(drop)
        });
    }

    /// The absolute row shown on the view's first line.
    fn view_top(&self) -> u64 {
        self.scrollback - self.back
    }

    /// Records the scrollback length. A scrolled view keeps showing the same
    /// rows while new output arrives below it.
    fn set_scrollback(&mut self, rows: u64) {
        // The sidebar plugin's history cannot be read, so it has none here.
        let rows = if self.terminal().is_some() { rows } else { 0 };
        if self.back > 0 && rows > self.scrollback {
            self.back += rows - self.scrollback;
        }
        self.scrollback = rows;
        self.back = self.back.min(rows);
    }

    /// The runs on view line `line`: a scrollback row while scrolled back
    /// (empty until it is fetched), else a row of the live screen.
    fn view_row(&self, line: usize) -> &[RenderRun] {
        let row = self.view_top() + line as u64;
        let runs = match row.checked_sub(self.scrollback) {
            Some(screen) => self.rows.get(screen as usize),
            None => row.checked_sub(self.history_start).and_then(|at| self.history.get(at as usize)),
        };
        runs.map_or(&[][..], Vec::as_slice)
    }

    /// Whether the fetched scrollback lacks rows the scrolled view shows.
    fn needs_history(&self) -> bool {
        self.back > 0
            && (self.view_top() < self.history_start
                || self.history_start + self.history.len() as u64 != self.scrollback)
    }

    fn put_rows(&mut self, rows: Vec<RenderRow>) {
        for row in rows {
            if let Some(slot) = self.rows.get_mut(usize::from(row.row)) {
                *slot = row.runs;
            }
        }
    }
}

/// Development aid: with `LIMUX_DRAW_STATS` set, prints the mean and the
/// slowest draw time for every 30 frames.
fn draw_stats(elapsed: std::time::Duration, size: Size) {
    use std::cell::RefCell;
    thread_local! {
        static ENABLED: bool = std::env::var_os("LIMUX_DRAW_STATS").is_some();
        static FRAMES: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    }
    if !ENABLED.with(|enabled| *enabled) {
        return;
    }
    FRAMES.with(|frames| {
        let mut frames = frames.borrow_mut();
        frames.push(elapsed.as_secs_f64() * 1000.0);
        if frames.len() == 30 {
            let mean = frames.iter().sum::<f64>() / 30.0;
            let worst = frames.iter().copied().fold(0.0, f64::max);
            eprintln!(
                "limux: draw {}x{}: mean {mean:.2} ms, worst {worst:.2} ms over 30 frames",
                size.cols, size.rows
            );
            frames.clear();
        }
    });
}

fn measure_cell(area: &gtk::DrawingArea, font: &pango::FontDescription) -> (f64, f64) {
    const SAMPLE: &str = "MMMMMMMMMMMMMMMMMMMM";
    let layout = area.create_pango_layout(Some(SAMPLE));
    layout.set_font_description(Some(font));
    let (width, height) = layout.size();
    let scale = f64::from(pango::SCALE);
    let cell_width = f64::from(width) / scale / SAMPLE.len() as f64;
    let cell_height = (f64::from(height) / scale).ceil();
    (cell_width.max(1.0), cell_height.max(1.0))
}

fn parse_color(value: &str) -> Option<Rgb> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let channel = |index: usize| {
        u8::from_str_radix(hex.get(index..index + 2)?, 16).ok().map(|v| f64::from(v) / 255.0)
    };
    Some((channel(0)?, channel(2)?, channel(4)?))
}

/// Selection endpoints in reading order.
fn ordered((a, b): ((usize, usize), (usize, usize))) -> ((usize, usize), (usize, usize)) {
    if (a.1, a.0) <= (b.1, b.0) { (a, b) } else { (b, a) }
}

/// One string per grid column. A wide grapheme owns its first column and
/// leaves the following ones empty, so columns index the grid directly.
fn row_cells(runs: &[RenderRun]) -> Vec<String> {
    let mut cells = Vec::new();
    for run in runs {
        let target = cells.len() + run_columns(run);
        for grapheme in run.text.graphemes(true) {
            let width = UnicodeWidthStr::width(grapheme).max(1);
            cells.push(grapheme.to_owned());
            cells.extend(std::iter::repeat_n(String::new(), width - 1));
        }
        cells.resize(target, String::new());
    }
    cells
}

fn run_columns(run: &RenderRun) -> usize {
    run.width_hint.map_or_else(|| UnicodeWidthStr::width(run.text.as_str()), usize::from)
}

fn draw(
    state: &State,
    cr: &cairo::Context,
    width: i32,
    height: i32,
    focused: bool,
) -> Result<(), cairo::Error> {
    let (cell_width, cell_height) = (state.cell_width, state.cell_height);
    cr.set_source_rgb(state.bg.0, state.bg.1, state.bg.2);
    cr.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
    cr.fill()?;
    cr.translate(PADDING, PADDING);

    let layout = pangocairo::functions::create_layout(cr);
    let mut bold = state.font.clone();
    bold.set_weight(pango::Weight::Bold);
    let mut italic = state.font.clone();
    italic.set_style(pango::Style::Italic);
    let mut bold_italic = bold.clone();
    bold_italic.set_style(pango::Style::Italic);

    for row_index in 0..usize::from(state.size.rows) {
        let runs = state.view_row(row_index);
        let y = row_index as f64 * cell_height;
        let mut column = 0usize;
        for run in runs {
            let columns = run_columns(run);
            let x = column as f64 * cell_width;
            let run_width = columns as f64 * cell_width;
            column += columns;

            let mut fg = run.fg.as_ref().and_then(|c| parse_color(c.as_str())).unwrap_or(state.fg);
            let mut bg = run.bg.as_ref().and_then(|c| parse_color(c.as_str()));
            if run.has_attr(RenderRun::ATTR_INVERSE) {
                let previous_fg = fg;
                fg = bg.unwrap_or(state.bg);
                bg = Some(previous_fg);
            }
            if let Some(bg) = bg {
                cr.set_source_rgb(bg.0, bg.1, bg.2);
                cr.rectangle(x, y, run_width, cell_height);
                cr.fill()?;
            }
            if run.has_attr(RenderRun::ATTR_INVISIBLE) || run.text.trim().is_empty() {
                draw_decorations(cr, run, fg, x, y, run_width, cell_height)?;
                continue;
            }
            let alpha = if run.has_attr(RenderRun::ATTR_FAINT) { 0.6 } else { 1.0 };
            cr.set_source_rgba(fg.0, fg.1, fg.2, alpha);
            let font = match (run.has_attr(RenderRun::ATTR_BOLD), run.has_attr(RenderRun::ATTR_ITALIC)) {
                (true, true) => &bold_italic,
                (true, false) => &bold,
                (false, true) => &italic,
                (false, false) => &state.font,
            };
            layout.set_font_description(Some(font));
            // One layout per run is the fast path. It is only correct when the
            // font's advance matches the grid, which bold faces and fallback
            // fonts do not always do, so the measured width decides.
            let fits = run.text.is_ascii() && {
                layout.set_text(&run.text);
                let measured = f64::from(layout.size().0) / f64::from(pango::SCALE);
                (measured - run_width).abs() < 0.5
            };
            if fits {
                cr.move_to(x, y);
                pangocairo::functions::show_layout(cr, &layout);
            } else {
                let mut offset = 0usize;
                for grapheme in run.text.graphemes(true) {
                    if !grapheme.trim().is_empty() {
                        layout.set_text(grapheme);
                        cr.move_to(x + offset as f64 * cell_width, y);
                        pangocairo::functions::show_layout(cr, &layout);
                    }
                    offset += UnicodeWidthStr::width(grapheme).max(1);
                }
            }
            draw_decorations(cr, run, fg, x, y, run_width, cell_height)?;
        }
    }

    if let Some(selection) = state.selection.filter(|(anchor, head)| anchor != head) {
        let (start, end) = ordered(selection);
        cr.set_source_rgba(0.35, 0.55, 0.95, 0.35);
        for row in start.1..=end.1 {
            let from = if row == start.1 { start.0 } else { 0 };
            let to = if row == end.1 { end.0 + 1 } else { usize::from(state.size.cols) };
            cr.rectangle(
                from as f64 * cell_width,
                row as f64 * cell_height,
                to.saturating_sub(from) as f64 * cell_width,
                cell_height,
            );
        }
        cr.fill()?;
    }

    let top = state.view_top();
    for (index, found) in state.matches.iter().enumerate() {
        let Some(row) = found.row.checked_sub(top).filter(|row| *row < u64::from(state.size.rows))
        else {
            continue;
        };
        if state.current_match == Some(index) {
            cr.set_source_rgba(1.0, 0.6, 0.1, 0.6);
        } else {
            cr.set_source_rgba(1.0, 0.85, 0.2, 0.3);
        }
        cr.rectangle(
            found.col as f64 * cell_width,
            row as f64 * cell_height,
            found.len as f64 * cell_width,
            cell_height,
        );
        cr.fill()?;
    }

    // The cursor belongs to the live screen and moves down with it.
    let cursor = state.cursor.as_ref().filter(|cursor| {
        cursor.visible && u64::from(cursor.y) + state.back < u64::from(state.size.rows)
    });
    if let Some(cursor) = cursor {
        let color = cursor.color.as_ref().and_then(|c| parse_color(c.as_str())).unwrap_or(state.fg);
        let x = f64::from(cursor.x) * cell_width;
        let y = (u64::from(cursor.y) + state.back) as f64 * cell_height;
        cr.set_source_rgba(color.0, color.1, color.2, 0.75);
        if !focused {
            cr.set_line_width(1.0);
            cr.rectangle(x + 0.5, y + 0.5, cell_width - 1.0, cell_height - 1.0);
            cr.stroke()?;
        } else {
            match cursor.style {
                RenderCursorStyle::Block => cr.rectangle(x, y, cell_width, cell_height),
                RenderCursorStyle::Underline => cr.rectangle(x, y + cell_height - 2.0, cell_width, 2.0),
                RenderCursorStyle::Bar => cr.rectangle(x, y, 2.0, cell_height),
            }
            cr.fill()?;
        }
    }

    if let Some(message) = &state.ended {
        // A bar along the bottom edge, so it never covers the last output.
        cr.translate(-PADDING, -PADDING);
        let top = f64::from(height) - cell_height - 8.0;
        cr.set_source_rgb(0.16, 0.12, 0.08);
        cr.rectangle(0.0, top, f64::from(width), cell_height + 8.0);
        cr.fill()?;
        cr.set_source_rgb(0.95, 0.6, 0.3);
        layout.set_font_description(Some(&state.font));
        layout.set_text(message);
        cr.move_to(6.0, top + 4.0);
        pangocairo::functions::show_layout(cr, &layout);
    }
    Ok(())
}

fn draw_decorations(
    cr: &cairo::Context,
    run: &RenderRun,
    fg: Rgb,
    x: f64,
    y: f64,
    width: f64,
    cell_height: f64,
) -> Result<(), cairo::Error> {
    if run.underline.is_none() && !run.has_attr(RenderRun::ATTR_STRIKETHROUGH) {
        return Ok(());
    }
    cr.set_source_rgb(fg.0, fg.1, fg.2);
    cr.set_line_width(1.0);
    if let Some(underline) = run.underline {
        let line_y = y + cell_height - 1.5;
        match underline {
            RenderUnderline::Dotted => cr.set_dash(&[1.0, 2.0], 0.0),
            RenderUnderline::Dashed => cr.set_dash(&[4.0, 2.0], 0.0),
            RenderUnderline::Single | RenderUnderline::Double | RenderUnderline::Curly => {
                cr.set_dash(&[], 0.0);
            }
        }
        cr.move_to(x, line_y);
        cr.line_to(x + width, line_y);
        cr.stroke()?;
        if underline == RenderUnderline::Double {
            cr.move_to(x, line_y - 2.0);
            cr.line_to(x + width, line_y - 2.0);
            cr.stroke()?;
        }
        cr.set_dash(&[], 0.0);
    }
    if run.has_attr(RenderRun::ATTR_STRIKETHROUGH) {
        let line_y = y + cell_height / 2.0;
        cr.move_to(x, line_y);
        cr.line_to(x + width, line_y);
        cr.stroke()?;
    }
    Ok(())
}

/// Modifier names for pointer input, in the session's vocabulary.
fn input_modifiers(state: gdk::ModifierType) -> Vec<InputModifier> {
    let mut modifiers = Vec::new();
    if state.contains(gdk::ModifierType::SHIFT_MASK) {
        modifiers.push(InputModifier::Shift);
    }
    if state.contains(gdk::ModifierType::CONTROL_MASK) {
        modifiers.push(InputModifier::Control);
    }
    if state.contains(gdk::ModifierType::ALT_MASK) {
        modifiers.push(InputModifier::Alt);
    }
    modifiers
}
