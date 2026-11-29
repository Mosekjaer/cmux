//! The agent chat: a Claude Code session in a terminal, shown as a
//! conversation. The terminal stays the source of truth: the view tails the
//! agent's own transcript and types prompts into the terminal.

use std::cell::{Cell, RefCell};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use cmux::{AgentState, TerminalId, TerminalKeysOptions};
use gtk::glib;

use super::Window;
use crate::transcript::{self, Entry, Role};

/// How often the transcript and the agent's state are read again.
const POLL: Duration = Duration::from_millis(700);

/// What the view is tailing: a session's transcript and how far it was read.
#[derive(Default)]
struct Tail {
    session: String,
    path: Option<PathBuf>,
    offset: u64,
    /// The end of the file when it stopped in the middle of a line.
    partial: Vec<u8>,
}

impl Window {
    /// The Claude session of the agent in a terminal, and the agent's state.
    fn claude_agent(&self, terminal: &str) -> Option<(String, AgentState)> {
        let state = self.state.borrow();
        state
            .tree
            .agents
            .values()
            .filter(|agent| agent.terminal_id.as_str() == terminal)
            .filter(|agent| agent.extra.get("agent").and_then(|v| v.as_str()) == Some("claude"))
            .filter_map(|agent| {
                let session = agent.extra.get("agent_session_id")?.as_str()?;
                Some((agent.updated_at_ms, session.to_owned(), agent.state))
            })
            .max_by_key(|(updated, _, _)| *updated)
            .map(|(_, session, state)| (session, state))
    }

    /// Opens the chat view for the Claude agent in the focused terminal.
    pub(super) fn show_agent_chat(&self) {
        let focused = self.state.borrow().focused_terminal.clone();
        let Some(terminal) = focused.filter(|id| self.claude_agent(id).is_some()) else {
            self.ui.toasts.add_toast(adw::Toast::new(
                "Ingen Claude-agent i denne terminal. Start claude i terminalen først.",
            ));
            return;
        };
        let Some(terminal_id) =
            self.state.borrow().tree.terminals.get(&terminal).map(|snapshot| snapshot.id.clone())
        else {
            return;
        };

        let title = adw::WindowTitle::new("Agent-chat", "");
        let to_terminal = gtk::Button::builder()
            .icon_name("utilities-terminal-symbolic")
            .tooltip_text("Gå til terminalen")
            .build();
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        header.pack_start(&to_terminal);

        let messages = gtk::Box::new(gtk::Orientation::Vertical, 10);
        messages.set_margin_top(12);
        messages.set_margin_bottom(12);
        messages.set_margin_start(14);
        messages.set_margin_end(14);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&messages)
            .build();

        let entry = gtk::Entry::builder()
            .placeholder_text("Skriv til agenten")
            .hexpand(true)
            .build();
        let send = gtk::Button::builder().label("Send").css_classes(["suggested-action"]).build();
        let stop = gtk::Button::builder()
            .icon_name("media-playback-stop-symbolic")
            .tooltip_text("Afbryd agenten (Esc)")
            .build();
        let composer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        composer.set_margin_top(8);
        composer.set_margin_bottom(10);
        composer.set_margin_start(14);
        composer.set_margin_end(14);
        composer.append(&entry);
        composer.append(&stop);
        composer.append(&send);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&scroll));
        view.add_bottom_bar(&composer);
        let chat = adw::Window::builder()
            .title("Agent-chat")
            .default_width(620)
            .default_height(760)
            .content(&view)
            .build();
        if let Some(app) = self.ui.window.application() {
            chat.set_application(Some(&app));
        }

        let this = self.clone();
        let target = terminal.clone();
        to_terminal.connect_clicked(move |_| {
            this.ui.window.present();
            this.jump_to_terminal(&target);
        });

        // The prompt is typed into the terminal's agent and submitted there.
        let submit = {
            let (this, entry, id) = (self.clone(), entry.clone(), terminal_id.clone());
            move || {
                let text = entry.text().trim().to_owned();
                if text.is_empty() {
                    return;
                }
                entry.set_text("");
                let id = id.clone();
                this.state.borrow().backend.run(move |client| {
                    let terminal = client.current_session().terminal(id);
                    terminal.write_text(text)?;
                    terminal.keys(TerminalKeysOptions { keys: vec!["enter".into()] }).map(drop)
                });
            }
        };
        let on_send = submit.clone();
        send.connect_clicked(move |_| on_send());
        entry.connect_activate(move |_| submit());
        let (this, id) = (self.clone(), terminal_id);
        stop.connect_clicked(move |_| {
            let id: TerminalId = id.clone();
            this.state.borrow().backend.run(move |client| {
                let terminal = client.current_session().terminal(id);
                terminal.keys(TerminalKeysOptions { keys: vec!["escape".into()] }).map(drop)
            });
        });

        // One timer follows the transcript until the chat window closes.
        let tail = Rc::new(RefCell::new(Tail::default()));
        let open = Rc::new(Cell::new(true));
        let closing = open.clone();
        chat.connect_close_request(move |_| {
            closing.set(false);
            glib::Propagation::Proceed
        });
        let this = self.clone();
        let tick = move || {
            if !open.get() {
                return glib::ControlFlow::Break;
            }
            let Some((session, state)) = this.claude_agent(&terminal) else {
                title.set_subtitle("Agenten er afsluttet");
                return glib::ControlFlow::Continue;
            };
            title.set_subtitle(match state {
                AgentState::Working => "arbejder",
                AgentState::Blocked => "venter på svar i terminalen",
                _ => "klar",
            });
            let mut tail = tail.borrow_mut();
            if tail.session != session {
                // A new or resumed session: start over with its transcript.
                *tail = Tail { session, ..Tail::default() };
                while let Some(child) = messages.first_child() {
                    messages.remove(&child);
                }
            }
            if tail.path.is_none() {
                tail.path = transcript::find(&tail.session);
            }
            let entries = read_new(&mut tail);
            if !entries.is_empty() {
                let adjustment = scroll.vadjustment();
                let at_bottom = adjustment.value() + adjustment.page_size() >= adjustment.upper() - 40.0;
                for entry in &entries {
                    messages.append(&bubble(entry));
                }
                if at_bottom {
                    // The new rows get their height on the next layout pass.
                    let adjustment = adjustment.clone();
                    glib::idle_add_local_once(move || adjustment.set_value(adjustment.upper()));
                }
            }
            glib::ControlFlow::Continue
        };
        tick();
        glib::timeout_add_local(POLL, tick);
        chat.present();
        entry.grab_focus();
    }
}

/// Reads the complete lines appended to the transcript since the last call.
fn read_new(tail: &mut Tail) -> Vec<Entry> {
    let Some(path) = tail.path.as_ref() else { return Vec::new() };
    let Ok(mut file) = std::fs::File::open(path) else { return Vec::new() };
    if file.seek(SeekFrom::Start(tail.offset)).is_err() {
        return Vec::new();
    }
    let mut bytes = std::mem::take(&mut tail.partial);
    let Ok(read) = file.read_to_end(&mut bytes) else { return Vec::new() };
    tail.offset += read as u64;
    let complete = bytes.iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
    tail.partial = bytes.split_off(complete);
    String::from_utf8_lossy(&bytes).lines().flat_map(transcript::parse_line).collect()
}

fn bubble(entry: &Entry) -> gtk::Widget {
    let label = gtk::Label::builder()
        .label(&entry.text)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .selectable(true)
        .build();
    let (class, align) = match entry.role {
        Role::User => ("tm-chat-user", gtk::Align::End),
        Role::Assistant => ("tm-chat-assistant", gtk::Align::Fill),
        Role::Tool => ("tm-chat-tool", gtk::Align::Fill),
    };
    label.add_css_class(class);
    label.set_halign(align);
    label.upcast()
}
