//! One browser view.
//!
//! The session owns the page through the browser provider. This widget shows
//! the frames the session streams and sends pointer, wheel and key input
//! back, so what the user sees is the page agents automate.

use std::cell::RefCell;
use std::rc::Rc;

use cmux::{
    BrowserAttachmentItem, BrowserId, BrowserKeyOptions, BrowserMouseButton, BrowserMouseKind,
    BrowserMouseOptions, InputModifier, NavigateOptions, PixelSize, TextInputOptions, WheelOptions,
};
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::backend::{Backend, BrowserLink};
use crate::keys;

struct State {
    id: BrowserId,
    backend: Backend,
    link: Option<BrowserLink>,
    /// Size of the latest frame; pointer coordinates are sent in its pixels.
    frame: Option<PixelSize>,
    /// Token of the latest frame. The session only accepts pointer input
    /// that names the frame the user was looking at.
    pointer_frame: Option<u64>,
    requested: PixelSize,
    pointer: (f64, f64),
}

#[derive(Clone)]
pub struct BrowserView {
    pub root: gtk::Box,
    pub address: gtk::Entry,
    picture: gtk::Picture,
    status: gtk::Label,
    state: Rc<RefCell<State>>,
}

impl BrowserView {
    pub fn new(backend: &Backend, id: BrowserId, url: &str) -> Self {
        let back = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text("Tilbage").build();
        let forward = gtk::Button::builder().icon_name("go-next-symbolic").tooltip_text("Frem").build();
        let reload = gtk::Button::builder().icon_name("view-refresh-symbolic").tooltip_text("Genindlæs").build();
        let address = gtk::Entry::builder()
            .hexpand(true)
            .text(shown_address(url))
            .placeholder_text("Adresse eller søgning")
            .input_purpose(gtk::InputPurpose::Url)
            .build();
        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        toolbar.add_css_class("tm-browser-bar");
        toolbar.append(&back);
        toolbar.append(&forward);
        toolbar.append(&reload);
        toolbar.append(&address);

        let picture = gtk::Picture::builder()
            .hexpand(true)
            .vexpand(true)
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Fill)
            .focusable(true)
            .can_focus(true)
            .build();
        let status = gtk::Label::builder()
            .label("Venter på browseren…")
            .css_classes(["dim-label"])
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        let overlay = gtk::Overlay::builder().child(&picture).hexpand(true).vexpand(true).build();
        overlay.add_overlay(&status);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&toolbar);
        root.append(&overlay);

        let state = Rc::new(RefCell::new(State {
            id,
            backend: backend.clone(),
            link: None,
            frame: None,
            pointer_frame: None,
            requested: PixelSize { width_px: 0, height_px: 0 },
            pointer: (0.0, 0.0),
        }));
        let view = Self { root, address, picture, status, state };
        view.connect_toolbar(&back, &forward, &reload);
        view.connect_size();
        view.connect_input();
        view
    }

    pub fn apply(&self, item: BrowserAttachmentItem) {
        match item {
            BrowserAttachmentItem::Snapshot { browser, .. } => self.show_location(&browser.url),
            BrowserAttachmentItem::State { url, .. } => self.show_location(&url),
            BrowserAttachmentItem::Frame { data, size, pointer_frame_seq, .. } => {
                match gdk::Texture::from_bytes(&glib::Bytes::from_owned(data)) {
                    Ok(texture) => {
                        self.picture.set_paintable(Some(&texture));
                        self.status.set_visible(false);
                        let mut state = self.state.borrow_mut();
                        state.frame = Some(size);
                        state.pointer_frame = pointer_frame_seq;
                    }
                    Err(error) => self.show_status(&format!("Kunne ikke vise billedet: {error}")),
                }
            }
            BrowserAttachmentItem::Unknown { .. } => {}
        }
    }

    pub fn ended(&self, error: Option<String>) {
        self.state.borrow_mut().link = None;
        self.show_status(&error.unwrap_or_else(|| "Browser-fanen er lukket".to_owned()));
    }

    /// Gives the keyboard to the page, or to the address field while the
    /// tab is still blank.
    pub fn focus(&self) {
        if self.address.text().is_empty() {
            self.address.grab_focus();
        } else {
            self.picture.grab_focus();
        }
    }

    /// Drops the stream so the next allocation attaches again.
    /// Ends the attachment for good; the window is closing.
    pub fn release(&self) {
        self.state.borrow_mut().link = None;
    }

    pub fn detach(&self) {
        let mut state = self.state.borrow_mut();
        state.link = None;
        state.requested = PixelSize { width_px: 0, height_px: 0 };
        drop(state);
        self.allocate();
    }

    fn show_location(&self, url: &str) {
        // Never overwrite what the user is typing.
        if !self.address.has_focus() {
            self.address.set_text(shown_address(url));
        }
    }

    fn show_status(&self, text: &str) {
        self.status.set_label(text);
        self.status.set_visible(true);
    }

    fn connect_toolbar(&self, back: &gtk::Button, forward: &gtk::Button, reload: &gtk::Button) {
        let state = self.state.clone();
        back.connect_clicked(move |_| {
            let state = state.borrow();
            let id = state.id.clone();
            state.backend.run(move |client| client.current_session().browser(id).back().map(drop));
        });
        let state = self.state.clone();
        forward.connect_clicked(move |_| {
            let state = state.borrow();
            let id = state.id.clone();
            state.backend.run(move |client| client.current_session().browser(id).forward().map(drop));
        });
        let state = self.state.clone();
        reload.connect_clicked(move |_| {
            let state = state.borrow();
            let id = state.id.clone();
            state.backend.run(move |client| client.current_session().browser(id).reload().map(drop));
        });
        let state = self.state.clone();
        let picture = self.picture.clone();
        self.address.connect_activate(move |entry| {
            let url = normalize_address(entry.text().as_str());
            if url.is_empty() {
                return;
            }
            entry.set_text(&url);
            let state = state.borrow();
            let id = state.id.clone();
            state.backend.run(move |client| {
                client.current_session().browser(id).navigate(NavigateOptions { url }).map(drop)
            });
            picture.grab_focus();
        });
    }

    fn connect_size(&self) {
        // The picture has no resize signal of its own; its size is checked
        // on the frame clock and only a change reaches the session.
        let view = self.clone();
        self.picture.add_tick_callback(move |_, _| {
            view.allocate();
            glib::ControlFlow::Continue
        });
    }

    fn allocate(&self) {
        let (width, height) = (self.picture.width(), self.picture.height());
        if width < 64 || height < 64 {
            return;
        }
        let size = PixelSize { width_px: width as u32, height_px: height as u32 };
        let mut state = self.state.borrow_mut();
        if size == state.requested {
            return;
        }
        state.requested = size;
        match &state.link {
            Some(link) => link.resize(size),
            None => state.link = Some(state.backend.attach_browser(state.id.clone(), size)),
        }
    }

    fn connect_input(&self) {
        let motion = gtk::EventControllerMotion::new();
        let view = self.clone();
        motion.connect_motion(move |_, x, y| {
            view.state.borrow_mut().pointer = (x, y);
            view.send_mouse(BrowserMouseKind::Move, x, y, None, None);
        });
        self.picture.add_controller(motion);

        for (gdk_button, button) in [
            (gdk::BUTTON_PRIMARY, BrowserMouseButton::Left),
            (gdk::BUTTON_MIDDLE, BrowserMouseButton::Middle),
            (gdk::BUTTON_SECONDARY, BrowserMouseButton::Right),
        ] {
            let click = gtk::GestureClick::builder().button(gdk_button).build();
            let view = self.clone();
            click.connect_pressed(move |_, presses, x, y| {
                view.picture.grab_focus();
                view.send_mouse(BrowserMouseKind::Down, x, y, Some(button), Some(presses.max(1) as u32));
            });
            let view = self.clone();
            click.connect_released(move |_, presses, x, y| {
                view.send_mouse(BrowserMouseKind::Up, x, y, Some(button), Some(presses.max(1) as u32));
            });
            self.picture.add_controller(click);
        }

        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
        let view = self.clone();
        scroll.connect_scroll(move |_, dx, dy| {
            let state = view.state.borrow();
            let Some(pointer_frame_seq) = state.pointer_frame else {
                return glib::Propagation::Proceed;
            };
            let (x_px, y_px) = view.to_frame(&state, state.pointer.0, state.pointer.1);
            let id = state.id.clone();
            let options = WheelOptions {
                delta_x: dx * 60.0,
                delta_y: dy * 60.0,
                x_px,
                y_px,
                pointer_frame_seq,
            };
            state.backend.run(move |client| {
                client.current_session().browser(id).wheel(options).map(drop)
            });
            glib::Propagation::Stop
        });
        self.picture.add_controller(scroll);

        let input_method = gtk::IMMulticontext::new();
        input_method.set_client_widget(Some(&self.picture));
        let state = self.state.clone();
        input_method.connect_commit(move |_, text| {
            let state = state.borrow();
            let id = state.id.clone();
            let text = text.to_owned();
            state.backend.run(move |client| {
                client.current_session().browser(id).text(TextInputOptions { text }).map(drop)
            });
        });
        let key_controller = gtk::EventControllerKey::new();
        key_controller.set_im_context(Some(&input_method));
        let state = self.state.clone();
        key_controller.connect_key_pressed(move |_, key, _, modifiers| {
            let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
            if ctrl && shift {
                return glib::Propagation::Proceed;
            }
            // The chord names the key; modifiers travel separately here.
            let Some(chord) = keys::chord(key, modifiers) else {
                return glib::Propagation::Proceed;
            };
            let name = chord.rsplit('+').next().unwrap_or(&chord).to_owned();
            let state = state.borrow();
            let id = state.id.clone();
            let options = BrowserKeyOptions { key: name, kind: None, modifiers: input_modifiers(modifiers) };
            state.backend.run(move |client| {
                client.current_session().browser(id).key(options).map(drop)
            });
            glib::Propagation::Stop
        });
        self.picture.add_controller(key_controller);
    }

    /// Widget coordinates to pixels of the frame on screen.
    fn to_frame(&self, state: &State, x: f64, y: f64) -> (f64, f64) {
        let (width, height) = (f64::from(self.picture.width()), f64::from(self.picture.height()));
        match state.frame {
            Some(frame) if width > 0.0 && height > 0.0 => (
                x * f64::from(frame.width_px) / width,
                y * f64::from(frame.height_px) / height,
            ),
            _ => (x, y),
        }
    }

    fn send_mouse(
        &self,
        kind: BrowserMouseKind,
        x: f64,
        y: f64,
        button: Option<BrowserMouseButton>,
        click_count: Option<u32>,
    ) {
        let state = self.state.borrow();
        let Some(pointer_frame_seq) = state.pointer_frame else { return };
        let (x_px, y_px) = self.to_frame(&state, x, y);
        let id = state.id.clone();
        let options = BrowserMouseOptions { kind, x_px, y_px, pointer_frame_seq, button, click_count };
        state.backend.run(move |client| client.current_session().browser(id).mouse(options).map(drop));
    }
}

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

/// A blank tab shows an empty address field, ready for typing.
fn shown_address(url: &str) -> &str {
    if url == "about:blank" { "" } else { url }
}

/// What the user typed in the address field, as a URL to navigate to.
pub fn normalize_address(input: &str) -> String {
    let input = input.trim();
    if input.is_empty() {
        return String::new();
    }
    let has_scheme = input.contains("://")
        || ["about:", "file:", "data:", "chrome:", "devtools:"].iter().any(|s| input.starts_with(s));
    if has_scheme {
        return input.to_owned();
    }
    let host = input.split('/').next().unwrap_or(input);
    let local = host.starts_with("localhost") || host.starts_with("127.0.0.1") || host.starts_with("[::1]");
    if local {
        return format!("http://{input}");
    }
    if !input.contains(' ') && host.contains('.') {
        return format!("https://{input}");
    }
    let query: String = input
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            b' ' => "+".to_owned(),
            other => format!("%{other:02X}"),
        })
        .collect();
    format!("https://duckduckgo.com/?q={query}")
}

#[cfg(test)]
mod tests {
    use super::normalize_address;

    #[test]
    fn addresses_get_a_scheme_and_everything_else_is_a_search() {
        assert_eq!(normalize_address("example.com/a"), "https://example.com/a");
        assert_eq!(normalize_address("localhost:5080/swagger"), "http://localhost:5080/swagger");
        assert_eq!(normalize_address("https://a.dk"), "https://a.dk");
        assert_eq!(normalize_address("about:blank"), "about:blank");
        assert_eq!(normalize_address("rust gtk4 æ"), "https://duckduckgo.com/?q=rust+gtk4+%C3%A6");
        assert_eq!(normalize_address("  "), "");
    }
}
