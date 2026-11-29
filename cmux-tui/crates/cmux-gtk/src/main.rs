//! Limux: a GTK4/libadwaita frontend for a cmux-tui session.
//!
//! The session (`cmux-tui server`) owns terminals, layout and history. This
//! process only presents them, so closing the window never ends a terminal.

mod accounts;
mod backend;
mod browser;
mod gitdiff;
mod browser_provider;
mod keys;
mod model;
mod palette;
mod remote;
mod search;
mod settings;
mod transcript;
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
    let connect_ssh = gio::SimpleAction::new("connect-ssh", None);
    let on_ssh = windows.clone();
    let for_ssh = app.clone();
    connect_ssh.connect_activate(move |_, _| on_ssh.ask_ssh_host(&for_ssh));
    app.add_action(&connect_ssh);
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

    /// Asks for an SSH host and opens its session in a new window.
    fn ask_ssh_host(&self, app: &adw::Application) {
        let Some(parent) = app.active_window() else { return };
        let host = adw::EntryRow::builder()
            .title("[bruger@]vært[:port] eller SSH-alias")
            .activates_default(true)
            .build();
        let session =
            adw::EntryRow::builder().title("Session").text("main").activates_default(true).build();
        let fields = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        fields.append(&host);
        fields.append(&session);
        let dialog = adw::AlertDialog::builder()
            .heading("Forbind til SSH-vært")
            .body("Værten skal have samme cmux-tui i ~/.local/bin, og SSH skal kunne logge ind uden at spørge.")
            .extra_child(&fields)
            .close_response("cancel")
            .default_response("connect")
            .build();
        dialog.add_responses(&[("cancel", "Annullér"), ("connect", "Forbind")]);
        dialog.set_response_appearance("connect", adw::ResponseAppearance::Suggested);
        dialog.set_focus(Some(&host));
        let (this, app) = (self.clone(), app.clone());
        let toast_parent = parent.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "connect" {
                return;
            }
            let (host, session) = (host.text().trim().to_owned(), session.text().trim().to_owned());
            let (results, results_rx) = async_channel::bounded(1);
            match remote::start(&host, &session) {
                Ok(pending) => {
                    std::thread::spawn(move || {
                        let _ = results.send_blocking(pending.wait());
                    });
                }
                Err(message) => {
                    let _ = results.try_send(Err(message));
                }
            }
            let (this, app, parent) = (this.clone(), app.clone(), toast_parent.clone());
            glib::spawn_future_local(async move {
                match results_rx.recv().await {
                    Ok(Ok(remote)) => this.open_at(&app, Some(remote)).present(),
                    Ok(Err(message)) => {
                        eprintln!("limux: {message}");
                        let failed = adw::AlertDialog::builder()
                            .heading("SSH-forbindelsen mislykkedes")
                            .body(message)
                            .build();
                        failed.add_responses(&[("ok", "OK")]);
                        failed.present(Some(&parent));
                    }
                    Err(_) => {}
                }
            });
        });
        dialog.present(Some(&parent));
    }

    fn open(&self, app: &adw::Application) -> window::Window {
        self.open_at(app, None)
    }

    /// Opens a window on the local session, or on the session behind an SSH
    /// link.
    fn open_at(&self, app: &adw::Application, remote: Option<remote::Remote>) -> window::Window {
        let (backend, events) = match &remote {
            Some(remote) => backend::Backend::start_socket(&remote.socket),
            None => {
                let session = std::env::var("LIMUX_SESSION").unwrap_or_else(|_| "main".to_owned());
                backend::Backend::start(&session)
            }
        };
        let provider = if remote.is_some() {
            browser_provider::BrowserProvider::disabled()
        } else {
            self.provider
                .borrow_mut()
                .get_or_insert_with(|| {
                    let reporter = backend.clone();
                    browser_provider::BrowserProvider::start(backend.socket(), move |message| {
                        reporter.report(message);
                    })
                })
                .clone()
        };
        let window = window::Window::new(app, backend, provider, remote);

        let pump = window.clone();
        glib::spawn_future_local(async move {
            while let Ok(event) = events.recv().await {
                pump.handle(event);
            }
        });

        let first = {
            let mut open = self.open.borrow_mut();
            open.retain(|window| window.widget().is_visible());
            open.push(window.clone());
            open.len() == 1
        };
        if first && let Ok(spec) = std::env::var("LIMUX_SNAPSHOT") {
            schedule_snapshot(app, self.clone(), &spec);
        }
        window
    }
}

/// Development aid: `LIMUX_SNAPSHOT=<path>[,<ms>]` renders the window to a
/// PNG after the delay and quits; with several windows, the newest one. Wayland gives a client no way to capture
/// another window, so the application has to render its own evidence.
fn schedule_snapshot(app: &adw::Application, windows: Windows, spec: &str) {
    let (path, delay) = match spec.split_once(',') {
        Some((path, ms)) => (path.to_owned(), ms.parse().unwrap_or(2500)),
        None => (spec.to_owned(), 2500),
    };
    let app = app.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
        // The window opened last is the one a test is looking at.
        let Some(window) = windows.open.borrow().last().map(|window| window.widget().clone())
        else {
            app.quit();
            return;
        };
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
