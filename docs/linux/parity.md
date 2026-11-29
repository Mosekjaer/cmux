# cmux on Linux: parity with the macOS app

Status of each macOS feature on Linux, where the Linux side is the `cmux-tui`
engine plus the Limux GTK frontend (`cmux-tui/crates/cmux-gtk`).

Measured on Ubuntu 26.04, GNOME on Wayland, x86_64, branch `linux-port`.
"Evidence" names what was run. UI evidence comes from
`cmux-tui/crates/cmux-gtk/tests/ui-smoke.sh`, which runs the window on Xvfb and
plays real key and pointer events through XTEST, and from
`tests/ui-regress.sh`, which plays 17 such scenarios and checks each against
the session (all pass); Wayland lets no client inject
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
| Workspaces in a sidebar | done | Ctrl+Shift+N creates one; a row shows name, Claude account, unread count, git branch with `*` for uncommitted changes, number of terminals, directory, the newest unread notification and the agent's state. Listening ports and pull-request status, which the macOS sidebar shows, are not there |
| Open a folder as a workspace | done | `limux /usr/share/doc` in a second process created workspace `doc` with one pane in that directory |
| Rename and close workspace | done | Ctrl+Shift+R, typed `alfa`, Enter: `workspace list` showed `alfa`. Closing the last tab, or `exit` in the last shell, closes the workspace; a workspace that is already empty shows "Ny terminal" and "Luk workspace" |
| Reorder workspaces by drag | done | dragging the second row onto the first swapped `workspace-1` and `workspace-2` in `workspace list` |
| Splits | done | Ctrl+Shift+D / E; keyboard focus moves to the new pane; new pane starts in the focused shell's directory |
| Divider drag stored in the session | done | dragging the divider 180 px left changed the split ratio in `screen list` from 0.5 to 0.317 |
| Directional focus | done | Ctrl+Shift+Left after two splits moved typing to the left pane |
| Tabs in a pane | done | new tab, switch by click, close (Ctrl+Shift+W, close button); double-click renamed a tab to `gamma`; dragging a tab from the left pane to the right pane's tab bar moved it there (`tab list` showed pane and index change) |
| Terminal rendering | done | colours, bold, italic, underline, inverse, CJK, emoji, 16-colour palette rendered from the session's render stream |
| Keyboard input | done | text through the input method, named keys and Ctrl/Alt chords through the session's encoder |
| Paste | partial | Ctrl+Shift+V writes the clipboard text; `terminal.input.write` has no bracketed-paste flag, so text with more than one line is confirmed in a dialog first: two copied lines reached `cat` after a click on "Indsæt", and Enter in the dialog cancels |
| Selection and copy | done | drag selects, Ctrl+Shift+C copies, pasted back in the same test |
| Mouse in terminal programs | done | htop drew correctly, and a click on its `MEM%` header moved the sort marker there; with SGR mouse reporting on, a click produced `<0;24;13M` and `m`. A wheel notch is one report and only reaches a program on the alternate screen (elsewhere the wheel scrolls history); drag is always a local selection. In Neovim with `mouse=a`, a click moved the cursor into the typed line and `x` deleted the character there; `:wq` saved the file |
| Scrollback | done | the session does not scroll a row-rendered attachment, so the view pages through `terminal.history.read` itself: four wheel notches after `seq 300` showed 251 to 289; Shift+PageUp/PageDown page; typing returns to the live screen |
| Search in terminal | done | Ctrl+Shift+F, typed `42` after `seq 300`: "2 af 3" with 142 highlighted and scrolled into view; Enter walks to older matches |
| Notification rings and panel | done | unread dot on tab, ring on pane, count on workspace row and header; Ctrl+Shift+J jumped to the terminal and cleared the count |
| Desktop notifications | partial | sent through `GNotification` with a click action; not observed on the live desktop, since the tests run on Xvfb |
| Agent state in the sidebar | partial | shows "agent venter på dig" / "agent arbejder" from `agent` records; a running Claude was registered as `idle` with its session id, but the two labels were not observed in the window |
| Agent hooks for Claude Code | done | `env -u CLAUDE_CONFIG_DIR cmux agent hook install claude` wrote `~/.claude/settings.json`, which the `~/.claude-5x` profile shares through a symlink; `claude -p` in an engine terminal produced the notification "Claude finished". Outside an engine terminal the command is a no-op, except inside tmux, where it starts the installed helper |
| Browser panes | done | Ctrl+Shift+L, typed `example.com`, the page rendered in the pane through headless Google Chrome leased with `register-browser-provider` |
| Browser input | done | on a local test page a click focused a text field and typed `abc` appeared in it; the tab shows the address, not the page title |
| Browser automation for agents | partial | the engine owns the pages, so its browser operations apply; not exercised with an agent |
| Command palette | done | Ctrl+Shift+P, typed `split n`, Enter: the pane count went from 1 to 2 |
| Settings window | done | Ctrl+comma: theme "Lyst" recoloured the window and was saved; "Split højre" was changed to Alt+D, which then split and Ctrl+Shift+D no longer did; the font button was not exercised, Ctrl+plus still saved size 13 |
| Session restore | partial | after `server stop` and `server start` the workspace, both panes and their terminals were back; the shells are new processes |
| Reconnect after engine loss | partial | the window shows the error page and retries every 2 s; not exercised by a UI test |
| Multiple windows | done | Ctrl+Shift+Alt+N opened a second window on the same session (clients 4 to 7); closing it returned the count to 4 and the first window still took typing |
| SSH and remote | done | "Forbind til SSH-vært" against a private sshd on localhost opened the remote session in its own window with its workspace and a working terminal; a dead host gave ssh's "Connection refused" in a dialog. The host needs the same `cmux-tui` build in `~/.local/bin` and key login; browser panes are off in such a window |
| Diff viewer | done | native, not the macOS web view: Ctrl+Shift+G in a test repository listed `M a.txt` and `?? b new.txt` with the coloured diff against HEAD. Read-only: no staging, no review comments |
| Agent chat | partial | native: Ctrl+Shift+A on a terminal with a running Claude showed its conversation from the transcript file, and a prompt sent from the chat was answered there. Claude only; tool calls are one line each; questions and permission prompts are answered in the terminal |
| Cloud VMs | n/a | need an account with upstream's hosted service; nothing was built or tested |
| Plugins and sidebar plugins | done | "Plugins" installed a sidebar plugin from a local git repository, "Brug" selected it, and its output appeared under the workspace list without a restart; keys typed there reached it. Agent plugins use the same dialog and were not installed in a test |
| Claude account per workspace | done | Linux addition: a new workspace asks for the account when the machine has several profiles (can be turned off); the choice is stored per workspace. A fake `claude` in a workspace set to `~/.claude-5x` saw that `CLAUDE_CONFIG_DIR`, saw none before the choice, and kept its own when the command set one |
| Start Claude Code automatically | done | Linux addition: a new workspace, tab or split starts `claude` with the workspace's account (two switches in the settings). A third switch, off by default, adds `--dangerously-skip-permissions`: with it on, workspace, tab and split each started `claude --settings … --dangerously-skip-permissions`; with it off, none had the flag |
| Agents started by an agent | done | `cmux agent start` from a Claude in a workspace: seven starts, three of them at the same time, each ran through the `claude` shim with the workspace's `CLAUDE_CONFIG_DIR`. The caller keeps the left half of the screen and the agents fill the right half as two columns of equal rows. Seen in the session's layout tree and process environments, not in the window |
| Auto-update, menu bar extra, Finder services, iOS pairing, simulator, tunnel extension, computer use | n/a | |

## Known defects

- Found in real use on 2026-11-29 and fixed: a terminal record without
  `lifecycle` ended the event stream ("Ingen forbindelse til motoren",
  `missing field lifecycle`); a re-attached terminal could be marked
  "terminalen er lukket"; a closed tab left its shell running; a workspace
  without tabs could not be used or closed. Which engine path sends the
  record without `lifecycle` was not found; the SDK now derives it.

- After a pane with bash becomes narrower, a prompt that now wraps is drawn
  twice: readline redraws it below the reflowed copy. The cursor itself is
  where the engine reports it. (The earlier "cursor 13 columns left" entry
  was this wrap, misread.)
- If the engine is started from a VTE terminal, `VTE_VERSION` leaks to its
  shells, `/etc/profile.d/vte.sh` appends an OSC ending in a backslash to
  `PS0`, and Ghostty's `${ __ghostty_preexec_hook; }` is then printed
  literally before each command's output. The systemd unit clears the
  variable; `cmux-tui server start` from GNOME Terminal still shows it.
- A program that reads the mouse on the normal screen (not the alternate
  one) does not get the wheel: with scrollback present the wheel scrolls it.
- A browser tab shows its address, not the page title.
- Wide glyphs from fallback fonts sit slightly below the baseline.
- Drawing one frame took 1.1 ms on average (worst 6.3 ms) at 110x39 cells
  under Xvfb with `LIMUX_DRAW_STATS=1`. Frames per second on the real
  display were not measured.

## Changes to upstream code

Kept small so `git merge upstream/main` stays cheap:

- `cmux-tui/Cargo.toml`: `crates/cmux-gtk` added as a non-default member.
- `cmux-tui/bindings/rust` (SDK): unknown fields are ignored instead of
  failing a stream; `NotificationSnapshot.read_by`; `ack_notifications` and
  `clear_notifications`. The engine at this revision sends `graphics`,
  `history_epoch` and `read_by`, which the SDK rejected.
- `cmux-tui/crates/cmux-tui`: new `claude_account.rs`, called from
  `claude_wrapper.rs`, sets `CLAUDE_CONFIG_DIR` from
  `cmux-tui/claude-accounts.json` for the calling terminal's workspace.
- `cmux-tui/crates/cmux-tui/src/cli/agent_start`: the launch script puts
  the shim folder first on `PATH` again (a login shell's startup files
  moved `~/.local/bin` ahead of it, so `agent start` ran the real `claude`
  without the workspace's account); new `tiling.rs` places agents in two
  columns right of the caller; starts take a lock while they place.
