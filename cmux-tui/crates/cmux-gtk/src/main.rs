//! Limux: a GTK4/libadwaita frontend for a cmux-tui session.
//!
//! The session (`cmux-tui server`) owns terminals, layout and history. This
//! process only presents them, so closing the window never ends a terminal.

mod accounts;
mod backend;
mod browser;
mod browser_provider;
mod keys;
mod model;
mod palette;
mod search;
mod settings;
mod terminal;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib, gsk};

const APP_ID: &str = "com.mosekjaer.Limux";

fn main() -> glib::ExitCode {
    // Tests run under their own id so they never talk to the user's window.
    let app_id = std::env::var("LIMUX_APP_ID").unwrap_or_else(|_| APP_ID.to_owned());
    let app = adw::Application::builder()
        .application_id(app_id)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    // One process owns the window; a second `limux [DIR]` hands its
    // folders to it and exits.
    let window: Rc<RefCell<Option<window::Window>>> = Rc::new(RefCell::new(None));
    let on_activate = window.clone();
    app.connect_activate(move |app| {
        ensure_window(app, &on_activate).present();
    });
    app.connect_open(move |app, files, _| {
        let window = ensure_window(app, &window);
        window.present();
        for folder in files.iter().filter_map(gio::File::path).filter(|path| path.is_dir()) {
            window.open_folder(&folder);
        }
    });
    app.run()
}

fn ensure_window(app: &adw::Application, slot: &Rc<RefCell<Option<window::Window>>>) -> window::Window {
    if let Some(window) = slot.borrow().as_ref() {
        return window.clone();
    }
    let session = std::env::var("LIMUX_SESSION").unwrap_or_else(|_| "main".to_owned());
    let (backend, events) = backend::Backend::start(&session);
    let window = window::Window::new(app, backend);

    let pump = window.clone();
    glib::spawn_future_local(async move {
        while let Ok(event) = events.recv().await {
            pump.handle(event);
        }
    });

    if let Ok(spec) = std::env::var("LIMUX_SNAPSHOT") {
        schedule_snapshot(app, window.widget(), &spec);
    }
    *slot.borrow_mut() = Some(window.clone());
    window
}

/// Development aid: `LIMUX_SNAPSHOT=<path>[,<ms>]` renders the window to a
/// PNG after the delay and quits. Wayland gives a client no way to capture
/// another window, so the application has to render its own evidence.
fn schedule_snapshot(app: &adw::Application, window: &adw::ApplicationWindow, spec: &str) {
    let (path, delay) = match spec.split_once(',') {
        Some((path, ms)) => (path.to_owned(), ms.parse().unwrap_or(2500)),
        None => (spec.to_owned(), 2500),
    };
    let app = app.clone();
    let window = window.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
        let (width, height) = (window.width(), window.height());
        let paintable = gtk::WidgetPaintable::new(Some(&window));
        let snapshot = gtk::Snapshot::new();
        paintable.snapshot(&snapshot, f64::from(width), f64::from(height));
        let saved = snapshot
            .to_node()
            .zip(window.renderer())
            .map(|(node, renderer): (gsk::RenderNode, gsk::Renderer)| {
                renderer.render_texture(&node, None).save_to_png(&path)
            });
        match saved {
            Some(Ok(())) => eprintln!("snapshot: {path} ({width}x{height})"),
            Some(Err(error)) => eprintln!("snapshot failed: {error}"),
            None => eprintln!("snapshot failed: nothing rendered"),
        }
        app.quit();
    });
}
