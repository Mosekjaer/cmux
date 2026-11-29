//! The settings dialog: terminal font, window theme and shortcuts.

use adw::prelude::*;
use gtk::{gdk, glib, pango};

use super::{COMMANDS, Window, accel_label, default_accel};
use crate::settings::Theme;

impl Window {
    pub(super) fn apply_theme(&self) {
        let scheme = match self.state.borrow().settings.theme {
            Theme::System => adw::ColorScheme::Default,
            Theme::Light => adw::ColorScheme::ForceLight,
            Theme::Dark => adw::ColorScheme::ForceDark,
        };
        adw::StyleManager::default().set_color_scheme(scheme);
    }

    pub(super) fn show_preferences(&self) {
        let dialog = adw::PreferencesDialog::builder().title("Indstillinger").build();
        dialog.add(&self.appearance_page());
        dialog.add(&self.shortcuts_page());
        dialog.present(Some(&self.ui.window));
    }

    fn appearance_page(&self) -> adw::PreferencesPage {
        let (theme, font) = {
            let state = self.state.borrow();
            (state.settings.theme, state.settings.font())
        };
        let page = adw::PreferencesPage::builder()
            .title("Udseende")
            .icon_name("preferences-desktop-appearance-symbolic")
            .build();

        let window_group = adw::PreferencesGroup::builder().title("Vindue").build();
        let labels: Vec<&str> = Theme::ALL.iter().map(|theme| theme.label()).collect();
        let theme_row = adw::ComboRow::builder()
            .title("Tema")
            .subtitle("Terminalernes farver kommer fra sessionen")
            .model(&gtk::StringList::new(&labels))
            .selected(Theme::ALL.iter().position(|item| *item == theme).unwrap_or(0) as u32)
            .build();
        let this = self.clone();
        theme_row.connect_selected_notify(move |row| {
            let Some(theme) = Theme::ALL.get(row.selected() as usize).copied() else { return };
            let saved = {
                let mut state = this.state.borrow_mut();
                state.settings.theme = theme;
                state.settings.save()
            };
            this.apply_theme();
            this.report_save(saved);
        });
        window_group.add(&theme_row);
        page.add(&window_group);

        let terminal_group = adw::PreferencesGroup::builder().title("Terminal").build();
        let font_dialog = gtk::FontDialog::builder().title("Terminalens skrift").build();
        let font_button = gtk::FontDialogButton::builder()
            .dialog(&font_dialog)
            .font_desc(&pango::FontDescription::from_string(&font))
            .valign(gtk::Align::Center)
            .build();
        let this = self.clone();
        font_button.connect_font_desc_notify(move |button| {
            let Some(description) = button.font_desc() else { return };
            {
                let mut state = this.state.borrow_mut();
                if let Some(family) = description.family().filter(|family| !family.is_empty()) {
                    state.settings.font_family = family.to_string();
                }
                if description.size() > 0 {
                    state.settings.font_size = f64::from(description.size()) / f64::from(pango::SCALE);
                    // Clamps the size to the allowed range.
                    state.settings.zoom(0.0);
                }
            }
            this.apply_font();
        });
        let font_row = adw::ActionRow::builder()
            .title("Skrift")
            .subtitle("Ctrl+plus og Ctrl+minus ændrer størrelsen")
            .build();
        font_row.add_suffix(&font_button);
        terminal_group.add(&font_row);
        page.add(&terminal_group);

        let claude_group = adw::PreferencesGroup::builder().title("Claude Code").build();
        let ask_row = adw::SwitchRow::builder()
            .title("Spørg om konto ved nyt workspace")
            .subtitle("Når der er flere profiler (~/.claude, ~/.claude-…)")
            .active(self.state.borrow().settings.ask_claude_account)
            .build();
        let this = self.clone();
        ask_row.connect_active_notify(move |row| {
            let saved = {
                let mut state = this.state.borrow_mut();
                state.settings.ask_claude_account = row.is_active();
                state.settings.save()
            };
            this.report_save(saved);
        });
        claude_group.add(&ask_row);
        let auto_row = adw::SwitchRow::builder()
            .title("Start claude i nye workspaces")
            .subtitle("I workspacets første terminal, med workspacets konto")
            .active(self.state.borrow().settings.auto_claude)
            .build();
        let this = self.clone();
        auto_row.connect_active_notify(move |row| {
            let saved = {
                let mut state = this.state.borrow_mut();
                state.settings.auto_claude = row.is_active();
                state.settings.save()
            };
            this.report_save(saved);
        });
        claude_group.add(&auto_row);
        let tabs_row = adw::SwitchRow::builder()
            .title("Start claude i nye faner og splits")
            .subtitle("Med workspacets konto. Slå fra for at få en almindelig shell")
            .active(self.state.borrow().settings.auto_claude_tabs)
            .build();
        let this = self.clone();
        tabs_row.connect_active_notify(move |row| {
            let saved = {
                let mut state = this.state.borrow_mut();
                state.settings.auto_claude_tabs = row.is_active();
                state.settings.save()
            };
            this.report_save(saved);
        });
        claude_group.add(&tabs_row);
        let skip_row = adw::SwitchRow::builder()
            .title("Spring tilladelser over")
            .subtitle("Starter claude med --dangerously-skip-permissions: den kører kommandoer og retter filer uden at spørge")
            .active(self.state.borrow().settings.claude_skip_permissions)
            .build();
        let this = self.clone();
        skip_row.connect_active_notify(move |row| {
            let saved = {
                let mut state = this.state.borrow_mut();
                state.settings.claude_skip_permissions = row.is_active();
                state.settings.save()
            };
            this.report_save(saved);
        });
        claude_group.add(&skip_row);
        page.add(&claude_group);
        page
    }

    fn shortcuts_page(&self) -> adw::PreferencesPage {
        let page = adw::PreferencesPage::builder()
            .title("Genveje")
            .icon_name("preferences-desktop-keyboard-shortcuts-symbolic")
            .build();
        let group = adw::PreferencesGroup::builder()
            .title("Genveje")
            .description("Klik på en genvej og tryk den nye. Backspace fjerner den, Esc fortryder.")
            .build();
        for (label, action, _) in COMMANDS {
            let button = gtk::Button::builder().valign(gtk::Align::Center).build();
            let reset = gtk::Button::builder()
                .icon_name("edit-undo-symbolic")
                .tooltip_text("Tilbage til standard")
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();
            let refresh = {
                let (this, button, reset) = (self.clone(), button.clone(), reset.clone());
                move || {
                    let accel = this.accel_for(action);
                    let text = accel_label(&accel);
                    button.set_label(if text.is_empty() { "Ingen" } else { &text });
                    reset.set_sensitive(accel != default_accel(action));
                }
            };
            refresh();
            let this = self.clone();
            let after = refresh.clone();
            button.connect_clicked(move |button| {
                let (this_set, after) = (this.clone(), after.clone());
                this.capture_shortcut(button, label, move |accel| {
                    this_set.set_shortcut(action, Some(accel));
                    after();
                });
            });
            let this = self.clone();
            reset.connect_clicked(move |_| {
                this.set_shortcut(action, None);
                refresh();
            });
            let row = adw::ActionRow::builder().title(*label).build();
            row.add_suffix(&button);
            row.add_suffix(&reset);
            group.add(&row);
        }
        page.add(&group);
        page
    }

    /// Stores the shortcut of an action (`None` returns it to its default)
    /// and makes it take effect.
    fn set_shortcut(&self, action: &str, accel: Option<String>) {
        let saved = {
            let mut state = self.state.borrow_mut();
            match accel.filter(|accel| accel != default_accel(action)) {
                Some(accel) => state.settings.shortcuts.insert(action.to_owned(), accel),
                None => state.settings.shortcuts.remove(action),
            };
            state.settings.save()
        };
        self.apply_accel(action);
        self.report_save(saved);
    }

    /// Asks for a key combination and passes its accelerator to `done`;
    /// an empty accelerator means "no shortcut".
    fn capture_shortcut(&self, parent: &impl IsA<gtk::Widget>, label: &str, done: impl Fn(String) + 'static) {
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Genvej til \u{201c}{label}\u{201d}"))
            .body("Tryk den nye genvej. Backspace fjerner genvejen, Esc fortryder.")
            .build();
        dialog.add_responses(&[("cancel", "Annullér")]);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let closing = dialog.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
            match key {
                gdk::Key::Escape => {}
                gdk::Key::BackSpace if modifiers.is_empty() => done(String::new()),
                // A modifier alone is not a shortcut yet.
                _ if !gtk::accelerator_valid(key, modifiers) => return glib::Propagation::Stop,
                _ => done(gtk::accelerator_name(key.to_lower(), modifiers).to_string()),
            }
            closing.close();
            glib::Propagation::Stop
        });
        dialog.add_controller(keys);
        dialog.present(Some(parent));
    }
}
