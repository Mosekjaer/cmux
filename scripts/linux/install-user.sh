#!/usr/bin/env bash
# Installs the built engine and Tallymux for the current user: binaries in
# ~/.local/bin, a desktop entry, an icon, and the engine as a systemd user
# service. Run bootstrap.sh first. Re-running upgrades in place.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
release="$root/cmux-tui/target/release"
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"

for binary in cmux-tui cmux-tui-hook tallymux; do
  [ -x "$release/$binary" ] || { echo "missing $release/$binary; run bootstrap.sh" >&2; exit 1; }
done

mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/scalable/apps" "$units"
# install(1) replaces the file by rename, so a running engine keeps its old
# binary until the service restarts.
for binary in cmux-tui cmux-tui-hook tallymux; do
  install -m 0755 "$release/$binary" "$bin/$binary"
done
# The engine's documentation and the agent skills call the CLI `cmux`.
ln -sfn cmux-tui "$bin/cmux"

install -m 0644 "$here/com.mosekjaer.Tallymux.desktop" "$data/applications/"
install -m 0644 "$here/com.mosekjaer.Tallymux.svg" "$data/icons/hicolor/scalable/apps/"
install -m 0644 "$here/cmux-tui.service" "$units/cmux-tui.service"
update-desktop-database "$data/applications" 2>/dev/null || true
gtk-update-icon-cache -q -t "$data/icons/hicolor" 2>/dev/null || true

systemctl --user daemon-reload
systemctl --user enable cmux-tui.service
if systemctl --user is-active --quiet cmux-tui.service; then
  echo "cmux-tui.service is running the previous build. Restarting it ends its"
  echo "terminals; do that when it suits you: systemctl --user restart cmux-tui.service"
else
  systemctl --user start cmux-tui.service
fi
systemctl --user --no-pager --lines=0 status cmux-tui.service || true
