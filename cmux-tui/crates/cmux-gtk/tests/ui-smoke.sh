#!/usr/bin/env bash
# Runs Limux on a private Xvfb display against a throwaway session, plays
# input with xdo.py, and leaves a PNG of the window.
#
#   ui-smoke.sh <out.png> <snapshot-delay-ms> <xdo step>...
#
# Needs: Xvfb, a built target/debug/limux and target/release/cmux-tui.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
out="$1"; delay="$2"; shift 2
session="${LIMUX_TEST_SESSION:-limux-test-$$}"
engine="$root/target/release/cmux-tui"

owned=0
if ! "$engine" --session "$session" server status >/dev/null 2>&1; then
  setsid env -u VTE_VERSION "$engine" server start --session "$session" >/dev/null 2>&1 &
  owned=1
  for _ in $(seq 1 50); do
    "$engine" --session "$session" server status >/dev/null 2>&1 && break
    sleep 0.2
  done
fi
cleanup() {
  rm -rf "${data:-}"
  [ -n "${LIMUX_TEST_KEEP:-}" ] && return
  [ "$owned" = 1 ] && "$engine" server stop --session "$session" >/dev/null 2>&1 || true
}
trap cleanup EXIT

export CMUX="$engine --session $session"
# A private data dir keeps the test's Chrome profile apart from the user's.
data="$(mktemp -d)"
export XDG_DATA_HOME="$data"
# Settings and account choices of a test never touch the user's.
export XDG_CONFIG_HOME="${LIMUX_TEST_CONFIG:-$data/config}"
# A new workspace asks for a Claude account when the machine has several
# profiles, and starts claude in it. Tests that are not about that run
# without both.
if [ -z "${LIMUX_TEST_CONFIG:-}" ]; then
  mkdir -p "$XDG_CONFIG_HOME/limux"
  echo '{"ask_claude_account": false, "auto_claude": false, "auto_claude_tabs": false}' > "$XDG_CONFIG_HOME/limux/settings.json"
fi
export LIMUX_APP_ID="com.mosekjaer.Limux.Test$$"
export LIMUX_BIN="$root/target/debug/limux"
xvfb-run -a -s "-screen 0 1280x800x24" bash -c '
  GDK_BACKEND=x11 GSK_RENDERER=cairo LIMUX_SESSION="$1" LIMUX_SNAPSHOT="$2,$3" \
    "$4/target/debug/limux" &
  app=$!
  sleep 2
  python3 "$5/xdo.py" "${@:6}"
  wait $app
' _ "$session" "$out" "$delay" "$root" "$here" "$@"
