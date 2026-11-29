# cmux on Linux: parity with the macOS app

Status of each macOS feature on Linux, where the Linux side is the `cmux-tui`
engine plus the Limux GTK frontend (`cmux-tui/crates/cmux-gtk`).

Measured on Ubuntu 26.04, GNOME on Wayland, x86_64, branch `linux-port`.
"Evidence" names what was run. UI evidence comes from
`cmux-tui/crates/cmux-gtk/tests/ui-smoke.sh`, which runs the window on Xvfb and
plays real key and pointer events through XTEST; Wayland lets no client inject
input, so nothing here was driven on the live GNOME session.

Status: **done** (works, with evidence), **partial** (works with a stated gap),
**missing** (not built), **n/a** (Apple-only, see non-goals in
`.plans/0001-linux-port.md`).

## Engine

| Item | Status | Evidence |
|---|---|---|
| Builds from the fork | done | `scripts/linux/bootstrap.sh`; `cargo build --release -p cmux-tui` |
| Runs as a user service | done | `systemctl --user is-active cmux-tui.service` gives `active`; socket `/run/user/1000/cmux-tui-1000/main.sock` |
| Terminals inherit the graphical session | done | a shell in the service prints `WAYLAND_DISPLAY=wayland-0`, `DISPLAY=:0`, empty `VTE_VERSION` |
| CLI | done | `cmux` is a symlink to `cmux-tui`; `cmux workspace list`, `cmux terminal <id> screen read` |
| Engine test suite on this machine | partial | `cargo test -p cmux-pty -p ghostty-vt -p cmux-tui-core`: 1567 passed, 2 failed in `cmux-tui-core` (`killed_kitty_surface_cannot_block_the_next_terminal_reservation`, `journal_review_maintenance_diagnostic_hides_upstream_errors`); both pass when run alone, so they depend on load in the parallel run. The other crates' suites were not run |

## Limux

| macOS feature | Status | Evidence / gap |
|---|---|---|
| Workspaces in a sidebar | done | Ctrl+Shift+N creates one; rows show name, directory, unread count |
| Open a folder as a workspace | done | `limux /usr/share/doc` in a second process created workspace `doc` with one pane in that directory |
| Rename and close workspace | done | Ctrl+Shift+R, typed `alfa`, Enter: `workspace list` showed `alfa`. "Luk workspace" from the palette and a click on the confirm button left no workspace |
| Reorder workspaces by drag | missing | |
| Splits | done | Ctrl+Shift+D / E; keyboard focus moves to the new pane; new pane starts in the focused shell's directory |
| Divider drag stored in the session | done | dragging the divider 180 px left changed the split ratio in `screen list` from 0.5 to 0.317 |
| Directional focus | done | Ctrl+Shift+Left after two splits moved typing to the left pane |
| Tabs in a pane | partial | new tab, switch by click, close (Ctrl+Shift+W, close button); double-click on a tab renamed it to `beta`; no drag between panes |
| Terminal rendering | done | colours, bold, italic, underline, inverse, CJK, emoji, 16-colour palette rendered from the session's render stream |
| Keyboard input | done | text through the input method, named keys and Ctrl/Alt chords through the session's encoder |
| Paste | partial | Ctrl+Shift+V writes the clipboard text; `terminal.input.write` has no bracketed-paste flag, so text with more than one line is confirmed in a dialog first: two copied lines reached `cat` after a click on "Indsæt", and Enter in the dialog cancels |
| Selection and copy | done | drag selects, Ctrl+Shift+C copies, pasted back in the same test |
| Mouse in terminal programs | partial | with SGR mouse reporting on, a click produced `<0;24;13M` and `m` and a wheel notch three `<64;24;13M`; drag is always a local selection, and vim and htop themselves were not run |
| Scrollback | done | wheel moved the view into history (`seq 200` showed 163 to 181) |
| Search in terminal | missing | |
| Notification rings and panel | done | unread dot on tab, ring on pane, count on workspace row and header; Ctrl+Shift+J jumped to the terminal and cleared the count |
| Desktop notifications | partial | sent through `GNotification` with a click action; not observed on the live desktop, since the tests run on Xvfb |
| Agent state in the sidebar | partial | shows "agent venter på dig" / "agent arbejder" from `agent` records; hooks now report, but the rows were not observed in the window with a running agent |
| Agent hooks for Claude Code | done | `env -u CLAUDE_CONFIG_DIR cmux agent hook install claude` wrote `~/.claude/settings.json`, which the `~/.claude-5x` profile shares through a symlink; `claude -p` in an engine terminal produced the notification "Claude finished". Outside an engine terminal the command is a no-op, except inside tmux, where it starts the installed helper |
| Browser panes | done | Ctrl+Shift+L, typed `example.com`, the page rendered in the pane through headless Google Chrome leased with `register-browser-provider` |
| Browser input | done | on a local test page a click focused a text field and typed `abc` appeared in it; the tab shows the address, not the page title |
| Browser automation for agents | partial | the engine owns the pages, so its browser operations apply; not exercised with an agent |
| Command palette | done | Ctrl+Shift+P, typed `split n`, Enter: the pane count went from 1 to 2 |
| Settings window | missing | font, theme and shortcuts are fixed in code |
| Session restore | partial | after `server stop` and `server start` the workspace, both panes and their terminals were back; the shells are new processes |
| Reconnect after engine loss | partial | the window shows the error page and retries every 2 s; not exercised by a UI test |
| Multiple windows | missing | one window per process |
| SSH and remote | missing | engine supports it; no UI |
| Diff viewer, agent chat | missing | need the WebKitGTK pane |
| Cloud VMs | missing | engine CLI only |
| Plugins and sidebar plugins | missing | |
| Auto-update, menu bar extra, Finder services, iOS pairing, simulator, tunnel extension, computer use | n/a | |

## Known defects

- After a pane with bash becomes narrower, the cursor is drawn about 13
  columns left of the prompt's end until the next key press. The engine itself
  reports that column (`terminal <id> screen read --details`). A bash started
  with `--norc` does not show it, so it comes from readline's redraw of the
  prompt with Ghostty's shell integration, not from the frontend.
- If the engine is started from a VTE terminal, `VTE_VERSION` leaks to its
  shells, `/etc/profile.d/vte.sh` appends an OSC ending in a backslash to
  `PS0`, and Ghostty's `${ __ghostty_preexec_hook; }` is then printed
  literally before each command's output. The systemd unit clears the
  variable; `cmux-tui server start` from GNOME Terminal still shows it.
- One wheel notch sends three wheel events to a program with mouse reporting.
- Wide glyphs from fallback fonts sit slightly below the baseline.
- Drawing speed is not measured.

## Changes to upstream code

Kept small so `git merge upstream/main` stays cheap:

- `cmux-tui/Cargo.toml`: `crates/cmux-gtk` added as a non-default member.
- `cmux-tui/bindings/rust` (SDK): unknown fields are ignored instead of
  failing a stream; `NotificationSnapshot.read_by`; `ack_notifications` and
  `clear_notifications`. The engine at this revision sends `graphics`,
  `history_epoch` and `read_by`, which the SDK rejected.
