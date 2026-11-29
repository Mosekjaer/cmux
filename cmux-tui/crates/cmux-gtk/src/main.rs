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
    // One process owns every window; a second `limux [DIR]` hands its
    // folders to it and exits.
    let windows = Windows::default();
    let on_activate = windows.clone();
    app.connect_activate(move |app| {
        on_activate.front(app).present();
    });
    let on_open = windows.clone();
    app.connect_open(move |app, files, _| {
        let window = on_open.front(app);
        window.present();
        for folder in files.iter().filter_map(gio::File::path).filter(|path| path.is_dir()) {
            window.open_folder(&folder);
        }
    });
    let new_window = gio::SimpleAction::new("new-window", None);
    let on_new = windows.clone();
    let for_new = app.clone();
    new_window.connect_activate(move |_, _| on_new.open(&for_new).present());
    app.add_action(&new_window);
    // The browser provider's Chrome ends with the application.
    app.connect_shutdown(move |_| {
        if let Some(provider) = windows.provider.borrow().as_ref() {
            provider.shutdown();
        }
    });
    app.run()
}

/// The open windows and what they share. Every window shows the same session
/// through its own connection; one browser provider serves them all.
#[derive(Clone, Default)]
struct Windows {
    open: Rc<RefCell<Vec<window::Window>>>,
    provider: Rc<RefCell<Option<browser_provider::BrowserProvider>>>,
}

impl Windows {
    /// The window that was opened last, or a first one.
    fn front(&self, app: &adw::Application) -> window::Window {
        self.open.borrow_mut().retain(|window| window.widget().is_visible());
        let last = self.open.borrow().last().cloned();
        last.unwrap_or_else(|| self.open(app))
    }

    fn open(&self, app: &adw::Application) -> window::Window {
        let session = std::env::var("LIMUX_SESSION").unwrap_or_else(|_| "main".to_owned());
        let (backend, events) = backend::Backend::start(&session);
        let provider = self
            .provider
            .borrow_mut()
            .get_or_insert_with(|| {
                let reporter = backend.clone();
                browser_provider::BrowserProvider::start(backend.socket(), move |message| {
                    reporter.report(message);
                })
            })
            .clone();
        let window = window::Window::new(app, backend, provider);

        let pump = window.clone();
        glib::spawn_future_local(async move {
            while let Ok(event) = events.recv().await {
                pump.handle(event);
            }
        });

        if let Ok(spec) = std::env::var("LIMUX_SNAPSHOT") {
            schedule_snapshot(app, window.widget(), &spec);
        }
        let mut open = self.open.borrow_mut();
        open.retain(|window| window.widget().is_visible());
        open.push(window.clone());
        window
    }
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
