//! Tallymux: a GTK4/libadwaita frontend for a cmux-tui session.
//!
//! The session (`cmux-tui server`) owns terminals, layout and history. This
//! process only presents them, so closing the window never ends a terminal.

mod backend;
mod browser;
mod browser_provider;
mod keys;
mod model;
mod terminal;
mod window;

use adw::prelude::*;
use gtk::{glib, gsk};

const APP_ID: &str = "com.mosekjaer.Tallymux";

fn main() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(activate);
    app.run()
}

fn activate(app: &adw::Application) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }
    let session = std::env::var("TALLYMUX_SESSION").unwrap_or_else(|_| "main".to_owned());
    let (backend, events) = backend::Backend::start(&session);
    let window = window::Window::new(app, backend);
    window.present();

    let pump = window.clone();
    glib::spawn_future_local(async move {
        while let Ok(event) = events.recv().await {
            pump.handle(event);
        }
    });

    if let Ok(spec) = std::env::var("TALLYMUX_SNAPSHOT") {
        schedule_snapshot(app, window.widget(), &spec);
    }
}

/// Development aid: `TALLYMUX_SNAPSHOT=<path>[,<ms>]` renders the window to a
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
