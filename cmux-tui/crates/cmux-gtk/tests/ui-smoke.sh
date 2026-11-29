#!/usr/bin/env bash
# Runs Tallymux on a private Xvfb display against a throwaway session, plays
# input with xdo.py, and leaves a PNG of the window.
#
#   ui-smoke.sh <out.png> <snapshot-delay-ms> <xdo step>...
#
# Needs: Xvfb, a built target/debug/tallymux and target/release/cmux-tui.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
out="$1"; delay="$2"; shift 2
session="${TALLYMUX_TEST_SESSION:-tallymux-test-$$}"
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
  [ -n "${TALLYMUX_TEST_KEEP:-}" ] && return
  [ "$owned" = 1 ] && "$engine" server stop --session "$session" >/dev/null 2>&1 || true
}
trap cleanup EXIT

export CMUX="$engine --session $session"
# A private data dir keeps the test's Chrome profile apart from the user's.
data="$(mktemp -d)"
export XDG_DATA_HOME="$data"
export TALLYMUX_APP_ID="com.mosekjaer.Tallymux.Test$$"
export TALLYMUX_BIN="$root/target/debug/tallymux"
xvfb-run -a -s "-screen 0 1280x800x24" bash -c '
  GDK_BACKEND=x11 GSK_RENDERER=cairo TALLYMUX_SESSION="$1" TALLYMUX_SNAPSHOT="$2,$3" \
    "$4/target/debug/tallymux" &
  app=$!
  sleep 2
  python3 "$5/xdo.py" "${@:6}"
  wait $app
' _ "$session" "$out" "$delay" "$root" "$here" "$@"
