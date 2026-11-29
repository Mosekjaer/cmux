//! Client-side mirror of the session's resource tree.
//!
//! The session owns the truth. This module only applies the snapshot and the
//! ordered deltas of `session.events` so the window can render from memory.

use std::collections::BTreeMap;

use cmux::{
    AgentSnapshot, BrowserSnapshot, NotificationSnapshot, PaneSnapshot, ResourceChange,
    ResourceEntitySnapshot, ResourceKind, ResourceSnapshot, ScreenSnapshot, TabSnapshot,
    TerminalSnapshot, WorkspaceSnapshot,
};

#[derive(Default)]
pub struct Tree {
    pub workspaces: BTreeMap<String, WorkspaceSnapshot>,
    pub screens: BTreeMap<String, ScreenSnapshot>,
    pub panes: BTreeMap<String, PaneSnapshot>,
    pub tabs: BTreeMap<String, TabSnapshot>,
    pub terminals: BTreeMap<String, TerminalSnapshot>,
    pub browsers: BTreeMap<String, BrowserSnapshot>,
    pub notifications: BTreeMap<String, NotificationSnapshot>,
    pub agents: BTreeMap<String, AgentSnapshot>,
}

impl Tree {
    pub fn replace(&mut self, snapshot: ResourceSnapshot) {
        *self = Self::default();
        for value in snapshot.workspaces {
            self.workspaces.insert(value.id.as_str().to_owned(), value);
        }
        for value in snapshot.screens {
            self.screens.insert(value.id.as_str().to_owned(), value);
        }
        for value in snapshot.panes {
            self.panes.insert(value.id.as_str().to_owned(), value);
        }
        for value in snapshot.tabs {
            self.tabs.insert(value.id.as_str().to_owned(), value);
        }
        for value in snapshot.terminals {
            self.terminals.insert(value.id.as_str().to_owned(), value);
        }
        for value in snapshot.browsers {
            self.browsers.insert(value.id.as_str().to_owned(), value);
        }
        for value in snapshot.notifications {
            self.notifications.insert(value.id.as_str().to_owned(), value);
        }
        for value in snapshot.agents {
            self.agents.insert(value.id.as_str().to_owned(), value);
        }
    }

    pub fn apply(&mut self, change: ResourceChange) {
        match change {
            ResourceChange::Upsert { value, .. } => self.upsert(value),
            ResourceChange::Delete { resource, id, .. } => self.delete(resource, id.as_str()),
            ResourceChange::Unknown { .. } => {}
        }
    }

    fn upsert(&mut self, value: ResourceEntitySnapshot) {
        match value {
            ResourceEntitySnapshot::Workspace(v) => {
                self.workspaces.insert(v.id.as_str().to_owned(), v);
            }
            ResourceEntitySnapshot::Screen(v) => {
                self.screens.insert(v.id.as_str().to_owned(), v);
            }
            ResourceEntitySnapshot::Pane(v) => {
                self.panes.insert(v.id.as_str().to_owned(), v);
            }
            ResourceEntitySnapshot::Tab(v) => {
                self.tabs.insert(v.id.as_str().to_owned(), v);
            }
            ResourceEntitySnapshot::Terminal(v) => {
                self.terminals.insert(v.id.as_str().to_owned(), v);
            }
            ResourceEntitySnapshot::Browser(v) => {
                self.browsers.insert(v.id.as_str().to_owned(), v);
            }
            ResourceEntitySnapshot::Notification(v) => {
                self.notifications.insert(v.id.as_str().to_owned(), v);
            }
            ResourceEntitySnapshot::Agent(v) => {
                self.agents.insert(v.id.as_str().to_owned(), v);
            }
            _ => {}
        }
    }

    fn delete(&mut self, kind: ResourceKind, id: &str) {
        match kind {
            ResourceKind::Workspace => drop(self.workspaces.remove(id)),
            ResourceKind::Screen => drop(self.screens.remove(id)),
            ResourceKind::Pane => drop(self.panes.remove(id)),
            ResourceKind::Tab => drop(self.tabs.remove(id)),
            ResourceKind::Terminal => drop(self.terminals.remove(id)),
            ResourceKind::Browser => drop(self.browsers.remove(id)),
            ResourceKind::Notification => drop(self.notifications.remove(id)),
            ResourceKind::Agent => drop(self.agents.remove(id)),
            _ => {}
        }
    }

    pub fn workspaces_sorted(&self) -> Vec<&WorkspaceSnapshot> {
        let mut list: Vec<_> = self.workspaces.values().collect();
        list.sort_by_key(|workspace| workspace.index);
        list
    }

    /// The screen a workspace shows: its focused screen, else its first.
    pub fn screen_of(&self, workspace_id: &str) -> Option<&ScreenSnapshot> {
        let mut screens: Vec<_> = self
            .screens
            .values()
            .filter(|screen| screen.workspace_id.as_str() == workspace_id)
            .collect();
        screens.sort_by_key(|screen| screen.index);
        screens.iter().find(|screen| screen.focused).or(screens.first()).copied()
    }

    /// The number of panes in all screens of a workspace.
    pub fn pane_count(&self, workspace_id: &str) -> usize {
        self.panes
            .values()
            .filter(|pane| {
                self.screens
                    .get(pane.screen_id.as_str())
                    .is_some_and(|screen| screen.workspace_id.as_str() == workspace_id)
            })
            .count()
    }

    pub fn tabs_of_pane(&self, pane_id: &str) -> Vec<&TabSnapshot> {
        let mut tabs: Vec<_> =
            self.tabs.values().filter(|tab| tab.pane_id.as_str() == pane_id).collect();
        tabs.sort_by_key(|tab| tab.index);
        tabs
    }

    pub fn tab_of_terminal(&self, terminal_id: &str) -> Option<&TabSnapshot> {
        self.tabs.values().find(|tab| match &tab.content_id {
            cmux::TabContentId::Terminal(id) => id.as_str() == terminal_id,
            cmux::TabContentId::Browser(_) => false,
        })
    }

    pub fn unread_for_terminal(&self, terminal_id: &str) -> usize {
        self.notifications
            .values()
            .filter(|n| is_unread(n) && n.terminal_id.as_ref().is_some_and(|t| t.as_str() == terminal_id))
            .count()
    }
}

/// The identity this install acknowledges notifications under.
pub const CLIENT_ID: &str = "limux";

/// Read state is per client install: a notification stays unread here until
/// this install acknowledged it, whatever other frontends have seen.
pub fn is_unread(notification: &NotificationSnapshot) -> bool {
    notification.unread && !notification.read_by.iter().any(|client| client == CLIENT_ID)
}
