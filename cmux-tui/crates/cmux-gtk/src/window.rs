//! The application window: workspace sidebar, split layout, tab strips.
//!
//! Everything is rebuilt from the mirrored tree. The content area is only
//! rebuilt when the shown screen's layout or its tab labels change, so
//! terminal output never disturbs focus or divider positions.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use cmux::{
    Client, Direction, LayoutDirection, LayoutNode, Pane, PaneId, ScreenId, SplitOptions,
    TabContentId, TabId, TerminalCreateOptions, WorkspaceId,
};
use gtk::{gio, glib};

use crate::backend::{Backend, UiEvent};
use crate::model::Tree;
use crate::terminal::TerminalView;

const CSS: &str = "
.tm-tabs { padding: 2px 4px; }
.tm-tab { padding: 2px 10px; min-height: 0; border-radius: 6px; font-size: 0.9em; }
.tm-tab-active { background: alpha(currentColor, 0.12); font-weight: 600; }
.tm-pane { border: 1px solid alpha(currentColor, 0.12); }
.tm-ws-sub { font-size: 0.85em; opacity: 0.65; }
.tm-unread { color: @warning_color; font-weight: 700; }
";

struct Ui {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    split: adw::OverlaySplitView,
    sidebar: gtk::ListBox,
    content: adw::Bin,
    title: adw::WindowTitle,
    unread: gtk::Label,
}

struct State {
    backend: Backend,
    tree: Tree,
    connected: bool,
    error: Option<String>,
    selected: Option<String>,
    /// Set when the user created a workspace: the next focused workspace the
    /// session reports becomes the selection.
    follow_focus: bool,
    terminals: HashMap<String, TerminalView>,
    focused_terminal: Option<String>,
    sidebar_signature: String,
    content_signature: String,
}

#[derive(Clone)]
pub struct Window {
    ui: Rc<Ui>,
    state: Rc<RefCell<State>>,
    /// True while widgets are rebuilt, so signal handlers fired by the
    /// rebuild itself do not re-enter the state.
    building: Rc<Cell<bool>>,
}

/// Where a pane sits, as owned ids a command thread can use.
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
    pub fn new(app: &adw::Application, backend: Backend) -> Self {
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
            .title_widget(&adw::WindowTitle::new("Workspaces", ""))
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
        sidebar_view.set_content(Some(&sidebar_scroll));

        let title = adw::WindowTitle::new("Tallymux", "");
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        let toggle = gtk::Button::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text("Sidebar (Ctrl+Shift+B)")
            .action_name("win.toggle-sidebar")
            .build();
        header.pack_start(&toggle);
        let unread = gtk::Label::builder().css_classes(["tm-unread"]).visible(false).build();
        header.pack_end(&unread);

        let content = adw::Bin::new();
        let content_view = adw::ToolbarView::new();
        content_view.add_top_bar(&header);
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
            .title("Tallymux")
            .default_width(1280)
            .default_height(800)
            .content(&toasts)
            .build();

        let this = Self {
            ui: Rc::new(Ui { window, toasts, split, sidebar, content, title, unread }),
            state: Rc::new(RefCell::new(State {
                backend,
                tree: Tree::default(),
                connected: false,
                error: None,
                selected: None,
                follow_focus: false,
                terminals: HashMap::new(),
                focused_terminal: None,
                sidebar_signature: String::new(),
                content_signature: String::from("\u{0}"),
            })),
            building: Rc::new(Cell::new(false)),
        };
        this.install_actions(app);
        this.connect_sidebar();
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
                drop(state);
                if reconnected {
                    for terminal in terminals {
                        terminal.detach();
                    }
                }
                self.refresh();
            }
            UiEvent::Delta(changes) => {
                let mut state = self.state.borrow_mut();
                for change in changes {
                    state.tree.apply(change);
                }
                drop(state);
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
            UiEvent::TerminalEnded { id, error } => {
                let state = self.state.borrow();
                let connected = state.connected;
                let view = state.terminals.get(&id).cloned();
                drop(state);
                // While disconnected every stream ends; the reconnect
                // re-attaches them, so only a live session's end is final.
                if let (Some(view), true) = (view, connected) {
                    view.ended(error);
                }
            }
            UiEvent::Failed(message) => {
                self.ui.toasts.add_toast(adw::Toast::new(&message));
            }
        }
    }

    fn install_actions(&self, app: &adw::Application) {
        let add = |name: &str, accel: &str, run: Box<dyn Fn(&Window)>| {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| run(&this));
            self.ui.window.add_action(&action);
            app.set_accels_for_action(&format!("win.{name}"), &[accel]);
        };
        add("new-workspace", "<Ctrl><Shift>n", Box::new(Window::new_workspace));
        add("split-right", "<Ctrl><Shift>d", Box::new(|w| w.split(Direction::Right)));
        add("split-down", "<Ctrl><Shift>e", Box::new(|w| w.split(Direction::Down)));
        add("new-tab", "<Ctrl><Shift>t", Box::new(Window::new_tab));
        add("close-tab", "<Ctrl><Shift>w", Box::new(Window::close_tab));
        add("paste", "<Ctrl><Shift>v", Box::new(Window::paste));
        add(
            "toggle-sidebar",
            "<Ctrl><Shift>b",
            Box::new(|w| w.ui.split.set_show_sidebar(!w.ui.split.shows_sidebar())),
        );
        add("restart-engine", "", Box::new(Window::restart_engine));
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
        let mut state = self.state.borrow_mut();
        state.follow_focus = true;
        state.backend.run(|client| client.current_session().create_workspace(None).map(drop));
    }

    /// The pane holding the focused terminal, else the shown screen's active pane.
    fn current_pane(&self) -> Option<PanePath> {
        let state = self.state.borrow();
        let tree = &state.tree;
        let from_focus = state
            .focused_terminal
            .as_deref()
            .and_then(|terminal| tree.tab_of_terminal(terminal))
            .map(|tab| tab.pane_id.clone());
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

    fn split(&self, direction: Direction) {
        let Some(path) = self.current_pane() else { return };
        self.state.borrow().backend.run(move |client| {
            path.handle(client)
                .split(SplitOptions {
                    direction,
                    ratio: None,
                    viewport_width: None,
                    cwd: None,
                    size: None,
                    correlation_key: None,
                })
                .map(drop)
        });
    }

    fn new_tab(&self) {
        let Some(path) = self.current_pane() else { return };
        self.new_tab_in(path);
    }

    fn new_tab_in(&self, path: PanePath) {
        self.state.borrow().backend.run(move |client| {
            path.handle(client).create_terminal(TerminalCreateOptions::default()).map(drop)
        });
    }

    fn close_tab(&self) {
        let Some(path) = self.current_pane() else { return };
        let state = self.state.borrow();
        let tab = state
            .focused_terminal
            .as_deref()
            .and_then(|terminal| state.tree.tab_of_terminal(terminal))
            .map(|tab| tab.id.clone());
        let Some(tab) = tab else { return };
        state.backend.run(move |client| path.handle(client).tab(tab).close().map(drop));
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
        let backend = self.state.borrow().backend.clone();
        self.ui.window.clipboard().read_text_async(gio::Cancellable::NONE, move |result| {
            if let Ok(Some(text)) = result {
                let text = text.to_string();
                backend.run(move |client| {
                    client.current_session().terminal(id).write_text(text).map(drop)
                });
            }
        });
    }

    fn restart_engine(&self) {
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

    // ---- rendering -----------------------------------------------------

    fn refresh(&self) {
        self.building.set(true);
        self.reconcile_selection();
        self.refresh_sidebar();
        self.refresh_content();
        self.building.set(false);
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
        let rows: Vec<(String, String, String, usize)> = tree
            .workspaces_sorted()
            .into_iter()
            .map(|workspace| {
                let id = workspace.id.as_str().to_owned();
                let mut cwd = String::new();
                let mut unread = 0;
                for screen in tree.screens.values().filter(|s| s.workspace_id.as_str() == id) {
                    for pane in tree.panes.values().filter(|p| p.screen_id == screen.id) {
                        for tab in tree.tabs_of_pane(pane.id.as_str()) {
                            if let TabContentId::Terminal(terminal) = &tab.content_id {
                                unread += tree.unread_for_terminal(terminal.as_str());
                                if cwd.is_empty()
                                    && let Some(terminal) = tree.terminals.get(terminal.as_str())
                                {
                                    cwd = terminal.cwd.clone().unwrap_or_default();
                                }
                            }
                        }
                    }
                }
                (id, workspace.name.clone(), shorten_home(&cwd), unread)
            })
            .collect();
        let total_unread: usize = rows.iter().map(|row| row.3).sum();
        let signature = format!("{rows:?}|{:?}", state.selected);
        let selected = state.selected.clone();
        let title = selected
            .as_ref()
            .and_then(|id| rows.iter().find(|row| &row.0 == id))
            .map(|row| (row.1.clone(), row.2.clone()));
        let changed = signature != state.sidebar_signature;
        state.sidebar_signature = signature;
        drop(state);

        match title {
            Some((name, cwd)) => {
                self.ui.title.set_title(&name);
                self.ui.title.set_subtitle(&cwd);
            }
            None => {
                self.ui.title.set_title("Tallymux");
                self.ui.title.set_subtitle("");
            }
        }
        self.ui.unread.set_visible(total_unread > 0);
        self.ui.unread.set_label(&format!("{total_unread} ulæste"));
        if !changed {
            return;
        }
        self.ui.sidebar.remove_all();
        for (id, name, cwd, unread) in rows {
            let name_label = gtk::Label::builder().label(&name).xalign(0.0).hexpand(true).build();
            name_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            top.append(&name_label);
            if unread > 0 {
                top.append(
                    &gtk::Label::builder().label(format!("● {unread}")).css_classes(["tm-unread"]).build(),
                );
            }
            let body = gtk::Box::new(gtk::Orientation::Vertical, 1);
            body.set_margin_top(4);
            body.set_margin_bottom(4);
            body.append(&top);
            if !cwd.is_empty() {
                let sub = gtk::Label::builder().label(&cwd).xalign(0.0).css_classes(["tm-ws-sub"]).build();
                sub.set_ellipsize(gtk::pango::EllipsizeMode::Start);
                body.append(&sub);
            }
            let row = gtk::ListBoxRow::builder().child(&body).name(&id).build();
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
        let Some(screen) = state.selected.as_deref().and_then(|id| state.tree.screen_of(id)) else {
            let changed = state.content_signature != "empty";
            drop(state);
            if changed {
                self.state.borrow_mut().content_signature = "empty".to_owned();
                self.ui.content.set_child(Some(&self.empty_page()));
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
        let signature = format!("{:?}|{labels}", screen.layout);
        if signature == state.content_signature {
            return;
        }
        let layout = screen.layout.clone();
        let workspace = screen.workspace_id.clone();
        let screen_id = screen.id.clone();
        let focus_target = state.focused_terminal.clone();
        drop(state);
        self.state.borrow_mut().content_signature = signature;

        // Cached terminal widgets move into the new tree, so the old tree
        // must let go of them first.
        self.ui.content.set_child(gtk::Widget::NONE);
        let mut used = Vec::new();
        let root = self.build_node(&layout.root, &workspace, &screen_id, &mut used);
        self.ui.content.set_child(Some(&root));

        let mut state = self.state.borrow_mut();
        let live: Vec<String> = state.tree.terminals.keys().cloned().collect();
        state.terminals.retain(|id, _| live.contains(id));
        let target = focus_target
            .filter(|id| used.contains(id))
            .or_else(|| used.first().cloned())
            .and_then(|id| state.terminals.get(&id).cloned());
        drop(state);
        if let Some(view) = target {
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
                let first = self.build_node(&split.first, workspace, screen, used);
                let second = self.build_node(&split.second, workspace, screen, used);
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
                // The ratio needs the allocated size, which exists only once
                // the divider has been laid out.
                let ratio = split.ratio.clamp(0.05, 0.95);
                let placed = Cell::new(false);
                paned.add_tick_callback(move |paned, _| {
                    let extent = if paned.orientation() == gtk::Orientation::Horizontal {
                        paned.width()
                    } else {
                        paned.height()
                    };
                    if extent <= 0 {
                        return glib::ControlFlow::Continue;
                    }
                    if !placed.replace(true) {
                        paned.set_position((f64::from(extent) * ratio).round() as i32);
                    }
                    glib::ControlFlow::Break
                });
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
                    row.append(&self.build_node(&column.root, workspace, screen, used));
                }
                row.upcast()
            }
        }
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
        for tab in &tabs {
            let is_active = Some(&tab.id) == active.as_ref();
            let button = gtk::Button::builder()
                .label(tab_label(tree, tab))
                .css_classes(["flat", "tm-tab"])
                .build();
            if is_active {
                button.add_css_class("tm-tab-active");
            }
            let this = self.clone();
            let target = (path.clone(), tab.id.clone());
            button.connect_clicked(move |_| this.focus_tab(target.0.clone(), target.1.clone()));
            strip.append(&button);
            if is_active {
                match &tab.content_id {
                    TabContentId::Terminal(id) => pending_terminal = Some(id.clone()),
                    TabContentId::Browser(_) => {
                        body = Some(
                            adw::StatusPage::builder()
                                .icon_name("web-browser-symbolic")
                                .title("Browser-rude")
                                .description("Browser-ruder vises her, når browser-visningen er bygget.")
                                .build()
                                .upcast(),
                        );
                    }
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
        drop(state);

        if let Some(id) = pending_terminal {
            let view = self.terminal_view(&id);
            if let Some(parent) = view.area.parent().and_downcast::<adw::Bin>() {
                parent.set_child(gtk::Widget::NONE);
            }
            used.push(id.as_str().to_owned());
            body = Some(view.area.clone().upcast());
        }

        let holder = adw::Bin::builder().hexpand(true).vexpand(true).build();
        holder.set_child(body.as_ref());
        let pane = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pane.add_css_class("tm-pane");
        pane.set_hexpand(true);
        pane.set_vexpand(true);
        pane.append(&strip);
        pane.append(&holder);
        pane.upcast()
    }

    fn terminal_view(&self, id: &cmux::TerminalId) -> TerminalView {
        let key = id.as_str().to_owned();
        if let Some(view) = self.state.borrow().terminals.get(&key) {
            return view.clone();
        }
        let this = self.clone();
        let on_focus: Rc<dyn Fn(&str)> = Rc::new(move |terminal: &str| {
            if let Ok(mut state) = this.state.try_borrow_mut() {
                state.focused_terminal = Some(terminal.to_owned());
            }
        });
        let backend = self.state.borrow().backend.clone();
        let view = TerminalView::new(&backend, id.clone(), on_focus);
        self.state.borrow_mut().terminals.insert(key, view.clone());
        view
    }

    fn empty_page(&self) -> gtk::Widget {
        let button = gtk::Button::builder()
            .label("Nyt workspace")
            .halign(gtk::Align::Center)
            .css_classes(["suggested-action", "pill"])
            .action_name("win.new-workspace")
            .build();
        adw::StatusPage::builder()
            .icon_name("utilities-terminal-symbolic")
            .title("Ingen workspaces endnu")
            .description(
                "Et workspace samler terminaler, browser-faner og agenter. \
                 Sessionen gemmes i motoren og er der igen efter genstart.\n\
                 Ctrl+Shift+N: nyt workspace",
            )
            .child(&button)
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
