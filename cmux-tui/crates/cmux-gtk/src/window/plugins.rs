//! The plugin dialog: install, select and remove the session's sidebar and
//! agent plugins. The work is done by the `cmux-tui` plugin manager, so the
//! dialog and the command line always agree.

use std::process::Command;

use adw::prelude::*;
use gtk::glib;
use serde_json::Value;

use super::Window;

/// The two plugin kinds the manager knows, by their command-line scope.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sidebar,
    Agent,
}

impl Kind {
    fn scope(self) -> &'static str {
        match self {
            Self::Sidebar => "sidebar",
            Self::Agent => "agent",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Sidebar => "Sidebar-plugins",
            Self::Agent => "Agent-plugins",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Sidebar => "Et terminalprogram, der vises under workspace-listen.",
            Self::Agent => "Genkender agenters tilstand, fx ud fra skærmens indhold.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Plugin {
    name: String,
    description: String,
    source: String,
    active: bool,
    supported: bool,
}

/// The plugins in the manager's `--json … plugin list` output.
fn parse_list(output: &str) -> Vec<Plugin> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(output) else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            Some(Plugin {
                name: item["name"].as_str()?.to_owned(),
                description: item["extra"]["description"].as_str().unwrap_or_default().to_owned(),
                source: item["source"].as_str().unwrap_or_default().to_owned(),
                active: item["active"] == true,
                supported: item["extra"]["platform_supported"] != false,
            })
        })
        .collect()
}

/// Whether text can be passed as a plugin source or name: never an option.
fn valid_argument(text: &str) -> bool {
    !text.is_empty() && !text.starts_with('-') && !text.chars().any(char::is_whitespace)
}

/// Runs the plugin manager and returns its output, or its last error line.
fn manager(args: &[&str]) -> Result<String, String> {
    let output = Command::new(crate::remote::engine_binary())
        .args(args)
        .output()
        .map_err(|error| format!("Kunne ikke køre cmux-tui: {error}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    Err(errors.trim().lines().last().unwrap_or("cmux-tui fejlede").to_owned())
}

impl Window {
    pub(super) fn show_plugins(&self) {
        if self.state.borrow().remote.is_some() {
            self.ui.toasts.add_toast(adw::Toast::new(
                "Plugins på en SSH-vært styres med cmux-tui på værten",
            ));
            return;
        }
        let page = adw::PreferencesPage::new();
        let dialog =
            adw::PreferencesDialog::builder().title("Plugins").content_height(560).build();
        dialog.add(&page);
        for kind in [Kind::Sidebar, Kind::Agent] {
            let group = adw::PreferencesGroup::builder()
                .title(kind.title())
                .description(kind.description())
                .build();
            page.add(&group);
            self.fill_plugins(kind, &group, Vec::new());
        }
        dialog.present(Some(&self.ui.window));
    }

    /// Runs one manager command off the main thread, reports a failure and
    /// then lists the group again. `rows` are the rows the group shows now.
    fn plugin_command(
        &self,
        kind: Kind,
        group: &adw::PreferencesGroup,
        rows: Vec<gtk::Widget>,
        args: Vec<String>,
    ) {
        let (results, results_rx) = async_channel::bounded(1);
        let session = std::env::var("LIMUX_SESSION").unwrap_or_else(|_| "main".to_owned());
        std::thread::spawn(move || {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let result = manager(&args).map(|_| ());
            // The session reads its configuration again, so a newly selected
            // plugin starts without a restart.
            if result.is_ok() {
                let _ = manager(&["server", "reload-config", "--session", &session]);
            }
            let _ = results.send_blocking(result);
        });
        let (this, group) = (self.clone(), group.clone());
        glib::spawn_future_local(async move {
            if let Ok(Err(message)) = results_rx.recv().await {
                this.ui.toasts.add_toast(adw::Toast::new(&message));
            }
            this.fill_plugins(kind, &group, rows);
            if kind == Kind::Sidebar {
                this.reset_sidebar_plugin();
            }
        });
    }

    /// Lists the installed plugins of one kind into its group, replacing
    /// `old` rows.
    fn fill_plugins(&self, kind: Kind, group: &adw::PreferencesGroup, old: Vec<gtk::Widget>) {
        let (results, results_rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = results.send_blocking(manager(&["--json", kind.scope(), "plugin", "list"]));
        });
        let (this, group) = (self.clone(), group.clone());
        glib::spawn_future_local(async move {
            let plugins = match results_rx.recv().await {
                Ok(Ok(output)) => parse_list(&output),
                Ok(Err(message)) => {
                    this.ui.toasts.add_toast(adw::Toast::new(&message));
                    Vec::new()
                }
                Err(_) => return,
            };
            for row in old {
                group.remove(&row);
            }
            // Every row is created first, so each action can name them all.
            let rows: std::rc::Rc<std::cell::RefCell<Vec<gtk::Widget>>> = Default::default();
            let run = {
                let (this, group, rows) = (this.clone(), group.clone(), rows.clone());
                move |args: Vec<String>| {
                    this.plugin_command(kind, &group, rows.borrow().clone(), args);
                }
            };
            for plugin in &plugins {
                let subtitle = if plugin.description.is_empty() {
                    plugin.source.clone()
                } else {
                    format!("{} · {}", plugin.description, plugin.source)
                };
                let row = adw::ActionRow::builder().title(&plugin.name).subtitle(subtitle).build();
                let usable = gtk::Button::builder()
                    .label(if plugin.active { "Aktiv" } else { "Brug" })
                    .sensitive(!plugin.active && plugin.supported)
                    .valign(gtk::Align::Center)
                    .build();
                if !plugin.supported {
                    usable.set_tooltip_text(Some("Pluginet understøtter ikke Linux"));
                }
                let remove = gtk::Button::builder()
                    .icon_name("user-trash-symbolic")
                    .tooltip_text("Fjern")
                    .valign(gtk::Align::Center)
                    .css_classes(["flat"])
                    .build();
                let (name, on_use) = (plugin.name.clone(), run.clone());
                usable.connect_clicked(move |_| {
                    on_use(vec![kind.scope().into(), "plugin".into(), "use".into(), name.clone()]);
                });
                let (name, on_remove) = (plugin.name.clone(), run.clone());
                remove.connect_clicked(move |_| {
                    on_remove(vec![kind.scope().into(), "plugin".into(), "remove".into(), name.clone()]);
                });
                row.add_suffix(&usable);
                row.add_suffix(&remove);
                group.add(&row);
                rows.borrow_mut().push(row.upcast());
            }
            if plugins.iter().any(|plugin| plugin.active) {
                let builtin = adw::ActionRow::builder()
                    .title("Brug det indbyggede i stedet")
                    .activatable(true)
                    .build();
                let on_builtin = run.clone();
                builtin.connect_activated(move |_| {
                    on_builtin(vec![kind.scope().into(), "plugin".into(), "use".into(), "--builtin".into()]);
                });
                group.add(&builtin);
                rows.borrow_mut().push(builtin.upcast());
            }
            let source = adw::EntryRow::builder()
                .title("Installér fra git-adresse")
                .show_apply_button(true)
                .build();
            let (toasts, on_install) = (this.ui.toasts.clone(), run.clone());
            source.connect_apply(move |entry| {
                let url = entry.text().trim().to_owned();
                if !valid_argument(&url) {
                    toasts.add_toast(adw::Toast::new("Skriv en git-adresse uden mellemrum"));
                    return;
                }
                on_install(vec![kind.scope().into(), "plugin".into(), "install".into(), url]);
            });
            group.add(&source);
            rows.borrow_mut().push(source.upcast());
        });
    }

    /// Looks again for a sidebar plugin after the configuration changed.
    fn reset_sidebar_plugin(&self) {
        self.state.borrow_mut().sidebar_plugin = None;
        self.ui.plugin_holder.set_child(gtk::Widget::NONE);
        self.ui.plugin_holder.set_visible(false);
        self.attach_sidebar_plugin();
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_list, valid_argument};

    #[test]
    fn list_output_is_read() {
        let output = r#"[{"active":true,"enabled":true,"extra":{"description":"Shows keys",
            "platform_supported":false},"id":"sidebar_plugin_1","name":"demo","source":"file:///p"}]"#;
        let plugins = parse_list(output);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].name, "demo");
        assert_eq!(plugins[0].description, "Shows keys");
        assert!(plugins[0].active);
        assert!(!plugins[0].supported);
        assert!(parse_list("No plugins are installed.").is_empty());
    }

    #[test]
    fn sources_cannot_be_options() {
        assert!(valid_argument("https://example.com/p.git"));
        assert!(!valid_argument("--force"));
        assert!(!valid_argument("a b"));
        assert!(!valid_argument(""));
    }
}
