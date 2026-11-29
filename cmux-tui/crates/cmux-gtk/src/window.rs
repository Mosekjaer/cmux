//! The application window: workspace sidebar, split layout, tab strips.
//!
//! Everything is rebuilt from the mirrored tree. The content area is only
//! rebuilt when the shown screen's layout or its tab labels change, so
//! terminal output never disturbs focus or divider positions.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use adw::prelude::*;
use cmux::{
    AgentState, BrowserCreateOptions, Client, CreatePaneOptions, CreateScreenOptions, Direction, LayoutDirection, LayoutNode, MoveDestination, Pane, PaneId, ScreenId, SidebarEnsureOptions, Size, SplitId,
    SplitOptions, SplitRatioOptions, TabContentId, TabId, TerminalCreateOptions, WorkspaceId,
};
use gtk::{gio, glib};

use crate::backend::{Backend, UiEvent};
use crate::browser::BrowserView;
use crate::browser_provider::{BrowserProvider, BrowserTabs};
use crate::model::{CLIENT_ID, Tree, is_unread};
use crate::remote::Remote;
use crate::accounts::{self, Accounts};
use crate::settings::Settings;
use crate::terminal::TerminalView;

mod changes;
mod chat;
mod plugins;
mod preferences;

/// The commands of the window: label, action name and default shortcut.
/// The palette and the shortcut settings list them in this order.
const COMMANDS: &[(&str, &str, &str)] = &[
    ("Nyt vindue", "new-window", "<Ctrl><Shift><Alt>n"),
    ("Forbind til SSH-vært", "connect-ssh", ""),
    ("Nyt workspace", "new-workspace", "<Ctrl><Shift>n"),
    ("Åbn mappe som workspace", "open-folder", "<Ctrl><Shift>o"),
    ("Omdøb workspace", "rename-workspace", "<Ctrl><Shift>r"),
    ("Luk workspace", "close-workspace", ""),
    ("Claude-konto for workspace", "claude-account", ""),
    ("Split højre", "split-right", "<Ctrl><Shift>d"),
    ("Split ned", "split-down", "<Ctrl><Shift>e"),
    ("Ny fane", "new-tab", "<Ctrl><Shift>t"),
    ("Ny browser-fane", "new-browser", "<Ctrl><Shift>l"),
    ("Luk fane", "close-tab", "<Ctrl><Shift>w"),
    ("Fokus venstre", "focus-left", "<Ctrl><Shift>Left"),
    ("Fokus højre", "focus-right", "<Ctrl><Shift>Right"),
    ("Fokus op", "focus-up", "<Ctrl><Shift>Up"),
    ("Fokus ned", "focus-down", "<Ctrl><Shift>Down"),
    ("Søg i terminalen", "find", "<Ctrl><Shift>f"),
    ("Vis ændringer (git diff)", "changes", "<Ctrl><Shift>g"),
    ("Vis terminalens agent som chat", "agent-chat", "<Ctrl><Shift>a"),
    ("Kopiér markering", "copy", "<Ctrl><Shift>c"),
    ("Indsæt", "paste", "<Ctrl><Shift>v"),
    ("Kommandopalet", "command-palette", "<Ctrl><Shift>p"),
    ("Vis notifikationer", "show-notifications", "<Ctrl><Shift>i"),
    ("Gå til nyeste ulæste", "jump-unread", "<Ctrl><Shift>j"),
    ("Markér alle notifikationer læst", "mark-all-read", ""),
    ("Vis eller skjul sidebar", "toggle-sidebar", "<Ctrl><Shift>b"),
    ("Større skrift", "zoom-in", "<Ctrl>plus"),
    ("Mindre skrift", "zoom-out", "<Ctrl>minus"),
    ("Nulstil skriftstørrelse", "zoom-reset", "<Ctrl>0"),
    ("Indstillinger", "preferences", "<Ctrl>comma"),
    ("Plugins", "plugins", ""),
    ("Genstart motoren", "restart-engine", ""),
];

fn default_accel(action: &str) -> &'static str {
    COMMANDS.iter().find(|command| command.1 == action).map_or("", |command| command.2)
}

/// A shortcut as the user reads it ("Ctrl+Shift+D"), or empty for none.
fn accel_label(accel: &str) -> String {
    gtk::accelerator_parse(accel)
        .map(|(key, modifiers)| gtk::accelerator_get_label(key, modifiers).to_string())
        .unwrap_or_default()
}

const CSS: &str = "
.tm-tabs { padding: 4px 6px; }
.tm-tab { padding: 6px 6px 6px 12px; min-height: 22px; border-radius: 7px; }
.tm-tab-item { border-radius: 6px; }
.tm-tab-active { background: alpha(currentColor, 0.12); }
.tm-tab-active .tm-tab { font-weight: 600; }
.tm-tab-close { min-height: 24px; min-width: 24px; padding: 0; margin: 0 4px 0 2px; opacity: 0.55; }
.tm-tab-close:hover { opacity: 1; }
.tm-pane { border: 1px solid alpha(currentColor, 0.12); }
.tm-ws-sub { font-size: 0.85em; opacity: 0.65; }
.tm-ws-note { font-size: 0.85em; color: @warning_color; }
.tm-chat-user { padding: 8px 12px; border-radius: 12px; background: alpha(@accent_bg_color, 0.25); }
.tm-chat-assistant { padding: 2px 0; }
.tm-chat-tool { font-family: monospace; font-size: 0.85em; opacity: 0.6; }
.tm-account { font-size: 0.8em; padding: 0 6px; border-radius: 8px; background: alpha(currentColor, 0.12); }
.tm-unread { color: @warning_color; font-weight: 700; }
.tm-pane-unread { border: 2px solid @accent_color; }
.tm-agent-blocked { color: @warning_color; font-size: 0.85em; font-weight: 600; }
.tm-agent-working { font-size: 0.85em; opacity: 0.75; }
.tm-browser-bar { padding: 4px; }
.tm-note-title { font-weight: 600; }
.tm-note-meta { font-size: 0.85em; opacity: 0.65; }
";

struct Ui {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    split: adw::OverlaySplitView,
    sidebar: gtk::ListBox,
    content: adw::Bin,
    title: adw::WindowTitle,
    unread: gtk::Label,
    bell: gtk::MenuButton,
    notes: gtk::ListBox,
    search_bar: gtk::SearchBar,
    search_entry: gtk::SearchEntry,
    search_count: gtk::Label,
    plugin_holder: adw::Bin,
}

struct State {
    backend: Backend,
    settings: Settings,
    /// Claude Code account per workspace, as the session's wrapper reads it.
    accounts: Accounts,
    tree: Tree,
    connected: bool,
    error: Option<String>,
    selected: Option<String>,
    /// Set when the user created a workspace: the next focused workspace the
    /// session reports becomes the selection.
    follow_focus: bool,
    terminals: HashMap<String, TerminalView>,
    browsers: HashMap<String, BrowserView>,
    provider: BrowserProvider,
    browser_tabs: BrowserTabs,
    focused_terminal: Option<String>,
    /// The account picked for the previous new workspace, offered again.
    last_account: Option<String>,
    /// Branch and "has uncommitted changes" per directory, read with git in
    /// the background.
    git: HashMap<String, (String, bool)>,
    /// Workspaces this window has seen with at least one pane.
    populated: HashSet<String>,
    /// The view of the session's sidebar plugin, when it has one.
    sidebar_plugin: Option<TerminalView>,
    remote: Option<Remote>,
    dragged: Option<Dragged>,
    /// The terminal the search bar searches: the one focused when it opened.
    search_target: Option<String>,
    /// The pane that last had the keyboard, terminal or browser.
    focused_pane: Option<String>,
    sidebar_signature: String,
    content_signature: String,
    /// The tab titles the tab buttons show; a change is written into the
    /// buttons without a rebuild.
    labels_signature: String,
    tab_buttons: HashMap<String, gtk::Button>,
    /// The dividers on screen by split id.
    dividers: HashMap<String, Divider>,
    /// The active pane the session last reported for the shown screen. A
    /// change means the session moved focus (a split, a focus command), and
    /// keyboard focus follows it.
    active_pane: Option<String>,
    /// Terminals currently on screen; a notification for one of them needs
    /// no desktop banner while the window is active.
    visible_terminals: Vec<String>,
    /// Notification ids already announced. `None` until the first snapshot,
    /// so what was retained before startup is never announced again.
    announced: Option<HashSet<String>>,
}

#[derive(Clone)]
pub struct Window {
    ui: Rc<Ui>,
    state: Rc<RefCell<State>>,
    /// True while widgets are rebuilt, so signal handlers fired by the
    /// rebuild itself do not re-enter the state.
    building: Rc<Cell<bool>>,
    /// The thickness of a divider in pixels, measured from the last layout.
    handle: Rc<Cell<i32>>,
}

/// One divider on screen and the ratio it last had or reported.
struct Divider {
    paned: gtk::Paned,
    ratio: Rc<Cell<f64>>,
    /// When the user last moved it. The session echoes each reported ratio,
    /// and an echo that arrives during a drag must not pull the divider back.
    moved: Rc<Cell<Option<std::time::Instant>>>,
}

/// Where a pane sits, as owned ids a command thread can use.
/// What one workspace row in the sidebar shows.
#[derive(Debug)]
struct SidebarRow {
    id: String,
    name: String,
    /// The first terminal's directory, shortened for display.
    cwd: String,
    unread: usize,
    agent: Option<AgentState>,
    account: String,
    branch: String,
    dirty: bool,
    terminals: usize,
    /// The newest unread notification's text.
    note: String,
}

/// What a drag in progress carries. Drags never leave the window, so the
/// payload stays here and the drop reads it back.
#[derive(Clone)]
enum Dragged {
    Tab(PanePath, TabId),
    Workspace(WorkspaceId),
}

#[derive(Clone)]
struct PanePath {
    workspace: WorkspaceId,
    screen: ScreenId,
    pane: PaneId,
}

impl PanePath {
    fn handle(&self, client: &Client) -> Pane {
        client
            .current_session()
            .workspace(self.workspace.clone())
            .screen(self.screen.clone())
            .pane(self.pane.clone())
    }
}

impl Window {
    /// `remote` is the SSH link of a window that shows another machine's
    /// session; the link ends when the window closes.
    pub fn new(
        app: &adw::Application,
        backend: Backend,
        browser_provider: BrowserProvider,
        remote: Option<Remote>,
    ) -> Self {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(CSS);
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let sidebar = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["navigation-sidebar"])
            .build();
        let sidebar_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&sidebar)
            .build();
        let sidebar_header = adw::HeaderBar::builder()
            .title_widget(&adw::WindowTitle::new(
                "Workspaces",
                remote.as_ref().map_or("", |remote| remote.host.as_str()),
            ))
            .show_end_title_buttons(false)
            .build();
        let new_workspace = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text("Nyt workspace (Ctrl+Shift+N)")
            .action_name("win.new-workspace")
            .build();
        sidebar_header.pack_end(&new_workspace);
        let sidebar_view = adw::ToolbarView::new();
        sidebar_view.add_top_bar(&sidebar_header);
        // A sidebar plugin of the session shows under the workspaces.
        let plugin_holder = adw::Bin::builder().visible(false).height_request(160).build();
        let sidebar_body = gtk::Paned::builder()
            .orientation(gtk::Orientation::Vertical)
            .start_child(&sidebar_scroll)
            .end_child(&plugin_holder)
            .resize_end_child(true)
            .shrink_start_child(false)
            .build();
        sidebar_view.set_content(Some(&sidebar_body));

        let title = adw::WindowTitle::new("Limux", "");
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        let toggle = gtk::Button::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text("Sidebar (Ctrl+Shift+B)")
            .action_name("win.toggle-sidebar")
            .build();
        header.pack_start(&toggle);
        let menu = gio::Menu::new();
        let workspace_menu = gio::Menu::new();
        workspace_menu.append(Some("Nyt vindue"), Some("app.new-window"));
        workspace_menu.append(Some("Forbind til SSH-vært…"), Some("app.connect-ssh"));
        workspace_menu.append(Some("Nyt workspace"), Some("win.new-workspace"));
        workspace_menu.append(Some("Åbn mappe som workspace…"), Some("win.open-folder"));
        workspace_menu.append(Some("Omdøb workspace…"), Some("win.rename-workspace"));
        workspace_menu.append(Some("Claude-konto…"), Some("win.claude-account"));
        workspace_menu.append(Some("Luk workspace…"), Some("win.close-workspace"));
        menu.append_section(None, &workspace_menu);
        let pane_menu = gio::Menu::new();
        pane_menu.append(Some("Split højre"), Some("win.split-right"));
        pane_menu.append(Some("Split ned"), Some("win.split-down"));
        pane_menu.append(Some("Ny fane"), Some("win.new-tab"));
        pane_menu.append(Some("Ny browser-fane"), Some("win.new-browser"));
        pane_menu.append(Some("Søg i terminalen"), Some("win.find"));
        pane_menu.append(Some("Vis ændringer"), Some("win.changes"));
        pane_menu.append(Some("Agent-chat"), Some("win.agent-chat"));
        pane_menu.append(Some("Luk fane"), Some("win.close-tab"));
        menu.append_section(None, &pane_menu);
        let engine_menu = gio::Menu::new();
        engine_menu.append(Some("Indstillinger"), Some("win.preferences"));
        engine_menu.append(Some("Plugins"), Some("win.plugins"));
        engine_menu.append(Some("Genstart motoren"), Some("win.restart-engine"));
        menu.append_section(None, &engine_menu);
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Menu")
            .menu_model(&menu)
            .build();
        header.pack_end(&menu_button);
        let unread = gtk::Label::builder().css_classes(["tm-unread"]).visible(false).build();
        let bell_content = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        bell_content.append(&gtk::Image::from_icon_name("preferences-system-notifications-symbolic"));
        bell_content.append(&unread);
        let notes = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let notes_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(420)
            .min_content_width(380)
            .child(&notes)
            .build();
        let notes_title = gtk::Label::builder()
            .label("Notifikationer")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["title-4"])
            .build();
        let mark_read = gtk::Button::builder()
            .label("Markér alle læst")
            .css_classes(["flat"])
            .action_name("win.mark-all-read")
            .build();
        let notes_head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        notes_head.append(&notes_title);
        notes_head.append(&mark_read);
        let jump = gtk::Button::builder()
            .label("Gå til nyeste ulæste")
            .css_classes(["suggested-action"])
            .action_name("win.jump-unread")
            .build();
        let notes_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        notes_box.set_margin_top(10);
        notes_box.set_margin_bottom(10);
        notes_box.set_margin_start(10);
        notes_box.set_margin_end(10);
        notes_box.append(&notes_head);
        notes_box.append(&notes_scroll);
        notes_box.append(&jump);
        let notes_popover = gtk::Popover::builder().child(&notes_box).build();
        let bell = gtk::MenuButton::builder()
            .child(&bell_content)
            .tooltip_text("Notifikationer (Ctrl+Shift+I)")
            .popover(&notes_popover)
            .build();
        header.pack_end(&bell);

        let content = adw::Bin::new();
        let content_view = adw::ToolbarView::new();
        content_view.add_top_bar(&header);
        let search_entry = gtk::SearchEntry::builder()
            .placeholder_text("Søg i terminalen")
            .hexpand(true)
            .build();
        let search_count = gtk::Label::builder().css_classes(["dim-label"]).build();
        let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        search_row.append(&search_entry);
        search_row.append(&search_count);
        let search_bar = gtk::SearchBar::builder().child(&search_row).show_close_button(true).build();
        search_bar.connect_entry(&search_entry);
        content_view.add_top_bar(&search_bar);
        content_view.set_content(Some(&content));

        let split = adw::OverlaySplitView::builder()
            .sidebar(&sidebar_view)
            .content(&content_view)
            .min_sidebar_width(200.0)
            .max_sidebar_width(280.0)
            .build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&split));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Limux")
            .default_width(1280)
            .default_height(800)
            .content(&toasts)
            .build();

        let this = Self {
            ui: Rc::new(Ui {
                window,
                toasts,
                split,
                sidebar,
                content,
                title,
                unread,
                bell,
                notes,
                search_bar,
                search_entry,
                search_count,
                plugin_holder,
            }),
            state: Rc::new(RefCell::new(State {
                backend,
                settings: Settings::load(),
                accounts: Accounts::load(),
                tree: Tree::default(),
                connected: false,
                error: None,
                selected: None,
                follow_focus: false,
                terminals: HashMap::new(),
                browsers: HashMap::new(),
                provider: browser_provider,
                browser_tabs: BrowserTabs::new(),
                focused_terminal: None,
                last_account: None,
                git: HashMap::new(),
                populated: HashSet::new(),
                sidebar_plugin: None,
                remote,
                dragged: None,
                search_target: None,
                focused_pane: None,
                sidebar_signature: String::new(),
                content_signature: String::from("\u{0}"),
                labels_signature: String::new(),
                tab_buttons: HashMap::new(),
                dividers: HashMap::new(),
                active_pane: None,
                visible_terminals: Vec::new(),
                announced: None,
            })),
            building: Rc::new(Cell::new(false)),
            handle: Rc::new(Cell::new(1)),
        };
        this.install_actions(app);
        this.apply_theme();
        this.connect_search();
        // A closed window gives up its attachments and its connection; the
        // terminals live on in the session.
        let closing = this.clone();
        this.ui.window.connect_close_request(move |_| {
            let mut state = closing.state.borrow_mut();
            for view in state.terminals.values() {
                view.release();
            }
            for view in state.browsers.values() {
                view.release();
            }
            state.terminals.clear();
            state.browsers.clear();
            state.backend.stop();
            state.remote = None;
            glib::Propagation::Proceed
        });
        this.connect_sidebar();
        this.watch_git();
        this.connect_notifications(app);
        this.refresh();
        this
    }

    pub fn present(&self) {
        self.ui.window.present();
    }

    pub fn widget(&self) -> &adw::ApplicationWindow {
        &self.ui.window
    }

    pub fn handle(&self, event: UiEvent) {
        match event {
            UiEvent::Connected(snapshot) => {
                let mut state = self.state.borrow_mut();
                let reconnected = !state.connected;
                state.tree.replace(*snapshot);
                state.connected = true;
                state.error = None;
                let terminals: Vec<TerminalView> = state.terminals.values().cloned().collect();
                let browsers: Vec<BrowserView> = state.browsers.values().cloned().collect();
                if reconnected {
                    state.provider.session_restarted();
                    state.browser_tabs.clear();
                }
                drop(state);
                if reconnected {
                    for terminal in terminals {
                        terminal.detach();
                    }
                    for browser in browsers {
                        browser.detach();
                    }
                    self.attach_sidebar_plugin();
                }
                self.close_emptied_workspaces();
                self.announce_notifications();
                self.refresh();
            }
            UiEvent::Delta(changes) => {
                let mut state = self.state.borrow_mut();
                for change in changes {
                    state.tree.apply(change);
                }
                drop(state);
                self.close_emptied_workspaces();
                self.announce_notifications();
                self.refresh();
            }
            UiEvent::Disconnected(error) => {
                let mut state = self.state.borrow_mut();
                state.connected = false;
                state.error = Some(error);
                drop(state);
                self.refresh();
            }
            UiEvent::Terminal { id, item } => {
                let view = self.state.borrow().terminals.get(&id).cloned();
                if let Some(view) = view {
                    view.apply(item);
                }
            }
            UiEvent::TerminalEnded { id, attachment, error } => {
                let state = self.state.borrow();
                let connected = state.connected;
                let view = state.terminals.get(&id).cloned();
                drop(state);
                // While disconnected every stream ends; the reconnect
                // re-attaches them, so only a live session's end is final.
                if let (Some(view), true) = (view, connected) {
                    view.ended(attachment, error);
                }
            }
            UiEvent::Browser { id, item } => {
                let view = self.state.borrow().browsers.get(&id).cloned();
                if let Some(view) = view {
                    view.apply(item);
                }
            }
            UiEvent::BrowserEnded { id, error } => {
                let state = self.state.borrow();
                let connected = state.connected;
                let view = state.browsers.get(&id).cloned();
                drop(state);
                if let (Some(view), true) = (view, connected) {
                    view.ended(error);
                }
            }
            UiEvent::Sidebar(item) => {
                let view = self.state.borrow().sidebar_plugin.clone();
                if let Some(view) = view {
                    view.apply_sidebar(item);
                }
            }
            UiEvent::SidebarEnded(error) => {
                if let Some(error) = error {
                    eprintln!("limux: sidebar-plugin: {error}");
                }
                self.state.borrow_mut().sidebar_plugin = None;
                self.ui.plugin_holder.set_child(gtk::Widget::NONE);
                self.ui.plugin_holder.set_visible(false);
            }
            UiEvent::Failed(message) => {
                self.ui.toasts.add_toast(adw::Toast::new(&message));
            }
        }
    }

    /// The shortcut of an action: the user's choice, else the default.
    fn accel_for(&self, action: &str) -> String {
        let state = self.state.borrow();
        state.settings.shortcuts.get(action).cloned().unwrap_or_else(|| default_accel(action).to_owned())
    }

    /// Makes the application use the action's current shortcut.
    fn apply_accel(&self, action: &str) {
        let Some(app) = self.ui.window.application() else { return };
        let chosen = self.state.borrow().settings.shortcuts.get(action).cloned();
        let accels: Vec<String> = match (chosen, action) {
            (Some(accel), _) => vec![accel],
            // The keypad and the unshifted plus key zoom as well.
            (None, "zoom-in") => vec!["<Ctrl>plus".into(), "<Ctrl>equal".into(), "<Ctrl>KP_Add".into()],
            (None, "zoom-out") => vec!["<Ctrl>minus".into(), "<Ctrl>KP_Subtract".into()],
            (None, _) => vec![default_accel(action).to_owned()],
        };
        let accels: Vec<&str> = accels.iter().map(String::as_str).filter(|a| !a.is_empty()).collect();
        app.set_accels_for_action(&format!("win.{action}"), &accels);
    }

    fn install_actions(&self, app: &adw::Application) {
        let add = |name: &str, run: Box<dyn Fn(&Window)>| {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| run(&this));
            self.ui.window.add_action(&action);
            self.apply_accel(name);
        };
        add(
            "new-window",
            Box::new(|w| {
                if let Some(app) = w.ui.window.application() {
                    app.activate_action("new-window", None);
                }
            }),
        );
        add(
            "connect-ssh",
            Box::new(|w| {
                if let Some(app) = w.ui.window.application() {
                    app.activate_action("connect-ssh", None);
                }
            }),
        );
        add("new-workspace", Box::new(Window::new_workspace));
        add("split-right", Box::new(|w| w.split(Direction::Right)));
        add("split-down", Box::new(|w| w.split(Direction::Down)));
        add("new-tab", Box::new(Window::new_tab));
        add("close-tab", Box::new(Window::close_tab));
        add("paste", Box::new(Window::paste));
        add("copy", Box::new(Window::copy));
        add("new-browser", Box::new(Window::new_browser));
        add("command-palette", Box::new(Window::command_palette));
        add("find", Box::new(Window::find));
        add("changes", Box::new(Window::show_changes));
        add("agent-chat", Box::new(Window::show_agent_chat));
        add("open-folder", Box::new(Window::choose_folder));
        add("zoom-in", Box::new(|w| w.zoom(1.0)));
        add("zoom-out", Box::new(|w| w.zoom(-1.0)));
        add("zoom-reset", Box::new(|w| w.zoom(0.0)));
        add("show-notifications", Box::new(|w| w.ui.bell.popup()));
        add("jump-unread", Box::new(Window::jump_unread));
        add("mark-all-read", Box::new(Window::mark_all_read));
        add("focus-left", Box::new(|w| w.focus_direction(Direction::Left)));
        add("focus-right", Box::new(|w| w.focus_direction(Direction::Right)));
        add("focus-up", Box::new(|w| w.focus_direction(Direction::Up)));
        add("focus-down", Box::new(|w| w.focus_direction(Direction::Down)));
        add("rename-workspace", Box::new(Window::rename_workspace));
        add("close-workspace", Box::new(Window::close_workspace));
        add("fill-workspace", Box::new(Window::fill_workspace));
        add("close-empty-workspace", Box::new(Window::close_empty_workspace));
        add("claude-account", Box::new(Window::choose_claude_account));
        for index in 1..=9usize {
            let name = format!("workspace-{index}");
            add(&name, Box::new(move |w| w.select_workspace_at(index - 1)));
            app.set_accels_for_action(&format!("win.{name}"), &[&format!("<Alt>{index}")]);
        }
        add(
            "toggle-sidebar",
            Box::new(|w| w.ui.split.set_show_sidebar(!w.ui.split.shows_sidebar())),
        );
        add("preferences", Box::new(Window::show_preferences));
        add("plugins", Box::new(Window::show_plugins));
        add("restart-engine", Box::new(Window::restart_engine));
    }

    /// Keeps the branch shown on each workspace row current. Git runs off the
    /// main thread, once per directory, every few seconds.
    fn watch_git(&self) {
        let this = self.clone();
        let tick = move || {
            if !this.ui.window.is_visible() && this.state.borrow().backend.is_stopped() {
                return glib::ControlFlow::Break;
            }
            let directories: Vec<String> = {
                let state = this.state.borrow();
                let mut found: Vec<String> = state
                    .tree
                    .terminals
                    .values()
                    .filter(|terminal| !terminal.tab_ids.is_empty())
                    .filter_map(|terminal| terminal.cwd.clone())
                    .collect();
                found.sort();
                found.dedup();
                found
            };
            if directories.is_empty() {
                return glib::ControlFlow::Continue;
            }
            let (results, results_rx) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let read: HashMap<String, (String, bool)> = directories
                    .into_iter()
                    .filter_map(|directory| {
                        let summary = crate::gitdiff::summary(std::path::Path::new(&directory))?;
                        Some((directory, summary))
                    })
                    .collect();
                let _ = results.send_blocking(read);
            });
            let this = this.clone();
            glib::spawn_future_local(async move {
                let Ok(read) = results_rx.recv().await else { return };
                let changed = {
                    let mut state = this.state.borrow_mut();
                    let changed = state.git != read;
                    state.git = read;
                    changed
                };
                if changed {
                    this.refresh_sidebar();
                }
            });
            glib::ControlFlow::Continue
        };
        tick();
        glib::timeout_add_local(std::time::Duration::from_secs(4), tick);
    }

    fn connect_sidebar(&self) {
        let this = self.clone();
        self.ui.sidebar.connect_row_selected(move |_, row| {
            if this.building.get() {
                return;
            }
            let Some(row) = row else { return };
            let id = row.widget_name().to_string();
            let mut state = this.state.borrow_mut();
            if state.selected.as_deref() == Some(id.as_str()) {
                return;
            }
            state.selected = Some(id);
            state.follow_focus = false;
            drop(state);
            this.refresh();
        });
    }

    // ---- actions -------------------------------------------------------

    fn new_workspace(&self) {
        let this = self.clone();
        self.ask_account(move |account| {
            let (created, created_rx) = async_channel::bounded(1);
            {
                let mut state = this.state.borrow_mut();
                state.follow_focus = true;
                state.backend.run(move |client| {
                    let workspace = client.current_session().create_workspace(None)?.resource;
                    let _ = created.send_blocking(workspace.refresh()?.id);
                    Ok(())
                });
            }
            this.remember_account(created_rx, account);
        });
    }

    /// Asks which Claude Code account a new workspace uses, when there is
    /// more than one and the user has not settled on one, then runs `create`
    /// with the choice (`None` leaves the default in charge).
    fn ask_account(&self, create: impl Fn(Option<String>) + 'static) {
        let profiles = accounts::profiles();
        let (ask, default) = {
            let state = self.state.borrow();
            (state.settings.ask_claude_account, state.accounts.default.clone())
        };
        if !ask || profiles.len() < 2 {
            create(None);
            return;
        }
        let labels: Vec<String> = profiles
            .iter()
            .map(|profile| format!("{} ({})", profile.name, shorten_home(&profile.dir)))
            .collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let choice = gtk::DropDown::from_strings(&labels);
        let preselected = self
            .state
            .borrow()
            .last_account
            .clone()
            .or(default)
            .and_then(|dir| profiles.iter().position(|profile| profile.dir == dir))
            .unwrap_or(0);
        choice.set_selected(preselected as u32);
        let always = gtk::CheckButton::builder().label("Brug altid denne, og spørg ikke igen").build();
        let fields = gtk::Box::new(gtk::Orientation::Vertical, 10);
        fields.append(&choice);
        fields.append(&always);
        let dialog = adw::AlertDialog::builder()
            .heading("Claude-konto til workspacet")
            .body("Kontoen bruges, når claude startes i workspacets terminaler. Den kan ændres senere i menuen.")
            .extra_child(&fields)
            .close_response("cancel")
            .default_response("create")
            .build();
        dialog.add_responses(&[("cancel", "Annullér"), ("create", "Opret")]);
        dialog.set_response_appearance("create", adw::ResponseAppearance::Suggested);
        let this = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "create" {
                return;
            }
            let Some(dir) = profiles.get(choice.selected() as usize).map(|p| p.dir.clone()) else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                state.last_account = Some(dir.clone());
                if always.is_active() {
                    state.accounts.default = Some(dir.clone());
                    state.settings.ask_claude_account = false;
                    let saved = state.accounts.save().and(state.settings.save());
                    drop(state);
                    this.report_save(saved);
                }
            }
            create(Some(dir));
        });
        dialog.present(Some(&self.ui.window));
    }

    /// Finishes a workspace this window created, once the session reports
    /// its id: stores the chosen account, then starts `claude` in its first
    /// terminal. The account is saved first, because the launch reads it.
    fn remember_account(
        &self,
        created: async_channel::Receiver<WorkspaceId>,
        account: Option<String>,
    ) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let Ok(id) = created.recv().await else { return };
            if let Some(account) = account {
                let saved = {
                    let mut state = this.state.borrow_mut();
                    state.accounts.workspaces.insert(id.as_str().to_owned(), account);
                    state.accounts.save()
                };
                this.report_save(saved);
                this.refresh_sidebar();
            }
            let state = this.state.borrow();
            if !state.settings.auto_claude {
                return;
            }
            let command = state.settings.claude_command();
            state.backend.run(move |client| {
                let session = client.current_session();
                for screen in session.workspace(id).screens()? {
                    if let Some(pane) = screen.panes()?.first() {
                        return start_claude_in(client, pane, command);
                    }
                }
                Ok(())
            });
        });
    }

    /// Changes the terminal font size by `step` points; zero resets it.
    fn zoom(&self, step: f64) {
        let mut state = self.state.borrow_mut();
        if step == 0.0 {
            state.settings.font_size = crate::settings::DEFAULT_FONT_SIZE;
        } else {
            state.settings.zoom(step);
        }
        drop(state);
        self.apply_font();
    }

    /// Shows the session's sidebar plugin under the workspaces, if the
    /// session has one configured.
    fn attach_sidebar_plugin(&self) {
        let (results, results_rx) = async_channel::bounded(1);
        self.state.borrow().backend.run(move |client| {
            let probe = SidebarEnsureOptions { size: Size { cols: 30, rows: 12 }, relaunch: None };
            // A session without a plugin refuses; that is not a failure.
            let configured = client.current_session().ensure_sidebar_view(probe).is_ok();
            let _ = results.send_blocking(configured);
            Ok(())
        });
        let this = self.clone();
        glib::spawn_future_local(async move {
            if results_rx.recv().await != Ok(true) {
                return;
            }
            let view = {
                let mut state = this.state.borrow_mut();
                let view = TerminalView::new_sidebar(&state.backend, &state.settings.font());
                state.sidebar_plugin = Some(view.clone());
                view
            };
            this.ui.plugin_holder.set_child(Some(&view.area));
            this.ui.plugin_holder.set_visible(true);
        });
    }

    /// Saves the settings and gives every terminal the current font.
    fn apply_font(&self) {
        let state = self.state.borrow();
        let font = state.settings.font();
        let saved = state.settings.save();
        let views: Vec<TerminalView> =
            state.terminals.values().chain(state.sidebar_plugin.as_ref()).cloned().collect();
        drop(state);
        for view in views {
            view.set_font(&font);
        }
        self.report_save(saved);
    }

    fn report_save(&self, saved: std::io::Result<()>) {
        if let Err(error) = saved {
            self.ui.toasts.add_toast(adw::Toast::new(&format!("Kunne ikke gemme indstillinger: {error}")));
        }
    }

    fn choose_folder(&self) {
        let dialog = gtk::FileDialog::builder().title("Åbn mappe som workspace").modal(true).build();
        let this = self.clone();
        dialog.select_folder(Some(&self.ui.window), gio::Cancellable::NONE, move |result| {
            if let Some(path) = result.ok().and_then(|folder| folder.path()) {
                this.open_folder(&path);
            }
        });
    }

    /// Creates a workspace named after the folder with one terminal in it.
    pub fn open_folder(&self, path: &std::path::Path) {
        let Some(cwd) = path.to_str().map(str::to_owned) else {
            self.ui.toasts.add_toast(adw::Toast::new("Mappens sti er ikke gyldig tekst"));
            return;
        };
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map_or_else(|| cwd.clone(), str::to_owned);
        let size = self.focused_size();
        let this = self.clone();
        self.ask_account(move |account| {
            let (created, created_rx) = async_channel::bounded(1);
            let (name, cwd) = (name.clone(), cwd.clone());
            let mut state = this.state.borrow_mut();
            state.follow_focus = true;
            state.backend.run(move |client| {
            let workspace = client.current_session().create_empty_workspace(Some(name))?.resource;
            let _ = created.send_blocking(workspace.refresh()?.id);
            let screen = workspace.create_screen(CreateScreenOptions::default())?.resource;
            // A new screen comes with a pane and a shell in the engine's own
            // directory. The folder's shell replaces that one.
            match screen.panes()?.into_iter().next() {
                Some(pane) => {
                    let initial = pane.tabs()?;
                    pane.create_terminal(TerminalCreateOptions {
                        cwd: Some(cwd),
                        size,
                        ..TerminalCreateOptions::default()
                    })?;
                    // Closing only the tab would leave its shell running unseen.
                    for tab in initial {
                        match tab.refresh()?.content_id {
                            TabContentId::Terminal(id) => {
                                client.current_session().terminal(id).close()?;
                            }
                            TabContentId::Browser(_) => {
                                tab.close()?;
                            }
                        }
                    }
                }
                None => {
                    screen.create_pane(CreatePaneOptions {
                        cwd: Some(cwd),
                        size,
                        correlation_key: None,
                    })?;
                }
            }
            workspace.focus().map(drop)
            });
            drop(state);
            this.remember_account(created_rx, account);
        });
    }

    /// The pane holding the focused terminal, else the shown screen's active pane.
    fn current_pane(&self) -> Option<PanePath> {
        let state = self.state.borrow();
        let tree = &state.tree;
        let from_focus = state
            .focused_pane
            .as_deref()
            .and_then(|pane| tree.panes.get(pane))
            .map(|pane| pane.id.clone());
        let pane_id = from_focus.or_else(|| {
            let screen = tree.screen_of(state.selected.as_deref()?)?;
            Some(screen.layout.active_pane_id.clone())
        })?;
        let pane = tree.panes.get(pane_id.as_str())?;
        let screen = tree.screens.get(pane.screen_id.as_str())?;
        Some(PanePath {
            workspace: screen.workspace_id.clone(),
            screen: screen.id.clone(),
            pane: pane_id,
        })
    }

    /// The grid of the focused terminal, used to start new shells close to
    /// their final size instead of at 80x24 followed by a reflow.
    fn focused_size(&self) -> Option<Size> {
        let state = self.state.borrow();
        let view = state.terminals.get(state.focused_terminal.as_deref()?)?;
        Some(view.size()).filter(|size| size.cols >= 2 && size.rows >= 1)
    }

    /// The working directory of the focused terminal; new shells start there.
    fn focused_cwd(&self) -> Option<String> {
        let state = self.state.borrow();
        state.tree.terminals.get(state.focused_terminal.as_deref()?)?.cwd.clone()
    }

    fn split(&self, direction: Direction) {
        let Some(path) = self.current_pane() else { return };
        let cwd = self.focused_cwd();
        let size = self.focused_size().map(|size| match direction {
            Direction::Left | Direction::Right => Size { cols: (size.cols / 2).max(2), ..size },
            Direction::Up | Direction::Down => Size { rows: (size.rows / 2).max(1), ..size },
        });
        let claude = self.claude_for_tabs();
        self.state.borrow().backend.run(move |client| {
            let pane = path
                .handle(client)
                .split(SplitOptions {
                    direction,
                    ratio: None,
                    viewport_width: None,
                    cwd,
                    size,
                    correlation_key: None,
                })?
                .resource;
            match claude {
                Some(command) => start_claude_in(client, &pane, command),
                None => Ok(()),
            }
        });
    }

    fn focus_direction(&self, direction: Direction) {
        let Some(path) = self.current_pane() else { return };
        self.state
            .borrow()
            .backend
            .run(move |client| path.handle(client).focus_direction(direction).map(drop));
    }

    /// Opens the search bar for the focused terminal.
    fn find(&self) {
        let target = self.state.borrow().focused_terminal.clone();
        if target.is_none() {
            return;
        }
        self.state.borrow_mut().search_target = target;
        self.ui.search_bar.set_search_mode(true);
        self.ui.search_entry.grab_focus();
        self.run_search();
    }

    fn search_view(&self) -> Option<TerminalView> {
        let state = self.state.borrow();
        state.terminals.get(state.search_target.as_deref()?).cloned()
    }

    fn show_search_count(&self, count: usize, current: Option<usize>) {
        let text = match current {
            Some(index) => format!("{} af {count}", index + 1),
            None if self.ui.search_entry.text().is_empty() => String::new(),
            None => "Ingen fund".to_owned(),
        };
        self.ui.search_count.set_label(&text);
    }

    fn run_search(&self) {
        let Some(view) = self.search_view() else { return };
        let this = self.clone();
        view.search(self.ui.search_entry.text().as_str(), move |count, current| {
            this.show_search_count(count, current);
        });
    }

    fn search_step(&self, older: bool) {
        if let Some((index, count)) = self.search_view().and_then(|view| view.search_step(older)) {
            self.show_search_count(count, Some(index));
        }
    }

    /// The search bar closed: drop the highlights and return the keyboard.
    fn end_search(&self) {
        let view = self.search_view();
        self.state.borrow_mut().search_target = None;
        self.ui.search_count.set_label("");
        if let Some(view) = view {
            view.clear_search();
            view.area.grab_focus();
        }
    }

    fn connect_search(&self) {
        let this = self.clone();
        self.ui.search_entry.connect_search_changed(move |_| this.run_search());
        // Enter walks back through history, as in a pager; Shift+Enter forward.
        let this = self.clone();
        self.ui.search_entry.connect_activate(move |_| this.search_step(true));
        let this = self.clone();
        self.ui.search_entry.connect_next_match(move |_| this.search_step(false));
        let this = self.clone();
        self.ui.search_entry.connect_previous_match(move |_| this.search_step(true));
        let keys = gtk::EventControllerKey::new();
        let this = self.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let enter = matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter);
            if enter && modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                this.search_step(false);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.ui.search_entry.add_controller(keys);
        let this = self.clone();
        self.ui.search_bar.connect_search_mode_enabled_notify(move |bar| {
            if !bar.is_search_mode() {
                this.end_search();
            }
        });
    }

    fn copy(&self) {
        let state = self.state.borrow();
        let text = state
            .focused_terminal
            .as_deref()
            .and_then(|id| state.terminals.get(id))
            .and_then(TerminalView::selection_text);
        if let Some(text) = text {
            self.ui.window.clipboard().set_text(&text);
        }
    }

    fn select_workspace_at(&self, index: usize) {
        let mut state = self.state.borrow_mut();
        let Some(id) =
            state.tree.workspaces_sorted().get(index).map(|w| w.id.as_str().to_owned())
        else {
            return;
        };
        state.selected = Some(id);
        state.follow_focus = false;
        drop(state);
        self.refresh();
    }

    fn selected_workspace(&self) -> Option<(WorkspaceId, String)> {
        let state = self.state.borrow();
        let workspace = state.tree.workspaces.get(state.selected.as_deref()?)?;
        Some((workspace.id.clone(), workspace.name.clone()))
    }

    fn rename_workspace(&self) {
        let Some((id, name)) = self.selected_workspace() else { return };
        let entry = gtk::Entry::builder().text(&name).activates_default(true).build();
        let dialog = adw::AlertDialog::builder()
            .heading("Omdøb workspace")
            .extra_child(&entry)
            .close_response("cancel")
            .default_response("rename")
            .build();
        dialog.add_responses(&[("cancel", "Annullér"), ("rename", "Omdøb")]);
        dialog.set_response_appearance("rename", adw::ResponseAppearance::Suggested);
        // Without this the default button has the keyboard and typing is lost.
        dialog.set_focus(Some(&entry));
        let backend = self.state.borrow().backend.clone();
        dialog.connect_response(None, move |_, response| {
            let name = entry.text().trim().to_owned();
            if response != "rename" || name.is_empty() {
                return;
            }
            let id = id.clone();
            backend.run(move |client| {
                client.current_session().workspace(id).rename(name).map(drop)
            });
        });
        dialog.present(Some(&self.ui.window));
    }

    /// Lets the user pick the Claude Code profile for the selected workspace
    /// and the one workspaces without their own choice use.
    fn choose_claude_account(&self) {
        let Some((id, name)) = self.selected_workspace() else { return };
        let workspace = id.as_str().to_owned();
        let profiles = accounts::profiles();
        let (current, default) = {
            let state = self.state.borrow();
            (state.accounts.workspaces.get(&workspace).cloned(), state.accounts.default.clone())
        };
        // Row 0 is "no choice"; the profiles follow in order.
        let dropdown = |first: &str, chosen: Option<&String>| {
            let mut labels = vec![first.to_owned()];
            labels.extend(profiles.iter().map(|profile| {
                format!("{} ({})", profile.name, shorten_home(&profile.dir))
            }));
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            let dropdown = gtk::DropDown::from_strings(&labels);
            let index = chosen
                .and_then(|dir| profiles.iter().position(|profile| &profile.dir == dir))
                .map_or(0, |index| index + 1);
            dropdown.set_selected(index as u32);
            dropdown
        };
        let own = dropdown("Standardkontoen", current.as_ref());
        let fallback = dropdown("Claudes egen (ingen valgt)", default.as_ref());
        let grid = gtk::Grid::builder().row_spacing(8).column_spacing(12).build();
        let caption = |text: &str| gtk::Label::builder().label(text).xalign(0.0).build();
        grid.attach(&caption("Dette workspace"), 0, 0, 1, 1);
        grid.attach(&own, 1, 0, 1, 1);
        grid.attach(&caption("Standardkonto"), 0, 1, 1, 1);
        grid.attach(&fallback, 1, 1, 1, 1);
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Claude-konto for \u{201c}{name}\u{201d}"))
            .body("Gælder næste gang claude startes i workspacets terminaler. En terminal, der selv sætter CLAUDE_CONFIG_DIR, beholder sin egen.")
            .extra_child(&grid)
            .close_response("cancel")
            .default_response("save")
            .build();
        dialog.add_responses(&[("cancel", "Annullér"), ("save", "Gem")]);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        let this = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "save" {
                return;
            }
            let pick = |dropdown: &gtk::DropDown| {
                (dropdown.selected() as usize)
                    .checked_sub(1)
                    .and_then(|index| profiles.get(index))
                    .map(|profile| profile.dir.clone())
            };
            let saved = {
                let mut state = this.state.borrow_mut();
                match pick(&own) {
                    Some(dir) => state.accounts.workspaces.insert(workspace.clone(), dir),
                    None => state.accounts.workspaces.remove(&workspace),
                };
                state.accounts.default = pick(&fallback);
                state.accounts.save()
            };
            if let Err(error) = saved {
                this.ui.toasts.add_toast(adw::Toast::new(&format!("Kunne ikke gemme Claude-konto: {error}")));
            }
            this.refresh_sidebar();
        });
        dialog.present(Some(&self.ui.window));
    }

    fn close_workspace(&self) {
        let Some((id, name)) = self.selected_workspace() else { return };
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Luk workspace \u{201c}{name}\u{201d}?"))
            .body("Alle terminaler i workspacet afsluttes.")
            .close_response("cancel")
            .default_response("cancel")
            .build();
        dialog.add_responses(&[("cancel", "Annullér"), ("close", "Luk workspace")]);
        dialog.set_response_appearance("close", adw::ResponseAppearance::Destructive);
        let backend = self.state.borrow().backend.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "close" {
                return;
            }
            let id = id.clone();
            backend.run(move |client| client.current_session().workspace(id).close().map(drop));
        });
        dialog.present(Some(&self.ui.window));
    }

    fn new_tab(&self) {
        let Some(path) = self.current_pane() else { return };
        self.new_tab_in(path);
    }

    /// The command that starts Claude Code in a new tab or split, when the
    /// settings ask for one.
    fn claude_for_tabs(&self) -> Option<&'static str> {
        let state = self.state.borrow();
        state.settings.auto_claude_tabs.then(|| state.settings.claude_command())
    }

    fn new_tab_in(&self, path: PanePath) {
        let size = self.focused_size();
        let cwd = self.focused_cwd();
        let claude = self.claude_for_tabs();
        self.state.borrow().backend.run(move |client| {
            let terminal = path
                .handle(client)
                .create_terminal(TerminalCreateOptions {
                    cwd,
                    size,
                    ..TerminalCreateOptions::default()
                })?
                .resource;
            match claude {
                Some(command) => terminal.write_text(command).map(drop),
                None => Ok(()),
            }
        });
    }

    fn close_tab(&self) {
        let Some(path) = self.current_pane() else { return };
        let tab = {
            let state = self.state.borrow();
            let tabs = state.tree.tabs_of_pane(path.pane.as_str());
            tabs.iter().find(|tab| tab.focused).or(tabs.first()).map(|tab| tab.id.clone())
        };
        if let Some(tab) = tab {
            self.close_tab_at(path, tab);
        }
    }

    fn new_browser(&self) {
        let Some(path) = self.current_pane() else { return };
        self.state.borrow().backend.run(move |client| {
            path.handle(client)
                .create_browser(BrowserCreateOptions {
                    url: "about:blank".to_owned(),
                    name: None,
                    size: None,
                    correlation_key: None,
                })
                .map(drop)
        });
    }

    /// Closes a tab for good. For a terminal that ends the terminal: the
    /// session would otherwise keep it running without any view.
    fn close_tab_at(&self, path: PanePath, tab: TabId) {
        let state = self.state.borrow();
        let content = state.tree.tabs.get(tab.as_str()).map(|tab| tab.content_id.clone());
        state.backend.run(move |client| match content {
            Some(TabContentId::Terminal(id)) => {
                client.current_session().terminal(id).close().map(drop)
            }
            _ => path.handle(client).tab(tab).close().map(drop),
        });
    }

    /// Closes the workspaces whose last pane just went away (the last tab
    /// was closed, or its shell exited). An empty workspace is of no use.
    fn close_emptied_workspaces(&self) {
        let mut state = self.state.borrow_mut();
        let mut emptied = Vec::new();
        let ids: Vec<(String, WorkspaceId)> = state
            .tree
            .workspaces
            .values()
            .map(|workspace| (workspace.id.as_str().to_owned(), workspace.id.clone()))
            .collect();
        for (key, id) in ids {
            if state.tree.pane_count(&key) > 0 {
                state.populated.insert(key);
            } else if state.populated.remove(&key) {
                emptied.push(id);
            }
        }
        for id in emptied {
            state.backend.run(move |client| {
                // Another window may have closed it first.
                let _ = client.current_session().workspace(id).close();
                Ok(())
            });
        }
    }

    /// Gives the selected, empty workspace a terminal.
    fn fill_workspace(&self) {
        let Some((id, _)) = self.selected_workspace() else { return };
        let screen = {
            let state = self.state.borrow();
            state.tree.screen_of(id.as_str()).map(|screen| screen.id.clone())
        };
        let size = self.focused_size();
        let claude = {
            let state = self.state.borrow();
            state.settings.auto_claude.then(|| state.settings.claude_command())
        };
        self.state.borrow().backend.run(move |client| {
            let workspace = client.current_session().workspace(id);
            let screen = match screen {
                Some(screen) => {
                    let screen = workspace.screen(screen);
                    screen.create_pane(CreatePaneOptions { cwd: None, size, correlation_key: None })?;
                    screen
                }
                None => workspace.create_screen(CreateScreenOptions::default())?.resource,
            };
            match (screen.panes()?.first(), claude) {
                (Some(pane), Some(command)) => start_claude_in(client, pane, command),
                _ => Ok(()),
            }
        });
    }

    /// Closes the selected workspace without asking; it has nothing in it.
    fn close_empty_workspace(&self) {
        let Some((id, _)) = self.selected_workspace() else { return };
        self.state
            .borrow()
            .backend
            .run(move |client| client.current_session().workspace(id).close().map(drop));
    }

    fn empty_workspace_page(&self) -> gtk::Widget {
        let fill = gtk::Button::builder()
            .label("Ny terminal")
            .css_classes(["suggested-action", "pill"])
            .action_name("win.fill-workspace")
            .build();
        let close = gtk::Button::builder()
            .label("Luk workspace")
            .css_classes(["pill"])
            .action_name("win.close-empty-workspace")
            .build();
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        buttons.set_halign(gtk::Align::Center);
        buttons.append(&fill);
        buttons.append(&close);
        adw::StatusPage::builder()
            .icon_name("utilities-terminal-symbolic")
            .title("Workspacet er tomt")
            .description("Der er ingen terminaler eller browser-faner i det.")
            .child(&buttons)
            .build()
            .upcast()
    }

    fn rename_tab(&self, path: PanePath, tab: TabId, current: &str) {
        let entry = gtk::Entry::builder()
            .text(current)
            .placeholder_text("Tomt navn viser terminalens titel")
            .activates_default(true)
            .build();
        let dialog = adw::AlertDialog::builder()
            .heading("Omdøb fane")
            .extra_child(&entry)
            .close_response("cancel")
            .default_response("rename")
            .build();
        dialog.add_responses(&[("cancel", "Annullér"), ("rename", "Omdøb")]);
        dialog.set_response_appearance("rename", adw::ResponseAppearance::Suggested);
        // Without this the default button has the keyboard and typing is lost.
        dialog.set_focus(Some(&entry));
        let backend = self.state.borrow().backend.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "rename" {
                return;
            }
            let name = entry.text().trim().to_owned();
            let (path, tab) = (path.clone(), tab.clone());
            backend.run(move |client| {
                let tab = path.handle(client).tab(tab);
                // An empty name clears it, so the terminal's title shows again.
                if name.is_empty() { tab.clear_name().map(drop) } else { tab.rename(name).map(drop) }
            });
        });
        dialog.present(Some(&self.ui.window));
    }

    fn focus_tab(&self, path: PanePath, tab: TabId) {
        self.state
            .borrow()
            .backend
            .run(move |client| path.handle(client).tab(tab).focus().map(drop));
    }

    fn paste(&self) {
        let Some(terminal) = self.state.borrow().focused_terminal.clone() else { return };
        let Ok(id) = cmux::TerminalId::parse(terminal) else { return };
        let this = self.clone();
        self.ui.window.clipboard().read_text_async(gio::Cancellable::NONE, move |result| {
            if let Ok(Some(text)) = result {
                this.paste_text(id, text.to_string());
            }
        });
    }

    /// Writes pasted text to a terminal. The session's write operation has
    /// no bracketed-paste flag, so in a shell every newline runs a command;
    /// text with more than one line is therefore confirmed first.
    fn paste_text(&self, id: cmux::TerminalId, text: String) {
        let lines = text.trim_end_matches('\n').lines().count();
        let backend = self.state.borrow().backend.clone();
        let write = move |text: String| {
            backend.run(move |client| {
                client.current_session().terminal(id).write_text(text).map(drop)
            });
        };
        if lines <= 1 {
            write(text);
            return;
        }
        let preview: String = text.lines().take(6).collect::<Vec<_>>().join("\n");
        let preview = gtk::Label::builder()
            .label(preview)
            .xalign(0.0)
            .wrap(false)
            .css_classes(["monospace"])
            .build();
        preview.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Indsæt {lines} linjer?"))
            .body("I en shell køres hver linje som en kommando, så snart den er indsat.")
            .extra_child(&preview)
            .close_response("cancel")
            .default_response("cancel")
            .build();
        dialog.add_responses(&[("cancel", "Annullér"), ("paste", "Indsæt")]);
        dialog.set_response_appearance("paste", adw::ResponseAppearance::Suggested);
        let pending = RefCell::new(Some((write, text)));
        dialog.connect_response(None, move |_, response| {
            if response == "paste"
                && let Some((write, text)) = pending.borrow_mut().take()
            {
                write(text);
            }
        });
        dialog.present(Some(&self.ui.window));
    }

    fn restart_engine(&self) {
        // Only the default session belongs to the systemd unit. A window on
        // another session must not restart the user's engine.
        if let Some(host) = self.state.borrow().remote.as_ref().map(|remote| remote.host.clone()) {
            self.ui.toasts.add_toast(adw::Toast::new(&format!(
                "Sessionen på {host} genstartes ikke herfra"
            )));
            return;
        }
        let session = std::env::var("LIMUX_SESSION").unwrap_or_else(|_| "main".to_owned());
        if session != "main" {
            self.ui.toasts.add_toast(adw::Toast::new(&format!(
                "Sessionen \u{201c}{session}\u{201d} styres ikke af cmux-tui.service"
            )));
            return;
        }
        let result = std::process::Command::new("systemctl")
            .args(["--user", "restart", "cmux-tui.service"])
            .status();
        let message = match result {
            Ok(status) if status.success() => "Motoren genstartes".to_owned(),
            Ok(status) => format!("systemctl --user restart cmux-tui.service: {status}"),
            Err(error) => format!("Kunne ikke køre systemctl: {error}"),
        };
        self.ui.toasts.add_toast(adw::Toast::new(&message));
    }

    fn command_palette(&self) {
        let mut entries: Vec<crate::palette::Entry> = COMMANDS
            .iter()
            .map(|(label, action, _)| {
                let window = self.ui.window.clone();
                let shortcut = accel_label(&self.accel_for(action));
                let action = (*action).to_owned();
                crate::palette::Entry {
                    label: (*label).to_owned(),
                    shortcut,
                    run: Box::new(move || {
                        ActionGroupExt::activate_action(&window, &action, None);
                    }),
                }
            })
            .collect();
        let workspaces: Vec<String> = self
            .state
            .borrow()
            .tree
            .workspaces_sorted()
            .iter()
            .map(|workspace| workspace.name.clone())
            .collect();
        for (index, name) in workspaces.into_iter().enumerate() {
            let this = self.clone();
            entries.push(crate::palette::Entry {
                label: format!("Gå til workspace: {name}"),
                shortcut: if index < 9 { format!("Alt+{}", index + 1) } else { String::new() },
                run: Box::new(move || this.select_workspace_at(index)),
            });
        }
        crate::palette::present(&self.ui.window, entries);
    }

    // ---- notifications -------------------------------------------------

    fn connect_notifications(&self, app: &adw::Application) {
        // Clicking a desktop banner comes back as this application action.
        let open = gio::SimpleAction::new("open-notification", Some(glib::VariantTy::STRING));
        let this = self.clone();
        open.connect_activate(move |_, target| {
            let Some(id) = target.and_then(glib::Variant::str) else { return };
            this.ui.window.present();
            this.open_notification(id);
        });
        app.add_action(&open);

        let this = self.clone();
        self.ui.bell.popover().inspect(|popover| {
            popover.connect_show(move |_| this.fill_notifications());
        });

        // Coming back to the window reads what is in front of the user.
        let this = self.clone();
        self.ui.window.connect_is_active_notify(move |window| {
            if window.is_active() {
                let focused = this.state.borrow().focused_terminal.clone();
                if let Some(terminal) = focused {
                    this.acknowledge_terminal(&terminal);
                }
            }
        });
    }

    /// Sends a desktop banner for each notification that arrived since the
    /// last call and is not already in front of the user.
    fn announce_notifications(&self) {
        let mut state = self.state.borrow_mut();
        let current: HashSet<String> = state.tree.notifications.keys().cloned().collect();
        let Some(previous) = state.announced.replace(current.clone()) else {
            return;
        };
        let active = self.ui.window.is_active();
        let mut banners = Vec::new();
        let mut seen = Vec::new();
        for id in current.difference(&previous) {
            let Some(note) = state.tree.notifications.get(id) else { continue };
            if !is_unread(note) {
                continue;
            }
            let in_view = note
                .terminal_id
                .as_ref()
                .is_some_and(|terminal| state.visible_terminals.iter().any(|v| v == terminal.as_str()));
            if active && in_view {
                // Already in front of the user: read on arrival.
                seen.push(id.clone());
                continue;
            }
            banners.push((id.clone(), note.title.clone(), note.body.clone()));
        }
        drop(state);
        self.acknowledge(seen);
        let Some(app) = self.ui.window.application() else { return };
        for (id, title, body) in banners {
            let banner = gio::Notification::new(&title);
            if !body.is_empty() {
                banner.set_body(Some(&body));
            }
            banner.set_default_action_and_target_value(
                "app.open-notification",
                Some(&id.to_variant()),
            );
            app.send_notification(Some(&id), &banner);
        }
    }

    fn fill_notifications(&self) {
        let state = self.state.borrow();
        let tree = &state.tree;
        let mut notes: Vec<_> = tree.notifications.values().collect();
        notes.sort_by_key(|note| std::cmp::Reverse(note.created_at_ms));
        self.ui.notes.remove_all();
        if notes.is_empty() {
            let empty = gtk::Label::builder()
                .label("Ingen notifikationer")
                .margin_top(18)
                .margin_bottom(18)
                .css_classes(["dim-label"])
                .build();
            self.ui.notes.append(&empty);
            return;
        }
        for note in notes.into_iter().take(100) {
            let title = gtk::Label::builder()
                .label(&note.title)
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["tm-note-title"])
                .build();
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            head.append(&title);
            if is_unread(note) {
                head.append(&gtk::Label::builder().label("●").css_classes(["tm-unread"]).build());
            }
            let column = gtk::Box::new(gtk::Orientation::Vertical, 2);
            column.set_margin_top(6);
            column.set_margin_bottom(6);
            column.set_margin_start(8);
            column.set_margin_end(8);
            column.append(&head);
            if !note.body.is_empty() {
                let body = gtk::Label::builder().label(&note.body).xalign(0.0).wrap(true).build();
                body.set_lines(3);
                body.set_ellipsize(gtk::pango::EllipsizeMode::End);
                column.append(&body);
            }
            let place = note
                .terminal_id
                .as_ref()
                .and_then(|terminal| workspace_of_terminal(tree, terminal.as_str()))
                .unwrap_or_default();
            let time = glib::DateTime::from_unix_local((note.created_at_ms / 1000) as i64)
                .ok()
                .and_then(|time| time.format("%H:%M").ok())
                .map(|time| time.to_string())
                .unwrap_or_default();
            let meta_text = if place.is_empty() { time } else { format!("{place} · {time}") };
            column.append(
                &gtk::Label::builder().label(meta_text).xalign(0.0).css_classes(["tm-note-meta"]).build(),
            );
            let row = gtk::ListBoxRow::builder().child(&column).activatable(true).build();
            let click = gtk::GestureClick::new();
            let this = self.clone();
            let id = note.id.as_str().to_owned();
            click.connect_released(move |_, _, _, _| {
                this.ui.bell.popdown();
                this.open_notification(&id);
            });
            row.add_controller(click);
            self.ui.notes.append(&row);
        }
    }

    fn open_notification(&self, id: &str) {
        let terminal = {
            let state = self.state.borrow();
            let Some(note) = state.tree.notifications.get(id) else { return };
            note.terminal_id.as_ref().map(|terminal| terminal.as_str().to_owned())
        };
        match terminal {
            Some(terminal) => self.jump_to_terminal(&terminal),
            None => self.acknowledge(vec![id.to_owned()]),
        }
    }

    fn jump_unread(&self) {
        let terminal = {
            let state = self.state.borrow();
            state
                .tree
                .notifications
                .values()
                .filter(|note| is_unread(note))
                .max_by_key(|note| note.created_at_ms)
                .and_then(|note| note.terminal_id.as_ref())
                .map(|terminal| terminal.as_str().to_owned())
        };
        self.ui.bell.popdown();
        if let Some(terminal) = terminal {
            self.jump_to_terminal(&terminal);
        }
    }

    fn mark_all_read(&self) {
        let ids: Vec<String> = {
            let state = self.state.borrow();
            state.tree.notifications.values().filter(|n| is_unread(n)).map(|n| n.id.as_str().to_owned()).collect()
        };
        self.acknowledge(ids);
        self.ui.bell.popdown();
    }

    /// Shows the terminal: selects its workspace, brings its tab to the
    /// front of its pane, and gives it the keyboard.
    fn jump_to_terminal(&self, terminal: &str) {
        let mut state = self.state.borrow_mut();
        let tree = &state.tree;
        let Some(tab) = tree.tab_of_terminal(terminal) else { return };
        let Some(pane) = tree.panes.get(tab.pane_id.as_str()) else { return };
        let Some(screen) = tree.screens.get(pane.screen_id.as_str()) else { return };
        let path = PanePath {
            workspace: screen.workspace_id.clone(),
            screen: screen.id.clone(),
            pane: pane.id.clone(),
        };
        let tab_id = tab.id.clone();
        let screen_id = screen.id.clone();
        let workspace = screen.workspace_id.as_str().to_owned();
        state.selected = Some(workspace);
        state.follow_focus = false;
        state.focused_terminal = Some(terminal.to_owned());
        // Force the content to be rebuilt so the focus lands on the target.
        state.content_signature.clear();
        state.backend.run(move |client| {
            let workspace = client.current_session().workspace(path.workspace.clone());
            workspace.screen(screen_id).focus()?;
            path.handle(client).tab(tab_id).focus()?;
            path.handle(client).focus().map(drop)
        });
        drop(state);
        self.refresh();
        self.acknowledge_terminal(terminal);
    }

    fn acknowledge_terminal(&self, terminal: &str) {
        let ids: Vec<String> = {
            let Ok(state) = self.state.try_borrow() else { return };
            state
                .tree
                .notifications
                .values()
                .filter(|n| is_unread(n) && n.terminal_id.as_ref().is_some_and(|t| t.as_str() == terminal))
                .map(|n| n.id.as_str().to_owned())
                .collect()
        };
        self.acknowledge(ids);
    }

    fn acknowledge(&self, ids: Vec<String>) {
        let ids: Vec<cmux::NotificationId> =
            ids.into_iter().filter_map(|id| cmux::NotificationId::parse(id).ok()).collect();
        if ids.is_empty() {
            return;
        }
        let Ok(state) = self.state.try_borrow() else { return };
        if let Some(app) = self.ui.window.application() {
            for id in &ids {
                app.withdraw_notification(id.as_str());
            }
        }
        state.backend.run(move |client| {
            for chunk in ids.chunks(256) {
                client.current_session().ack_notifications(CLIENT_ID, chunk)?;
            }
            Ok(())
        });
    }

    // ---- rendering -----------------------------------------------------

    fn refresh(&self) {
        self.building.set(true);
        self.sync_browser_provider();
        self.reconcile_selection();
        self.refresh_sidebar();
        self.refresh_content();
        self.building.set(false);
    }

    /// Tells the provider which browser tabs the session has, so each gets a
    /// page in Chrome.
    fn sync_browser_provider(&self) {
        let mut state = self.state.borrow_mut();
        if !state.connected {
            return;
        }
        let tabs: BrowserTabs = state
            .tree
            .browsers
            .values()
            .map(|browser| (browser.tab_id.as_str().to_owned(), browser.url.clone()))
            .collect();
        // Only the set of tabs matters: a URL changes on every navigation,
        // and the page is already showing it.
        if tabs.keys().eq(state.browser_tabs.keys()) {
            return;
        }
        state.browser_tabs.clone_from(&tabs);
        state.provider.set_tabs(tabs);
    }

    fn reconcile_selection(&self) {
        let mut state = self.state.borrow_mut();
        let focused =
            state.tree.workspaces.values().find(|w| w.focused).map(|w| w.id.as_str().to_owned());
        let valid = state.selected.as_ref().is_some_and(|id| state.tree.workspaces.contains_key(id));
        if state.follow_focus && focused.is_some() && focused != state.selected {
            state.selected = focused;
            state.follow_focus = false;
        } else if !valid {
            state.selected = focused.or_else(|| {
                state.tree.workspaces_sorted().first().map(|w| w.id.as_str().to_owned())
            });
        }
    }

    fn refresh_sidebar(&self) {
        let mut state = self.state.borrow_mut();
        let tree = &state.tree;
        let accounts = &state.accounts;
        let rows: Vec<SidebarRow> = tree
            .workspaces_sorted()
            .into_iter()
            .map(|workspace| {
                let id = workspace.id.as_str().to_owned();
                let mut directory = String::new();
                let mut unread = 0;
                let mut agent = None;
                let mut terminals = 0;
                let mut note: Option<(u64, String)> = None;
                for screen in tree.screens.values().filter(|s| s.workspace_id.as_str() == id) {
                    for pane in tree.panes.values().filter(|p| p.screen_id == screen.id) {
                        for tab in tree.tabs_of_pane(pane.id.as_str()) {
                            let TabContentId::Terminal(terminal) = &tab.content_id else { continue };
                            terminals += 1;
                            unread += tree.unread_for_terminal(terminal.as_str());
                            agent = strongest(agent, agent_state(tree, terminal.as_str()));
                            if directory.is_empty()
                                && let Some(terminal) = tree.terminals.get(terminal.as_str())
                            {
                                directory = terminal.cwd.clone().unwrap_or_default();
                            }
                            // The newest unread notification is the row's last line.
                            for unread_note in tree.notifications.values().filter(|n| {
                                is_unread(n)
                                    && n.terminal_id.as_ref().is_some_and(|t| t == terminal)
                            }) {
                                if note.as_ref().is_none_or(|(at, _)| unread_note.created_at_ms > *at) {
                                    let text = if unread_note.body.trim().is_empty() {
                                        unread_note.title.clone()
                                    } else {
                                        format!("{}: {}", unread_note.title, unread_note.body.trim())
                                    };
                                    note = Some((unread_note.created_at_ms, text));
                                }
                            }
                        }
                    }
                }
                let (branch, dirty) = state.git.get(&directory).cloned().unwrap_or_default();
                SidebarRow {
                    id: id.clone(),
                    name: workspace.name.clone(),
                    cwd: shorten_home(&directory),
                    unread,
                    agent,
                    account: accounts.effective(&id).map(accounts::profile_name).unwrap_or_default(),
                    branch,
                    dirty,
                    terminals,
                    note: note.map(|(_, text)| text).unwrap_or_default(),
                }
            })
            .collect();
        let total_unread: usize = rows.iter().map(|row| row.unread).sum();
        let signature = format!("{rows:?}|{:?}", state.selected);
        let selected = state.selected.clone();
        let title = selected
            .as_ref()
            .and_then(|id| rows.iter().find(|row| &row.id == id))
            .map(|row| (row.name.clone(), row.cwd.clone()));
        let changed = signature != state.sidebar_signature;
        state.sidebar_signature = signature;
        drop(state);

        match title {
            Some((name, cwd)) => {
                self.ui.title.set_title(&name);
                self.ui.title.set_subtitle(&cwd);
            }
            None => {
                self.ui.title.set_title("Limux");
                self.ui.title.set_subtitle("");
            }
        }
        self.ui.unread.set_visible(total_unread > 0);
        self.ui.unread.set_label(&format!("{total_unread} ulæste"));
        if !changed {
            return;
        }
        self.ui.sidebar.remove_all();
        for (position, row) in rows.into_iter().enumerate() {
            let SidebarRow { id, name, cwd, unread, agent, account, branch, dirty, terminals, note, .. } =
                row;
            let name_label = gtk::Label::builder().label(&name).xalign(0.0).hexpand(true).build();
            name_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            top.append(&name_label);
            if !account.is_empty() {
                top.append(
                    &gtk::Label::builder()
                        .label(&account)
                        .tooltip_text(format!("Claude-konto: {account}"))
                        .css_classes(["tm-account"])
                        .build(),
                );
            }
            if unread > 0 {
                top.append(
                    &gtk::Label::builder().label(format!("● {unread}")).css_classes(["tm-unread"]).build(),
                );
            }
            let body = gtk::Box::new(gtk::Orientation::Vertical, 1);
            body.set_margin_top(4);
            body.set_margin_bottom(4);
            body.append(&top);
            // Branch, uncommitted changes and the number of terminals.
            let mut facts = Vec::new();
            if !branch.is_empty() {
                facts.push(format!("\u{2387} {branch}{}", if dirty { "*" } else { "" }));
            }
            if terminals > 1 {
                facts.push(format!("{terminals} terminaler"));
            }
            if !facts.is_empty() {
                let line = gtk::Label::builder()
                    .label(facts.join(" \u{b7} "))
                    .xalign(0.0)
                    .css_classes(["tm-ws-sub"])
                    .build();
                line.set_ellipsize(gtk::pango::EllipsizeMode::End);
                if dirty {
                    line.set_tooltip_text(Some("Stjernen betyder ændringer, der ikke er committet"));
                }
                body.append(&line);
            }
            if !cwd.is_empty() {
                let sub = gtk::Label::builder().label(&cwd).xalign(0.0).css_classes(["tm-ws-sub"]).build();
                sub.set_ellipsize(gtk::pango::EllipsizeMode::Start);
                body.append(&sub);
            }
            if !note.is_empty() {
                let line = gtk::Label::builder()
                    .label(&note)
                    .xalign(0.0)
                    .css_classes(["tm-ws-note"])
                    .build();
                line.set_ellipsize(gtk::pango::EllipsizeMode::End);
                line.set_tooltip_text(Some(&note));
                body.append(&line);
            }
            match agent {
                Some(AgentState::Blocked) => body.append(
                    &gtk::Label::builder()
                        .label("● agent venter på dig")
                        .xalign(0.0)
                        .css_classes(["tm-agent-blocked"])
                        .build(),
                ),
                Some(AgentState::Working) => body.append(
                    &gtk::Label::builder()
                        .label("agent arbejder")
                        .xalign(0.0)
                        .css_classes(["tm-agent-working"])
                        .build(),
                ),
                _ => {}
            }
            let row = gtk::ListBoxRow::builder().child(&body).name(&id).build();
            self.connect_workspace_drag(&row, &id, position as u32);
            self.ui.sidebar.append(&row);
            if selected.as_deref() == Some(id.as_str()) {
                self.ui.sidebar.select_row(Some(&row));
            }
        }
    }

    fn refresh_content(&self) {
        let state = self.state.borrow();
        if !state.connected {
            let error = state.error.clone().unwrap_or_else(|| "forbinder…".to_owned());
            let socket = state.backend.socket_path();
            let signature = format!("disconnected|{error}");
            let changed = signature != state.content_signature;
            drop(state);
            if changed {
                self.state.borrow_mut().content_signature = signature;
                self.ui.content.set_child(Some(&self.disconnected_page(&socket, &error)));
            }
            return;
        }
        let selected = state.selected.as_deref().filter(|id| state.tree.workspaces.contains_key(*id));
        let screen = selected
            .and_then(|id| state.tree.screen_of(id))
            .filter(|screen| state.tree.panes.values().any(|pane| pane.screen_id == screen.id));
        let Some(screen) = screen else {
            // No workspace at all, or one without anything in it.
            let signature = match selected {
                Some(id) => format!("empty-workspace|{id}"),
                None => "empty".to_owned(),
            };
            let page_for_workspace = selected.is_some();
            let changed = state.content_signature != signature;
            drop(state);
            if changed {
                self.state.borrow_mut().content_signature = signature;
                let page = if page_for_workspace {
                    self.empty_workspace_page()
                } else {
                    self.empty_page()
                };
                self.ui.content.set_child(Some(&page));
            }
            return;
        };

        let tree = &state.tree;
        let mut labels = String::new();
        for pane in tree.panes.values().filter(|pane| pane.screen_id == screen.id) {
            for tab in tree.tabs_of_pane(pane.id.as_str()) {
                labels.push_str(&tab_label(tree, tab));
                labels.push('\u{1}');
            }
        }
        // Ratios are left out: dragging a divider reports its ratio to the
        // session, and that echo must not rebuild the layout under the drag.
        let signature =
            format!("{}|{}", screen.id.as_str(), layout_shape(&screen.layout.root));
        let active_pane = screen.layout.active_pane_id.as_str().to_owned();
        let active_changed = state.active_pane.as_deref() != Some(active_pane.as_str());
        if signature == state.content_signature {
            let retitle = (labels != state.labels_signature).then(|| {
                tree.tabs
                    .values()
                    .filter_map(|tab| {
                        let button = state.tab_buttons.get(tab.id.as_str())?;
                        Some((button.clone(), tab_label(tree, tab)))
                    })
                    .collect::<Vec<_>>()
            });
            let mut ratios = Vec::new();
            split_ratios(&screen.layout.root, &mut ratios);
            let moved: Vec<(gtk::Paned, f64)> = ratios
                .into_iter()
                .filter_map(|(id, ratio)| {
                    let divider = state.dividers.get(&id)?;
                    let dragging = divider
                        .moved
                        .get()
                        .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(600));
                    if dragging || (ratio - divider.ratio.get()).abs() < 0.005 {
                        return None;
                    }
                    divider.ratio.set(ratio);
                    Some((divider.paned.clone(), ratio))
                })
                .collect();
            let target = active_changed
                .then(|| state.tree.tabs_of_pane(&active_pane))
                .and_then(|tabs| {
                    let tab = tabs.iter().find(|tab| tab.focused).or(tabs.first())?;
                    match &tab.content_id {
                        TabContentId::Terminal(id) => state.terminals.get(id.as_str()).cloned(),
                        TabContentId::Browser(_) => None,
                    }
                });
            drop(state);
            if let Some(titles) = retitle {
                self.state.borrow_mut().labels_signature = labels;
                for (button, label) in titles {
                    button.set_label(&label);
                }
            }
            // A ratio another client or a command set.
            for (paned, ratio) in moved {
                let extent = paned_extent(&paned);
                if extent > 0 {
                    paned.set_position((f64::from(extent) * ratio).round() as i32);
                }
            }
            if active_changed {
                self.state.borrow_mut().active_pane = Some(active_pane);
            }
            if let Some(view) = target {
                view.area.grab_focus();
            }
            return;
        }
        // What the session's active pane shows decides who gets the keyboard
        // after a rebuild: its terminal, or its browser.
        let active_tabs = state.tree.tabs_of_pane(&active_pane);
        let active_content =
            active_tabs.iter().find(|tab| tab.focused).or(active_tabs.first()).map(|tab| tab.content_id.clone());
        let focus_browser = match &active_content {
            Some(TabContentId::Browser(id)) => Some(id.as_str().to_owned()),
            _ => None,
        };
        let focus_active = match &active_content {
            Some(TabContentId::Terminal(id)) if active_changed => Some(id.as_str().to_owned()),
            _ => None,
        };
        let layout = screen.layout.clone();
        let workspace = screen.workspace_id.clone();
        let screen_id = screen.id.clone();
        let focus_target = focus_active.or_else(|| state.focused_terminal.clone());
        drop(state);
        {
            let mut state = self.state.borrow_mut();
            state.content_signature = signature;
            state.labels_signature = labels;
            state.tab_buttons.clear();
            state.dividers.clear();
            state.active_pane = Some(active_pane);
        }

        // Cached terminal widgets move into the new tree, so the old tree
        // must let go of them first.
        self.ui.content.set_child(gtk::Widget::NONE);
        let mut used = Vec::new();
        // The room the layout gets, so each divider starts where it belongs
        // and no pane is first drawn at a size it does not keep.
        let room = (self.ui.content.width(), self.ui.content.height());
        let root = self.build_node(&layout.root, &workspace, &screen_id, room, &mut used);
        self.ui.content.set_child(Some(&root));

        let mut state = self.state.borrow_mut();
        let live: Vec<String> = state.tree.terminals.keys().cloned().collect();
        state.terminals.retain(|id, _| live.contains(id));
        let live_browsers: Vec<String> = state.tree.browsers.keys().cloned().collect();
        state.browsers.retain(|id, _| live_browsers.contains(id));
        state.visible_terminals.clone_from(&used);
        let browser = focus_browser.and_then(|id| state.browsers.get(&id).cloned());
        let target = focus_target
            .filter(|id| used.contains(id))
            .or_else(|| used.first().cloned())
            .and_then(|id| state.terminals.get(&id).cloned());
        drop(state);
        if let Some(browser) = browser {
            glib::idle_add_local_once(move || browser.focus());
        } else if let Some(view) = target {
            glib::idle_add_local_once(move || {
                view.area.grab_focus();
            });
        }
    }

    fn build_node(
        &self,
        node: &LayoutNode,
        workspace: &WorkspaceId,
        screen: &ScreenId,
        room: (i32, i32),
        used: &mut Vec<String>,
    ) -> gtk::Widget {
        match node {
            LayoutNode::Leaf(leaf) => {
                let path = PanePath {
                    workspace: workspace.clone(),
                    screen: screen.clone(),
                    pane: leaf.pane_id.clone(),
                };
                self.build_pane(path, used)
            }
            LayoutNode::Split(split) => {
                let orientation = match split.direction {
                    LayoutDirection::Horizontal => gtk::Orientation::Horizontal,
                    LayoutDirection::Vertical => gtk::Orientation::Vertical,
                };
                let ratio = split.ratio.clamp(0.05, 0.95);
                let horizontal = orientation == gtk::Orientation::Horizontal;
                let extent = if horizontal { room.0 } else { room.1 };
                let position = (f64::from(extent) * ratio).round() as i32;
                let rest = (extent - position - self.handle.get()).max(0);
                let (first_room, second_room) = if horizontal {
                    ((position, room.1), (rest, room.1))
                } else {
                    ((room.0, position), (room.0, rest))
                };
                let first = self.build_node(&split.first, workspace, screen, first_room, used);
                let second = self.build_node(&split.second, workspace, screen, second_room, used);
                let paned = gtk::Paned::builder()
                    .orientation(orientation)
                    .start_child(&first)
                    .end_child(&second)
                    .resize_start_child(true)
                    .resize_end_child(true)
                    .shrink_start_child(false)
                    .shrink_end_child(false)
                    .wide_handle(true)
                    .hexpand(true)
                    .vexpand(true)
                    .build();
                if extent > 0 {
                    paned.set_position(position);
                }
                // The exact place needs the allocated size, which exists only
                // once the divider has been laid out.
                let placed = Rc::new(Cell::new(false));
                let placed_by_tick = placed.clone();
                let handle = self.handle.clone();
                paned.add_tick_callback(move |paned, _| {
                    let extent = paned_extent(paned);
                    if extent <= 0 {
                        return glib::ControlFlow::Continue;
                    }
                    let position = (f64::from(extent) * ratio).round() as i32;
                    if paned.position() != position {
                        paned.set_position(position);
                    }
                    let children = paned.start_child().zip(paned.end_child()).map(|(a, b)| {
                        if paned.orientation() == gtk::Orientation::Horizontal {
                            a.width() + b.width()
                        } else {
                            a.height() + b.height()
                        }
                    });
                    if let Some(thickness) = children.map(|used| extent - used)
                        && (1..=32).contains(&thickness)
                    {
                        handle.set(thickness);
                    }
                    placed_by_tick.set(true);
                    glib::ControlFlow::Break
                });
                let reported = Rc::new(Cell::new(ratio));
                let moved = Rc::new(Cell::new(None));
                self.state.borrow_mut().dividers.insert(
                    split.split_id.as_str().to_owned(),
                    Divider { paned: paned.clone(), ratio: reported.clone(), moved: moved.clone() },
                );
                // A divider the user moved is stored in the session, so the
                // layout survives a restart and other clients see it.
                if let Some(pane) = first_pane(&split.first) {
                    let path = PanePath {
                        workspace: workspace.clone(),
                        screen: screen.clone(),
                        pane,
                    };
                    let split_id = split.split_id.clone();
                    let this = self.clone();
                    paned.connect_position_notify(move |paned| {
                        let extent = paned_extent(paned);
                        if !placed.get() || extent <= 0 {
                            return;
                        }
                        let ratio = (f64::from(paned.position()) / f64::from(extent)).clamp(0.05, 0.95);
                        if (ratio - reported.get()).abs() < 0.005 {
                            return;
                        }
                        reported.set(ratio);
                        moved.set(Some(std::time::Instant::now()));
                        this.report_ratio(path.clone(), split_id.clone(), ratio);
                    });
                }
                paned.upcast()
            }
            LayoutNode::Stack(stack) => {
                let path = PanePath {
                    workspace: workspace.clone(),
                    screen: screen.clone(),
                    pane: stack.expanded_pane_id.clone(),
                };
                self.build_pane(path, used)
            }
            LayoutNode::Viewport(viewport) => {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                row.set_homogeneous(true);
                for column in &viewport.columns {
                    let room = (room.0 / viewport.columns.len().max(1) as i32, room.1);
                    row.append(&self.build_node(&column.root, workspace, screen, room, used));
                }
                row.upcast()
            }
        }
    }

    /// A drag source that records what is being dragged for the drop to read.
    fn drag_source(&self, dragged: Dragged) -> gtk::DragSource {
        let source = gtk::DragSource::builder().actions(gtk::gdk::DragAction::MOVE).build();
        let this = self.clone();
        source.connect_prepare(move |_, _, _| {
            this.state.borrow_mut().dragged = Some(dragged.clone());
            Some(gtk::gdk::ContentProvider::for_value(&"limux-drag".to_value()))
        });
        let this = self.clone();
        source.connect_drag_end(move |_, _, _| {
            this.state.borrow_mut().dragged = None;
        });
        source
    }

    /// Accepts a dragged tab and moves it to `index` in the pane at `path`.
    fn tab_drop_target(&self, path: PanePath, index: u32) -> gtk::DropTarget {
        let target = gtk::DropTarget::new(glib::Type::STRING, gtk::gdk::DragAction::MOVE);
        let this = self.clone();
        target.connect_drop(move |_, _, _, _| {
            let Some(Dragged::Tab(from, tab)) = this.state.borrow_mut().dragged.take() else {
                return false;
            };
            let to = path.clone();
            // Within a pane, leaving a slot shifts the tabs after it left.
            let index = {
                let state = this.state.borrow();
                let own = state
                    .tree
                    .tabs_of_pane(from.pane.as_str())
                    .iter()
                    .find(|other| other.id == tab)
                    .map(|other| other.index);
                match own {
                    Some(own) if from.pane == to.pane && own < index => index - 1,
                    _ => index,
                }
            };
            this.state.borrow().backend.run(move |client| {
                let destination = MoveDestination {
                    workspace: to.workspace.into(),
                    screen: to.screen.into(),
                    pane: to.pane.into(),
                    index,
                };
                from.handle(client).tab(tab).move_to(destination).map(drop)
            });
            true
        });
        target
    }

    /// Lets a workspace row be dragged, and dropped on to take its place.
    fn connect_workspace_drag(&self, row: &gtk::ListBoxRow, id: &str, position: u32) {
        let Some(workspace) = self.state.borrow().tree.workspaces.get(id).map(|w| w.id.clone())
        else {
            return;
        };
        row.add_controller(self.drag_source(Dragged::Workspace(workspace)));
        let target = gtk::DropTarget::new(glib::Type::STRING, gtk::gdk::DragAction::MOVE);
        let this = self.clone();
        target.connect_drop(move |_, _, _, _| {
            let Some(Dragged::Workspace(moved)) = this.state.borrow_mut().dragged.take() else {
                return false;
            };
            this.state.borrow().backend.run(move |client| {
                client.current_session().workspace(moved).move_to(position).map(drop)
            });
            true
        });
        row.add_controller(target);
    }

    fn build_pane(&self, path: PanePath, used: &mut Vec<String>) -> gtk::Widget {
        let state = self.state.borrow();
        let tree = &state.tree;
        let tabs = tree.tabs_of_pane(path.pane.as_str());
        let active = tabs.iter().find(|tab| tab.focused).or(tabs.first()).map(|tab| tab.id.clone());

        let strip = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        strip.add_css_class("tm-tabs");
        let mut body: Option<gtk::Widget> = None;
        let mut pending_terminal = None;
        let mut pending_browser = None;
        let mut buttons = Vec::new();
        let pane_unread = tabs.iter().any(|tab| match &tab.content_id {
            TabContentId::Terminal(id) => tree.unread_for_terminal(id.as_str()) > 0,
            TabContentId::Browser(_) => false,
        });
        for tab in &tabs {
            let is_active = Some(&tab.id) == active.as_ref();
            let label = tab_label(tree, tab);
            let button = gtk::Button::builder()
                .label(&label)
                .css_classes(["flat", "tm-tab"])
                .tooltip_text("Dobbeltklik for at omdøbe · midterklik lukker")
                .build();
            let close = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .css_classes(["flat", "circular", "tm-tab-close"])
                .tooltip_text("Luk fane")
                .valign(gtk::Align::Center)
                .build();
            let item = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            item.add_css_class("tm-tab-item");
            if is_active {
                item.add_css_class("tm-tab-active");
            }
            item.append(&button);
            item.append(&close);
            let this = self.clone();
            let target = (path.clone(), tab.id.clone());
            button.connect_clicked(move |_| this.focus_tab(target.0.clone(), target.1.clone()));
            let this = self.clone();
            let target = (path.clone(), tab.id.clone());
            close.connect_clicked(move |_| this.close_tab_at(target.0.clone(), target.1.clone()));
            let middle = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_MIDDLE).build();
            let this = self.clone();
            let target = (path.clone(), tab.id.clone());
            middle.connect_released(move |_, _, _, _| {
                this.close_tab_at(target.0.clone(), target.1.clone());
            });
            item.add_controller(middle);
            let double = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_PRIMARY).build();
            double.set_propagation_phase(gtk::PropagationPhase::Capture);
            let this = self.clone();
            let target = (path.clone(), tab.id.clone());
            double.connect_pressed(move |gesture, presses, _, _| {
                if presses == 2 {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    // The name as it is now: titles change without a rebuild.
                    let name = this
                        .state
                        .borrow()
                        .tree
                        .tabs
                        .get(target.1.as_str())
                        .and_then(|tab| tab.name.clone())
                        .unwrap_or_default();
                    this.rename_tab(target.0.clone(), target.1.clone(), &name);
                }
            });
            button.add_controller(double);
            item.add_controller(self.drag_source(Dragged::Tab(path.clone(), tab.id.clone())));
            // Dropping on a tab puts the dragged tab at its place.
            item.add_controller(self.tab_drop_target(path.clone(), tab.index));
            strip.append(&item);
            buttons.push((tab.id.as_str().to_owned(), button.clone()));
            if is_active {
                match &tab.content_id {
                    TabContentId::Terminal(id) => pending_terminal = Some(id.clone()),
                    TabContentId::Browser(id) => pending_browser = Some(id.clone()),
                }
            }
        }
        let add = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .css_classes(["flat", "tm-tab"])
            .tooltip_text("Ny fane (Ctrl+Shift+T)")
            .build();
        let this = self.clone();
        let target = path.clone();
        add.connect_clicked(move |_| this.new_tab_in(target.clone()));
        strip.append(&add);
        // Dropping beside the tabs appends to this pane.
        strip.add_controller(self.tab_drop_target(path.clone(), tabs.len() as u32));
        drop(state);
        self.state.borrow_mut().tab_buttons.extend(buttons);

        if let Some(id) = pending_terminal {
            let view = self.terminal_view(&id);
            if let Some(parent) = view.area.parent().and_downcast::<adw::Bin>() {
                parent.set_child(gtk::Widget::NONE);
            }
            used.push(id.as_str().to_owned());
            body = Some(view.area.clone().upcast());
        }
        if let Some(id) = pending_browser {
            let view = self.browser_view(&id, path.pane.as_str());
            if let Some(parent) = view.root.parent().and_downcast::<adw::Bin>() {
                parent.set_child(gtk::Widget::NONE);
            }
            body = Some(view.root.clone().upcast());
        }

        let holder = adw::Bin::builder().hexpand(true).vexpand(true).build();
        holder.set_child(body.as_ref());
        let pane = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pane.add_css_class(if pane_unread { "tm-pane-unread" } else { "tm-pane" });
        pane.set_hexpand(true);
        pane.set_vexpand(true);
        pane.append(&strip);
        pane.append(&holder);
        pane.upcast()
    }

    fn report_ratio(&self, path: PanePath, split_id: SplitId, ratio: f64) {
        let Ok(state) = self.state.try_borrow() else { return };
        state.backend.run(move |client| {
            path.handle(client).set_split_ratio(SplitRatioOptions { split_id, ratio }).map(drop)
        });
    }

    /// Tells the session which pane the user is in, so `current` selectors
    /// and directional focus start from the pane that has the keyboard.
    fn report_focus(&self, terminal: &str) {
        let Ok(mut state) = self.state.try_borrow_mut() else { return };
        state.focused_terminal = Some(terminal.to_owned());
        if let Some(pane) = state.tree.tab_of_terminal(terminal).map(|tab| tab.pane_id.as_str().to_owned()) {
            state.focused_pane = Some(pane);
        }
        if self.building.get() {
            return;
        }
        let tree = &state.tree;
        let Some(tab) = tree.tab_of_terminal(terminal) else { return };
        let Some(pane) = tree.panes.get(tab.pane_id.as_str()) else { return };
        let Some(screen) = tree.screens.get(pane.screen_id.as_str()) else { return };
        if screen.layout.active_pane_id == pane.id {
            return;
        }
        let path = PanePath {
            workspace: screen.workspace_id.clone(),
            screen: screen.id.clone(),
            pane: pane.id.clone(),
        };
        state.active_pane = Some(pane.id.as_str().to_owned());
        state.backend.run(move |client| path.handle(client).focus().map(drop));
    }

    fn terminal_focused(&self, terminal: &str) {
        self.report_focus(terminal);
        if self.ui.window.is_active() {
            self.acknowledge_terminal(terminal);
        }
    }

    fn browser_view(&self, id: &cmux::BrowserId, pane: &str) -> BrowserView {
        let key = id.as_str().to_owned();
        if let Some(view) = self.state.borrow().browsers.get(&key) {
            return view.clone();
        }
        let (backend, url) = {
            let state = self.state.borrow();
            let url = state.tree.browsers.get(&key).map(|b| b.url.clone()).unwrap_or_default();
            (state.backend.clone(), url)
        };
        let view = BrowserView::new(&backend, id.clone(), &url);
        let focus = gtk::EventControllerFocus::new();
        let this = self.clone();
        let pane = pane.to_owned();
        focus.connect_enter(move |_| {
            if let Ok(mut state) = this.state.try_borrow_mut() {
                state.focused_pane = Some(pane.clone());
                state.focused_terminal = None;
            }
        });
        view.root.add_controller(focus);
        self.state.borrow_mut().browsers.insert(key, view.clone());
        view
    }

    fn terminal_view(&self, id: &cmux::TerminalId) -> TerminalView {
        let key = id.as_str().to_owned();
        if let Some(view) = self.state.borrow().terminals.get(&key) {
            return view.clone();
        }
        let this = self.clone();
        let on_focus: Rc<dyn Fn(&str)> = Rc::new(move |terminal: &str| this.terminal_focused(terminal));
        let (backend, font) = {
            let state = self.state.borrow();
            (state.backend.clone(), state.settings.font())
        };
        let view = TerminalView::new(&backend, id.clone(), &font, on_focus);
        self.state.borrow_mut().terminals.insert(key, view.clone());
        view
    }

    fn empty_page(&self) -> gtk::Widget {
        let open = gtk::Button::builder()
            .label("Åbn mappe som workspace")
            .css_classes(["suggested-action", "pill"])
            .action_name("win.open-folder")
            .build();
        let blank = gtk::Button::builder()
            .label("Tomt workspace")
            .css_classes(["pill"])
            .action_name("win.new-workspace")
            .build();
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        buttons.set_halign(gtk::Align::Center);
        buttons.append(&open);
        buttons.append(&blank);
        adw::StatusPage::builder()
            .icon_name("utilities-terminal-symbolic")
            .title("Ingen workspaces endnu")
            .description(
                "Et workspace er en mappe med sine terminaler, browser-faner og agenter. \
                 Sessionen gemmes i motoren og er der igen efter genstart.\n\
                 Ctrl+Shift+O: åbn mappe · Ctrl+Shift+N: tomt workspace · Ctrl+Shift+P: kommandopalet",
            )
            .child(&buttons)
            .build()
            .upcast()
    }

    fn disconnected_page(&self, socket: &str, error: &str) -> gtk::Widget {
        let button = gtk::Button::builder()
            .label("Genstart motoren")
            .halign(gtk::Align::Center)
            .css_classes(["suggested-action", "pill"])
            .action_name("win.restart-engine")
            .build();
        adw::StatusPage::builder()
            .icon_name("network-offline-symbolic")
            .title("Ingen forbindelse til motoren")
            .description(format!(
                "Kan ikke nå cmux-tui på {socket}.\n{error}\n\n\
                 Terminalerne kører videre i motoren, hvis den stadig er i live. \
                 Der forsøges igen hvert andet sekund."
            ))
            .child(&button)
            .build()
            .upcast()
    }
}

/// Types the command that starts Claude Code into the first terminal of a
/// pane. The session's `claude` shim picks the account of the workspace the
/// terminal is in.
fn start_claude_in(client: &Client, pane: &Pane, command: &str) -> cmux::Result<()> {
    for tab in pane.tabs()? {
        if let TabContentId::Terminal(terminal) = tab.refresh()?.content_id {
            // The shell reads this once it is up.
            return client.current_session().terminal(terminal).write_text(command).map(drop);
        }
    }
    Ok(())
}

fn agent_state(tree: &Tree, terminal: &str) -> Option<AgentState> {
    tree.agents
        .values()
        .filter(|agent| agent.terminal_id.as_str() == terminal)
        .map(|agent| agent.state)
        .fold(None, |best, state| strongest(best, Some(state)))
}

/// The state that most needs the user: blocked over working over the rest.
fn strongest(a: Option<AgentState>, b: Option<AgentState>) -> Option<AgentState> {
    let rank = |state: Option<AgentState>| match state {
        Some(AgentState::Blocked) => 3,
        Some(AgentState::Working) => 2,
        Some(_) => 1,
        None => 0,
    };
    if rank(b) > rank(a) { b } else { a }
}

fn workspace_of_terminal(tree: &Tree, terminal: &str) -> Option<String> {
    let tab = tree.tab_of_terminal(terminal)?;
    let pane = tree.panes.get(tab.pane_id.as_str())?;
    let screen = tree.screens.get(pane.screen_id.as_str())?;
    tree.workspaces.get(screen.workspace_id.as_str()).map(|workspace| workspace.name.clone())
}

fn paned_extent(paned: &gtk::Paned) -> i32 {
    if paned.orientation() == gtk::Orientation::Horizontal { paned.width() } else { paned.height() }
}

/// Every split of a layout with its ratio.
fn split_ratios(node: &LayoutNode, out: &mut Vec<(String, f64)>) {
    match node {
        LayoutNode::Split(split) => {
            out.push((split.split_id.as_str().to_owned(), split.ratio.clamp(0.05, 0.95)));
            split_ratios(&split.first, out);
            split_ratios(&split.second, out);
        }
        LayoutNode::Viewport(viewport) => {
            for column in &viewport.columns {
                split_ratios(&column.root, out);
            }
        }
        LayoutNode::Leaf(_) | LayoutNode::Stack(_) => {}
    }
}

fn first_pane(node: &LayoutNode) -> Option<PaneId> {
    match node {
        LayoutNode::Leaf(leaf) => Some(leaf.pane_id.clone()),
        LayoutNode::Split(split) => first_pane(&split.first),
        LayoutNode::Stack(stack) => Some(stack.expanded_pane_id.clone()),
        LayoutNode::Viewport(viewport) => viewport.columns.first().and_then(|c| first_pane(&c.root)),
    }
}

/// The structure of a layout without its ratios and widths.
fn layout_shape(node: &LayoutNode) -> String {
    match node {
        LayoutNode::Leaf(leaf) => format!(
            "L({};{:?};{:?})",
            leaf.pane_id.as_str(),
            leaf.tab_ids.iter().map(|id| id.as_str()).collect::<Vec<_>>(),
            leaf.active_tab_id.as_ref().map(|id| id.as_str())
        ),
        LayoutNode::Split(split) => format!(
            "S({};{:?};{};{})",
            split.split_id.as_str(),
            split.direction,
            layout_shape(&split.first),
            layout_shape(&split.second)
        ),
        LayoutNode::Stack(stack) => format!(
            "K({:?};{})",
            stack.pane_ids.iter().map(|id| id.as_str()).collect::<Vec<_>>(),
            stack.expanded_pane_id.as_str()
        ),
        LayoutNode::Viewport(viewport) => format!(
            "V({})",
            viewport.columns.iter().map(|c| layout_shape(&c.root)).collect::<Vec<_>>().join(",")
        ),
    }
}

fn tab_label(tree: &Tree, tab: &cmux::TabSnapshot) -> String {
    let (title, unread) = match &tab.content_id {
        TabContentId::Terminal(id) => (
            tree.terminals.get(id.as_str()).map(|t| t.title.clone()).unwrap_or_default(),
            tree.unread_for_terminal(id.as_str()),
        ),
        TabContentId::Browser(id) => {
            (tree.browsers.get(id.as_str()).map(|b| b.title.clone()).unwrap_or_default(), 0)
        }
    };
    let name = tab.name.clone().filter(|name| !name.is_empty()).unwrap_or(title);
    let name = if name.is_empty() { "terminal".to_owned() } else { name };
    let name: String = if name.chars().count() > 28 {
        format!("{}…", name.chars().take(27).collect::<String>())
    } else {
        name
    };
    if unread > 0 { format!("● {name}") } else { name }
}

fn shorten_home(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && path.starts_with(&home) => {
            format!("~{}", &path[home.len()..])
        }
        _ => path.to_owned(),
    }
}
