#!/usr/bin/env bash
# Checks `velvet taskwarrior --repair` with a real Taskwarrior 3.6 against a
# velvet-server that is restored from a backup or emptied. Every check prints
# `ok <name>` or `FAIL <name>`; the script exits non-zero when any failed.
#
# Everything runs in one container of the Taskwarrior image, with the server's
# and the CLI's binaries copied in: nothing of the host is mounted.
#
# Usage: tool/taskwarrior/repair.sh <image>|<file>
#   <image>  the server's image, e.g. velvet-server:ci (has a `:`)
#   <file>   or a Linux velvet-server binary
# Env:
#   VELVET_BIN   the Linux velvet CLI (default: target/debug/velvet of this repo)
#   DOCKER       the docker command (default: docker)
#   TW_IMAGE     Taskwarrior 3.6 (default velvet-tw:3.6.0; roundtrip.sh builds it)
set -uo pipefail

if [ "${1:-}" != --inside ]; then
  server=${1:?usage: repair.sh <image>|<file>}
  repo=$(cd "$(dirname "$0")/../.." && pwd)
  read -ra docker <<< "${DOCKER:-docker}"
  work=$(mktemp -d)
  c=velvet-repair-$$
  trap '"${docker[@]}" rm -f "$c" "$c-server" > /dev/null 2>&1; rm -rf "$work"' EXIT
  case $server in
    *:*)
      "${docker[@]}" create --name "$c-server" "$server" > /dev/null &&
        "${docker[@]}" cp "$c-server:/usr/local/bin/velvet-server" "$work/velvet-server" || exit 1
      server=$work/velvet-server
      ;;
  esac
  "${docker[@]}" run -d --name "$c" "${TW_IMAGE:-velvet-tw:3.6.0}" sleep infinity > /dev/null || exit 1
  "${docker[@]}" cp "$server" "$c:/usr/local/bin/velvet-server" || exit 1
  "${docker[@]}" cp "${VELVET_BIN:-$repo/target/debug/velvet}" "$c:/usr/local/bin/velvet" || exit 1
  "${docker[@]}" cp "$0" "$c:/repair.sh" || exit 1
  "${docker[@]}" exec "$c" bash /repair.sh --inside
  exit
fi

failed=0
step() { printf '\n== %s\n' "$*"; }
die() { echo "FAIL setup: $*" >&2; exit 1; }
ok() { echo "ok $1"; }
bad() { printf 'FAIL %s%s\n' "$1" "${2:+: $2}"; failed=1; }
expect() { if [ "$2" = "$3" ]; then ok "$1"; else bad "$1" "expected [$2], got [$3]"; fi; }
has() { if grep -qF -- "$3" <<< "$2"; then ok "$1"; else bad "$1" "no [$3] in [$2]"; fi; }
redact() { sed -E 's#/s/[A-Za-z0-9_-]{20,}#/s/<token>#g'; }

port=8080
url=http://127.0.0.1:$port
start_server() {
  DATA_DIR=$home/server LISTEN=127.0.0.1:$port SIGNUP=open WEB_URL=http://localhost \
    velvet-server > "$home/server.log" 2>&1 &
  srv=$!
  for _ in $(seq 1 100); do
    (exec 3<> "/dev/tcp/127.0.0.1/$port") 2> /dev/null && return
    sleep 0.1
  done
  die "the server didn't start: $(cat "$home/server.log")"
}
stop_server() { kill "$srv"; wait "$srv" 2> /dev/null; }
sync_data=taskchampion-sync-server.sqlite3
backup() { stop_server; rm -rf "$home/backup"; cp -r "$home/server" "$home/backup"; start_server; }
# The sync data only: the accounts stay.
restore() { stop_server; rm -f "$home/server/$sync_data"*; cp "$home/backup/$sync_data"* "$home/server/"; start_server; }
empty() { stop_server; rm -f "$home/server/$sync_data"*; start_server; }

v() { velvet --data "$home/velvet" "$@"; }
t() { task rc.verbose=nothing "$@"; }
# A property of the task titled $1, and how many tasks are titled so.
get() { t _get "$(id "$1").$2"; }
id() { t "description.is:$1" _uuids | head -n 1; }
titled() { t "description.is:$1" "status.not:deleted" count; }
vid() { v --json search "$1" --all | grep -m 1 -oE '[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}'; }
repair() { v taskwarrior --repair "$@" 2>&1; }
db() { md5sum "$tasks/taskchampion.sqlite3" | cut -d ' ' -f 1; }
# Every property in an export, sorted, but for the two that Velvet leaves out.
# It leaves out deleted tasks too.
sorted() { sed -E 's/"(id|urgency)":[0-9.-]+//g' | tr ',{}[]' '\n' | grep . | sort; }
same() {
  v sync > /dev/null; t sync > /dev/null 2>&1; v sync > /dev/null
  expect "$1: both have the same" "$(v export --taskwarrior | sorted | md5sum)" "$(t status.not:deleted velvet_kind.none: export | sorted | md5sum)"
}

# A new account with a Velvet device and a Taskwarrior.
setup() {
  step "$1"
  [ -z "${srv:-}" ] || stop_server
  home=$(mktemp -d)
  export HOME=$home TASKRC=$home/taskrc
  tasks=$home/task
  mkdir -p "$home/server"
  printf '%s\n' confirmation=off 'data.location=~/task' 'uda.zzz.type=string' 'news.version=3.6.0' > "$TASKRC"
  start_server
  local pw=Zk7-velvet-repair-check body
  body="{\"email\":\"tw@example.test\",\"password\":\"$pw\",\"device_name\":\"signup\"}"
  exec 3<> "/dev/tcp/127.0.0.1/$port"
  printf 'POST /account/api/signup HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: %s\r\nConnection: close\r\n\r\n%s' "${#body}" "$body" >&3
  head -n 1 <&3 | grep -q ' 20' || die signup
  exec 3>&-
  printf '%s\n\n' "$pw" | v login --server "$url" --email tw@example.test > /dev/null 2>&1 || die login
  v taskwarrior --yes > /dev/null 2>&1 || die "velvet taskwarrior"
}
both() { v sync > /dev/null; t sync > /dev/null 2>&1 || bad "task sync"; v sync > /dev/null; }

setup "Not needed"
t add first
has "not synced yet" "$(repair)" "hasn't synced yet"
both
before=$(db)
has "nothing to repair" "$(repair)" "Nothing to repair."
expect "nothing changed" "$before" "$(db)"
expect "no files are left" "taskchampion.sqlite3" "$(ls "$tasks" | grep -v -e -wal -e -shm)"

setup "Restored server"
for n in "tw later" "velvet later" "deleted in tw" "deleted in velvet" "done in tw" untouched; do t add "$n"; done
both
backup
t add "synced after the backup" +home project:Work zzz:kept
both
v add "velvet after the backup" > /dev/null
v sync > /dev/null
restore
# Unsent changes in Taskwarrior.
t add "unsent"
t add "waits" wait:2037-01-01
t add "template" due:2037-01-01 recur:weekly
t "uuid:$(id "velvet later")" modify priority:L project:Old
t "uuid:$(id untouched)" annotate "a note"
t "uuid:$(id "deleted in velvet")" modify project:Edited
sleep 1.1
# Newer ones in Velvet, and older than what follows.
u=$(id "velvet later"); v edit "$u" --priority H > /dev/null
v edit "$(id "tw later")" --priority H > /dev/null
v edit "$(id "deleted in tw")" --title "deleted in tw" --priority M > /dev/null
v rm "$(id "deleted in velvet")" > /dev/null
sleep 1.1
t "uuid:$(id "tw later")" modify priority:L
t "uuid:$(id "deleted in tw")" delete
t "uuid:$(id "done in tw")" done
ids=$(t _uuids | sort)
has "task sync stops" "$(t sync 2>&1)" "410"
mkdir -p "$tasks/hooks"
printf '#!/bin/sh\n' > "$tasks/hooks/on-launch"
chmod +x "$tasks/hooks/on-launch"
out=$(repair) || bad "repair" "$out"
printf '%s\n' "$out" | redact
has "it says so" "$out" "Taskwarrior syncs again."
expect "the hooks stay" "on-launch" "$(ls "$tasks/hooks")"
rm -r "$tasks/hooks"
expect "the old database is kept" "1" "$(ls "$tasks" | grep -c before-repair)"
t sync > /dev/null 2>&1 && ok "task sync works" || bad "task sync works"
expect "later in Taskwarrior" L "$(get "tw later" priority)"
expect "later in Velvet" H "$(get "velvet later" priority)"
expect "another property of it, only in Taskwarrior" Old "$(get "velvet later" project)"
expect "deleted in Taskwarrior" deleted "$(t _get "$(t "description.is:deleted in tw" _uuids | head -n 1).status")"
expect "deleted in Velvet" deleted "$(t _get "$(t "description.is:deleted in velvet" _uuids | head -n 1).status")"
expect "completed in Taskwarrior" completed "$(get "done in tw" status)"
expect "a user attribute" kept "$(get "synced after the backup" zzz)"
expect "a waiting task" 1 "$(titled waits)"
expect "a recurrence template" weekly "$(t status:recurring export | grep -o '"recur":"[a-z]*"' | cut -d '"' -f 4)"
expect "an annotation" "a note" "$(get untouched annotations.1.description)"
for n in unsent "synced after the backup" "velvet after the backup"; do expect "once: $n" 1 "$(titled "$n")"; done
expect "no task is gone" "" "$(comm -23 <(echo "$ids") <(t _uuids | sort))"
same "restored"
has "a second run is harmless" "$(repair)" "Nothing to repair."
old=$(ls -d "$tasks"/*before-repair*)
mkdir "$home/old" && cp "$old" "$home/old/taskchampion.sqlite3"
expect "the old database still opens" 1 "$(TASKDATA=$home/old titled unsent)"

setup "Emptied account, Velvet has the tasks"
t add "synced"; both; empty
t add "unsent"
v sync > /dev/null
t sync > /dev/null 2>&1 && bad "task sync stops"
out=$(repair) || bad "repair" "$out"
expect "the synced task" 1 "$(titled synced)"
expect "the unsent task" 1 "$(titled unsent)"
same "emptied"

setup "Emptied account, only Taskwarrior has the tasks"
t add "synced"; t sync > /dev/null 2>&1; empty
t add "unsent"
before=$(db)
has "it asks" "$(repair < /dev/null)" "None of Taskwarrior's tasks were ever in this account"
expect "nothing changed" "$before" "$(db)"
out=$(repair --yes) || bad "repair --yes" "$out"
expect "both tasks" "1 1" "$(titled synced) $(titled unsent)"
same "emptied, only Taskwarrior"

setup 'Stopped halfway, with $TASKDATA'
export TASKDATA=$home/elsewhere
tasks=$TASKDATA
t add "synced"; both; empty
t add "unsent"
mkdir "$home/bin"
# Kills velvet while it waits for `task sync`.
printf '#!/bin/sh\ncase "$*" in *" sync") kill -9 $PPID; exit 1 ;; esac\nexec /usr/local/bin/task "$@"\n' > "$home/bin/task"
chmod +x "$home/bin/task"
before=$(db)
PATH=$home/bin:$PATH v taskwarrior --repair > /dev/null 2>&1
expect "killed: nothing changed" "$before" "$(db)"
expect "killed: Taskwarrior works" 1 "$(titled unsent)"
# Between the two renames.
mv "$tasks/taskchampion.sqlite3" "$tasks/taskchampion.sqlite3.before-repair-20260101-000000"
mkdir "$tasks/velvet-repair-stopped"
rm -f "$tasks"/taskchampion.sqlite3-*
out=$(repair) || bad "repair" "$out"
expect "both tasks" "1 1" "$(titled synced) $(titled unsent)"
expect "no work folder is left" 0 "$(ls "$tasks" | grep -c velvet-repair)"
same "stopped"

unset TASKDATA
setup "Taskwarrior changes meanwhile"
t add "synced"; both; empty
t add "unsent"
mkdir "$home/bin"
printf '#!/bin/sh\ncase "$*" in *" sync") TASKDATA=%s /usr/local/bin/task add meanwhile > /dev/null 2>&1 ;; esac\nexec /usr/local/bin/task "$@"\n' "$tasks" > "$home/bin/task"
chmod +x "$home/bin/task"
has "it stops" "$(PATH=$home/bin:$PATH v taskwarrior --repair 2>&1)" "changed meanwhile"
expect "the change is there" 1 "$(titled meanwhile)"
out=$(repair) || bad "repair" "$out"
expect "all three" "1 1 1" "$(titled synced) $(titled unsent) $(titled meanwhile)"

setup "A replaced key"
t add "synced"; both
t add "unsent"
printf '%s\n' Zk7-velvet-repair-check | v key rotate --yes > /dev/null 2>&1 || bad "key rotate"
has "it asks for the new settings" "$(repair)" "isn't set up for this account"
v taskwarrior --yes > /dev/null 2>&1
t sync > /dev/null 2>&1 && bad "task sync stops"
out=$(repair) || bad "repair" "$out"
expect "both tasks" "1 1" "$(titled synced) $(titled unsent)"
same "replaced key"

step "Result"
stop_server
if [ "$failed" -eq 0 ]; then echo PASS; else echo FAILED; fi
exit "$failed"
