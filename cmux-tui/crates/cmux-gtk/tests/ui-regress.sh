#!/usr/bin/env bash
# Plays the user's main paths through Limux on Xvfb and checks each result
# against the session. One scenario is one window on its own throwaway
# session; `ui-smoke.sh` does the driving.
#
#   ui-regress.sh [name-substring]
#
# Needs what ui-smoke.sh needs. Exits non-zero when a scenario fails.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
only="${1:-}"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
passed=0; failed=0; failures=()

# Shell fragments for `sh:` steps. $CMUX is the CLI bound to the test session.
ids='$CMUX --json terminal list | python3 -c "import json,sys;[print(t[\"id\"]) for t in json.load(sys.stdin)]"'
screens="for t in \$($ids); do \$CMUX terminal \$t screen read; done"
count() { echo "\$CMUX --json $1 list | python3 -c \"import json,sys;print(len(json.load(sys.stdin)))\""; }
panes="$(count pane)"; tabs="$(count tab)"; workspaces="$(count workspace)"; clients="$(count client)"
names='$CMUX --json workspace list | python3 -c "import json,sys;print([w[\"name\"] for w in sorted(json.load(sys.stdin),key=lambda w:w[\"index\"])])"'
orphans='$CMUX --json terminal list | python3 -c "import json,sys;print(sum(1 for t in json.load(sys.stdin) if t[\"running\"] and not t[\"tab_ids\"]))"'

# scenario <name> <snapshot-ms> <expected extended regex> <steps...>
scenario() {
  local name="$1" delay="$2" expect="$3"; shift 3
  [[ -n "$only" && "$name" != *"$only"* ]] && return
  local log="$out/$name.log"
  env -u CLAUDE_CONFIG_DIR "$here/ui-smoke.sh" "$out/$name.png" "$delay" "$@" >"$log" 2>&1
  [ -n "${UI_REGRESS_VERBOSE:-}" ] && grep -v libEGL "$log"
  if grep -Eq -- "$expect" "$log"; then
    passed=$((passed + 1)); printf 'PASS  %s\n' "$name"
  else
    failed=$((failed + 1)); failures+=("$name"); printf 'FAIL  %s  (expected /%s/)\n' "$name" "$expect"
    grep -v 'libEGL' "$log" | tail -6 | sed 's/^/      /'
  fi
}

new="key:ctrl+shift+n sleep:1.5"

scenario typing 7000 '^regress-typed$' \
  sleep:1.5 $new 'type:echo regress-typed' key:Return sleep:0.8 "sh:$screens"

# The terminal list has no fixed order, so the left pane is recognised by a
# marker typed into it before the split.
scenario split-and-focus 12000 'PANES=2 BOTH-IN-ONE' \
  sleep:1.5 $new 'type:echo first-pane' key:Return sleep:0.5 key:ctrl+shift+d sleep:1.5 \
  key:ctrl+shift+Left sleep:0.6 'type:echo in-left' key:Return sleep:0.8 \
  "sh:echo PANES=\$($panes) \$(for t in \$($ids); do s=\$(\$CMUX terminal \$t screen read); echo \"\$s\" | grep -q '^first-pane' && echo \"\$s\" | grep -q '^in-left' && echo BOTH-IN-ONE; done)"

scenario tabs-close-terminal 12000 'TWO=2 ONE=1 ORPHANS=0 WS=0' \
  sleep:1.5 $new key:ctrl+shift+t sleep:1 "sh:printf 'TWO=%s ' \$($tabs)" \
  key:ctrl+shift+w sleep:1 "sh:printf 'ONE=%s ORPHANS=%s ' \$($tabs) \$($orphans)" \
  key:ctrl+shift+w sleep:1.5 "sh:echo WS=\$($workspaces)"

scenario exit-closes-workspace 10000 'WS=0 ORPHANS=0' \
  sleep:1.5 $new sleep:1 type:exit key:Return sleep:2.5 "sh:echo WS=\$($workspaces) ORPHANS=\$($orphans)"

scenario empty-workspace-gets-terminal 10000 'PANES=1' \
  sleep:1.5 'sh:$CMUX workspace create --name hollow --empty >/dev/null' sleep:1.5 \
  move:100,70 click sleep:1 move:686,548 click sleep:1.5 "sh:echo PANES=\$($panes)"

scenario rename-workspace 9000 "\['alfa'\]" \
  sleep:1.5 $new key:ctrl+shift+r sleep:0.8 type:alfa key:Return sleep:0.8 "sh:$names"

scenario rename-tab 9000 '"name": *"beta"' \
  sleep:1.5 $new move:330,72 click click sleep:0.8 type:beta key:Return sleep:0.8 \
  'sh:$CMUX --json tab list | python3 -m json.tool | grep "\"name\""'

scenario palette 9000 'PANES=2' \
  sleep:1.5 $new key:ctrl+shift+p sleep:0.6 'type:split n' key:Return sleep:1.5 "sh:echo PANES=\$($panes)"

scenario paste-confirm 13000 '^twoone$' \
  sleep:1.5 $new 'type:clear; echo one; echo two' key:Return sleep:0.6 \
  move:292,108 down sleep:0.2 move:400,108 move:340,126 sleep:0.2 up key:ctrl+shift+c sleep:0.3 \
  type:cat key:Return key:ctrl+shift+v sleep:1 move:718,474 sleep:0.2 click sleep:1 "sh:$screens"

scenario divider-drag 11000 'RATIO=0\.[0-4]' \
  sleep:1.5 $new key:ctrl+shift+d sleep:1.5 move:781,400 sleep:0.3 down sleep:0.3 \
  move:760,400 sleep:0.1 move:700,400 sleep:0.1 move:600,400 sleep:0.3 up sleep:1 \
  'sh:echo RATIO=$($CMUX --json screen list | grep -o "\"ratio\": *[0-9.]*" | grep -o "[0-9.]*$")'

# A ratio set by a command (as `agent start` does to even out its rows)
# moves the divider that is already on screen.
scenario external-ratio 11000 'NARROWER' \
  sleep:1.5 $new key:ctrl+shift+d sleep:1.5 key:ctrl+shift+Left sleep:0.5 'type:clear; tput cols' key:Return sleep:0.5 \
  'sh:P=$($CMUX --json pane list | python3 -c "import json,sys;print(json.load(sys.stdin)[0][\"id\"])"); I=$($CMUX --json screen list | grep -o "split_[0-9a-f]\{32\}" | head -1); $CMUX pane $P split ratio set --split $I --ratio 0.25 >/dev/null' \
  sleep:1.5 'type:tput cols' key:Return sleep:0.6 \
  "sh:set -- \$($screens | grep -E '^[0-9]+\$'); [ \$2 -lt \$1 ] && echo NARROWER"

scenario workspace-reorder 12000 "\['workspace-2', 'workspace-1'\]" \
  sleep:1.5 $new $new move:100,150 sleep:0.2 down sleep:0.3 move:105,140 sleep:0.1 \
  move:110,110 sleep:0.1 move:110,90 sleep:0.1 move:110,75 sleep:0.4 up sleep:1.2 "sh:$names"

scenario tab-drag 12000 'IN-RIGHT=2' \
  sleep:1.5 $new key:ctrl+shift+t sleep:1 key:ctrl+shift+d sleep:1.5 \
  move:330,72 sleep:0.2 down sleep:0.3 move:340,73 sleep:0.1 move:500,73 sleep:0.1 \
  move:800,73 sleep:0.1 move:1000,72 sleep:0.4 up sleep:1.5 \
  'sh:echo IN-RIGHT=$($CMUX --json tab list | python3 -c "import json,sys,collections;c=collections.Counter(t[\"pane_id\"] for t in json.load(sys.stdin));print(max(c.values()))")'

# Both terminals get a notification: the one in view is read on arrival,
# the one in the other workspace stays unread until the jump.
scenario notification-jump 13000 'UNREAD-BEFORE=1 UNREAD-AFTER=0' \
  sleep:1.5 $new $new \
  "sh:for t in \$($ids); do \$CMUX notification create --title note --body tekst --terminal \$t >/dev/null; done" \
  sleep:1.5 \
  'sh:echo UNREAD-BEFORE=$($CMUX --json notification list | python3 -c "import json,sys;print(sum(1 for n in json.load(sys.stdin) if \"limux\" not in n[\"read_by\"]))") > '"$out"'/unread' \
  key:ctrl+shift+j sleep:1.5 \
  'sh:echo $(cat '"$out"'/unread) UNREAD-AFTER=$($CMUX --json notification list | python3 -c "import json,sys;print(sum(1 for n in json.load(sys.stdin) if \"limux\" not in n[\"read_by\"]))")'

scenario second-window 12000 'CLOSED-BACK-TO-ONE' \
  sleep:1.5 $new "sh:$clients > $out/one" key:ctrl+shift+alt+n sleep:2 "sh:$clients > $out/two" \
  move:1242,27 sleep:0.2 click sleep:2.5 \
  "sh:[ \$(cat $out/two) -gt \$(cat $out/one) ] && [ \$($clients) -eq \$(cat $out/one) ] && echo CLOSED-BACK-TO-ONE"

scenario shortcut-change 14000 'ALT-D=2 OLD=2' \
  sleep:1.5 $new key:ctrl+comma sleep:1 move:695,56 click sleep:0.8 move:790,571 click sleep:0.8 \
  key:alt+d sleep:0.8 key:Escape sleep:0.8 key:alt+d sleep:1.2 "sh:echo ALT-D=\$($panes) > $out/altd" \
  key:ctrl+shift+d sleep:1.2 "sh:echo \$(cat $out/altd) OLD=\$($panes)"

scenario htop-mouse 11000 'MEM%.' \
  sleep:1.5 $new type:htop key:Return sleep:2.5 move:770,258 sleep:0.2 click sleep:1.5 \
  "sh:$screens | grep 'PID USER' | grep -o 'MEM%.' | grep -v 'MEM% '"

printf '\n%d passed, %d failed\n' "$passed" "$failed"
[ "$failed" -eq 0 ] || { printf 'failed: %s\n' "${failures[*]}"; exit 1; }
