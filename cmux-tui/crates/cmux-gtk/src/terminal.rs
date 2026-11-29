//! One terminal view.
//!
//! The session renders the terminal: it sends styled rows and a cursor, and
//! this widget paints them on a cell grid. No terminal emulator runs here, so
//! the picture cannot drift from the session's Ghostty state.

use std::cell::RefCell;
use std::rc::Rc;

use cmux::{
    InputModifier, MouseButton, RenderCursor, RenderCursorStyle, RenderRow, RenderRun,
    RenderUnderline, Size, TerminalAttachmentItem, TerminalId, TerminalKeysOptions,
    TerminalMouseKind, TerminalMouseOptions,
};
use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib, pango};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::backend::{Backend, TerminalLink};
use crate::keys;

type Rgb = (f64, f64, f64);

const DEFAULT_FG: Rgb = (0.85, 0.85, 0.85);
const DEFAULT_BG: Rgb = (0.075, 0.08, 0.085);
/// Space between the widget edge and the cell grid, in pixels.
const PADDING: f64 = 4.0;

struct State {
    id: TerminalId,
    backend: Backend,
    link: Option<TerminalLink>,
    size: Size,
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
}

#[derive(Clone)]
pub struct TerminalView {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<State>>,
}

impl TerminalView {
    pub fn new(backend: &Backend, id: TerminalId, font: &str, on_focus: Rc<dyn Fn(&str)>) -> Self {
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
            id,
            backend: backend.clone(),
            link: None,
            size: Size { cols: 0, rows: 0 },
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
        }));
        let view = Self { area, state };
        view.connect_draw();
        view.connect_resize();
        view.connect_input(on_focus);
        view
    }

    pub fn apply(&self, item: TerminalAttachmentItem) {
        let mut state = self.state.borrow_mut();
        match item {
            TerminalAttachmentItem::Snapshot { render, .. } => {
                state.size = render.size;
                state.fg = parse_color(render.default_fg.as_str()).unwrap_or(DEFAULT_FG);
                state.bg = parse_color(render.default_bg.as_str()).unwrap_or(DEFAULT_BG);
                state.rows = vec![Vec::new(); usize::from(render.size.rows)];
                state.put_rows(render.rows);
                state.cursor = Some(render.cursor);
            }
            TerminalAttachmentItem::Patch { render, .. } => {
                if let Some(size) = render.size {
                    state.size = size;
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
            }
            TerminalAttachmentItem::Scroll { .. } | TerminalAttachmentItem::Unknown { .. } => {}
        }
        drop(state);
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
            let cells = row_cells(state.rows.get(row).map_or(&[][..], Vec::as_slice));
            let from = if row == start.1 { start.0 } else { 0 };
            let to = if row == end.1 { end.0 + 1 } else { cells.len() };
            let line: String =
                cells.iter().skip(from).take(to.saturating_sub(from)).map(String::as_str).collect();
            lines.push(line.trim_end().to_owned());
        }
        Some(lines.join("\n")).filter(|text| !text.is_empty())
    }

    pub fn ended(&self, error: Option<String>) {
        let mut state = self.state.borrow_mut();
        state.link = None;
        state.ended = Some(error.unwrap_or_else(|| "terminalen er lukket".to_owned()));
        drop(state);
        self.area.queue_draw();
    }

    /// Drops the stream so the next allocation attaches again. Used after the
    /// connection to the session was lost and re-established.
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
            // A cairo error here only loses one frame; the next delta redraws.
            let _ = draw(&state, cr, width, height, focused);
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
            Some(link) => {
                if size != state.size {
                    link.resize(size);
                }
            }
            None => {
                state.link = Some(state.backend.attach_terminal(state.id.clone(), size));
            }
        }
    }

    fn connect_input(&self, on_focus: Rc<dyn Fn(&str)>) {
        let input_method = gtk::IMMulticontext::new();
        input_method.set_client_widget(Some(&self.area));
        let state = self.state.clone();
        input_method.connect_commit(move |_, text| {
            let state = state.borrow();
            let id = state.id.clone();
            let text = text.to_owned();
            state.backend.run(move |client| {
                client.current_session().terminal(id).write_text(text).map(drop)
            });
        });

        let key_controller = gtk::EventControllerKey::new();
        key_controller.set_im_context(Some(&input_method));
        let state = self.state.clone();
        key_controller.connect_key_pressed(move |_, key, _, modifiers| {
            let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
            // Ctrl+Shift+letter belongs to the window's shortcuts.
            if ctrl && shift && key.to_unicode().is_some_and(char::is_alphabetic) {
                return glib::Propagation::Proceed;
            }
            let Some(chord) = keys::chord(key, modifiers) else {
                return glib::Propagation::Proceed;
            };
            let state = state.borrow();
            let id = state.id.clone();
            state.backend.run(move |client| {
                client
                    .current_session()
                    .terminal(id)
                    .keys(TerminalKeysOptions { keys: vec![chord] })
                    .map(drop)
            });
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
            let id = state.borrow().id.as_str().to_owned();
            on_focus(&id);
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
        let state = self.state.clone();
        scroll.connect_scroll(move |controller, _, dy| {
            let delta_rows = (dy * 3.0).round() as i32;
            if delta_rows == 0 {
                return glib::Propagation::Proceed;
            }
            let state = state.borrow();
            let cell = state.cell_at(state.pointer.0, state.pointer.1);
            let modifiers = input_modifiers(controller.current_event_state());
            // The session decides what a wheel means for this terminal: a
            // report to a mouse-aware program, or scrolling its history.
            state.send_mouse(TerminalMouseKind::Wheel, cell, None, Some(delta_rows), &modifiers);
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
        let id = self.id.clone();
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

    fn put_rows(&mut self, rows: Vec<RenderRow>) {
        for row in rows {
            if let Some(slot) = self.rows.get_mut(usize::from(row.row)) {
                *slot = row.runs;
            }
        }
    }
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

    for (row_index, runs) in state.rows.iter().enumerate() {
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

    if let Some(cursor) = state.cursor.as_ref().filter(|cursor| cursor.visible) {
        let color = cursor.color.as_ref().and_then(|c| parse_color(c.as_str())).unwrap_or(state.fg);
        let x = f64::from(cursor.x) * cell_width;
        let y = f64::from(cursor.y) * cell_height;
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
        cr.translate(-PADDING, -PADDING);
        cr.set_source_rgba(state.bg.0, state.bg.1, state.bg.2, 0.8);
        cr.rectangle(0.0, 0.0, f64::from(width), cell_height + 8.0);
        cr.fill()?;
        cr.set_source_rgb(0.95, 0.6, 0.3);
        layout.set_font_description(Some(&state.font));
        layout.set_text(message);
        cr.move_to(6.0, 4.0);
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
