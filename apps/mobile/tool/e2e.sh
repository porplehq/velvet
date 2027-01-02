#!/usr/bin/env bash
# Host-side driver for the on-device integration tests.
#   tool/e2e.sh <scenario>
# Needs: a running emulator/device (DEVICE, default emulator-5554), cargo and
# flutter on PATH, and a velvet-server on 127.0.0.1:8080 (the script gives the
# emulator the same address) open to signups, with the rate limits raised:
#   LISTEN=127.0.0.1:8080 DATA_DIR=<dir> WEB_URL=http://web.test SIGNUP=open \
#   RATE_SIGNUP_PER_HOUR=100000 RATE_LOGIN_PER_MIN=100000 \
#   RATE_LOGIN_IP_PER_MIN=100000 RATE_PAIR_PER_MIN=100000 \
#   target/debug/velvet-server
# The scenarios that start a second server use target/debug/velvet-server
# (cargo build -p velvet-server).
# Every account is a throwaway one (POST account/api/signup). The CLI, the
# second device, signs in with `velvet login`; the phone signs in through the
# app's sign-in machine, with a setup code from `velvet pair` or with an email
# and password. Codes, keys, session tokens and the password reach the phone
# only through --dart-define or adb, are never printed, and must not appear
# in the device log (check_logcat, after each scenario).
#
# instant_sync (not an on-device test: it drives the real app through adb and
# uiautomator, because the push has to start the app's own background engine)
# needs, besides the above, Docker (or Docker inside WSL) and the network for
# the first run:
#  - ntfy, the UnifiedPush distributor, runs in a container (the image is
#    pinned by tag and digest, NTFY_IMAGE; its settings are tool/ntfy/
#    server.yml) on the host's 127.0.0.1:2586, and `adb reverse` gives the
#    phone the same address. The push endpoint the ntfy app hands the app is
#    then http://127.0.0.1:2586/up..., which velvet-server on the host can post
#    to as well (10.0.2.2 would work from the phone only). velvet-server runs on
#    8190 with ALLOW_HTTP_ENDPOINTS=true and ENDPOINT_HOSTS=127.0.0.1.
#  - the ntfy Android app (F-Droid build, NTFY_APK_VERSION) is downloaded from
#    its GitHub release into tool/.cache (git-ignored, never committed),
#    checked against NTFY_APK_SHA256, installed, and its default server is set
#    to the local ntfy in its preferences file (needs `su` on the emulator:
#    any image but the Play Store ones). Nothing is left to do by hand.
#  - the debug app is built here unless VELVET_APK names a built one (CI does),
#    with VELVET_E2E_SIGNIN=true: it signs in with the setup code this script
#    leaves in its files (lib/src/debug_sign_in.dart). Nothing is typed: a
#    slow emulator loses text.
# The steps: sign in with a setup code; Settings says "On, through ntfy"; the
# app's process is killed and a CLI edit reaches it within 10 s through the
# background engine the push starts; the same with the app open (the list
# refreshes) and sent home; a revoked session reads signed out within 10 s.
set -euo pipefail
set +x

SCENARIO="${1:?usage: tool/e2e.sh <scenario>}"
HERE="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
DEVICE="${DEVICE:-emulator-5554}"
SERVER_URL="${SERVER_URL:-http://127.0.0.1:8080}"
# The phone reaches this PC's ports 8080 and 8190 at its own (`adb reverse`): a
# setup code names one server address, for both devices.
PHONE_URL="${PHONE_URL:-$SERVER_URL}"
# Debug builds (flutter test, and instant_sync's APK) are app.velvettasks.debug,
# profile builds (perf) app.velvettasks.profile: see android/app/build.gradle.kts.
APP_ID=app.velvettasks.debug
# The activity keeps the namespace (app.velvettasks), not the debug application id, so a
# relative ".MainActivity" would name app.velvettasks.debug.MainActivity, which does not exist.
ACTIVITY=app.velvettasks.MainActivity
ADB="${ADB:-adb}"
# Git Bash would rewrite /sdcard-style arguments for adb.
export MSYS_NO_PATHCONV=1
# The CLI would take it as the account's key.
unset VELVET_KEY VELVET_TOKEN

(cd "$ROOT" && cargo build -q -p velvet-cli)
VELVET="$ROOT/target/debug/velvet"
[ -x "$VELVET" ] || VELVET="$ROOT/target/debug/velvet.exe"
velvet_server() {
  PS="$ROOT/target/debug/velvet-server"
  [ -x "$PS" ] || PS="$ROOT/target/debug/velvet-server.exe"
  [ -x "$PS" ] || fail "velvet-server not built: cargo build -p velvet-server"
}

CLI_DIR="$(mktemp -d)"
# Native Windows programs need a Windows-style path.
CLI_DIR="$(cygpath -m "$CLI_DIR" 2>/dev/null || echo "$CLI_DIR")"
# This run's secrets, one per line, for check_logcat. Never printed.
SECRETS="$CLI_DIR/secrets"
: > "$SECRETS"
# The password of every account this script makes.
PASSWORD='e2e-correct-horse-battery-staple-41'
secret() { [ -z "$1" ] || printf '%s\n' "$1" >> "$SECRETS"; }
secret "$PASSWORD"

# The CLI is the second device. CLI_DATA names its data dir; new_account
# switches to a fresh one, signed in to a new account.
CLI_DATA="$CLI_DIR"
cli() { "$VELVET" --data "$CLI_DATA" "$@"; }

EXTRA_DIRS=()
# A new temp dir, removed at exit: NEW_DIR. (Not in a $(...): the list
# would not keep it.)
new_dir() {
  NEW_DIR="$(mktemp -d)"
  NEW_DIR="$(cygpath -m "$NEW_DIR" 2>/dev/null || echo "$NEW_DIR")"
  EXTRA_DIRS+=("$NEW_DIR")
}
# Stop the second server before removing its data dir: on Windows its open
# database can't be deleted, and a failed rm must not end the trap early.
trap '{ ! declare -F instant_sync_cleanup > /dev/null || instant_sync_cleanup; } 2> /dev/null || true; { [ -z "${SERVER2_PID:-}" ] || { kill "$SERVER2_PID"; wait "$SERVER2_PID"; }; } 2> /dev/null || true; kill ${PAIR_PIDS[@]+"${PAIR_PIDS[@]}"} 2> /dev/null || true; rm -rf "$CLI_DIR" ${EXTRA_DIRS[@]+"${EXTRA_DIRS[@]}"} 2> /dev/null || true; [ -z "${TZ_RESTORE:-}" ] || "$ADB" -s "$DEVICE" shell cmd alarm set-timezone "$TZ_RESTORE" > /dev/null 2>&1 || true' EXIT

uuid() {
  cat /proc/sys/kernel/random/uuid 2> /dev/null ||
    printf '%04x%04x-%04x-%04x-%04x-%04x%04x%04x\n' $RANDOM $RANDOM $RANDOM $RANDOM $RANDOM $RANDOM $RANDOM $RANDOM
}
new_email() { echo "t-$(uuid)@example.test"; }
# The string field $1 of the CLI's (pretty) JSON on stdin.
json_field() { sed -n -E "s/^ *\"$1\": *\"([^\"]*)\".*/\1/p" | head -1; }

# Remembers the secrets the CLI at $1 (default CLI_DATA) holds: its key (the
# words and the raw form) and its session token.
remember_cli() {
  local d="${1:-$CLI_DATA}" w r
  [ -f "$d/encryption.key" ] || return 0
  w="$("$VELVET" --data "$d" --json key show --yes-show-key 2> /dev/null | json_field words)" || w=
  r="$("$VELVET" --data "$d" --json key show --yes-show-key --raw 2> /dev/null | json_field raw)" || r=
  secret "$w"
  secret "$r"
  [ ! -f "$d/session.token" ] || secret "$(tr -d '[:space:]' < "$d/session.token")"
}

# A new account on the server at $1 (default SERVER_URL): signed up with
# curl, then the CLI, in a new data dir (CLI_DATA), signed in with a new key.
# Sets EMAIL.
new_account() {
  local server="${1:-$SERVER_URL}"
  new_dir
  CLI_DATA="$NEW_DIR"
  EMAIL="$(new_email)"
  curl -sf -m 30 -X POST "$server/account/api/signup" \
    -H 'content-type: application/json' \
    -d "{\"email\":\"$EMAIL\",\"password\":\"$PASSWORD\",\"device_name\":\"e2e signup\"}" > /dev/null ||
    fail "signup on $server failed (start it with SIGNUP=open and the raised limits, see the header)"
  # No terminal: the prompts read stdin, the password first; the empty key
  # answer makes a new key (the account has no tasks).
  printf '%s\n\n' "$PASSWORD" |
    cli login --server "$server" --email "$EMAIL" > /dev/null 2> "$CLI_DIR/login.err" ||
    { cat "$CLI_DIR/login.err" >&2; fail "velvet login on $server failed"; }
  cli sync > /dev/null
  remember_cli
}

# A setup code from the CLI at CLI_DATA (`velvet pair`): HOST_CODE. The CLI goes
# on in the background, and gets the number to choose once it is in
# $PAIR_DIR/number, or, with "phone", once the phone left it in e2e-number.
PAIR_PIDS=()
host_code() { # [phone]
  local from="${1:-}" dir
  new_dir
  dir="$NEW_DIR"
  PAIR_DIR="$dir"
  { for _ in $(seq 900); do
      [ "$from" != phone ] || adb_ shell run-as "$APP_ID" cat files/e2e-number 2> /dev/null |
        tr -d '\r' | grep -E '^[0-9]+$' > "$dir/number" || true
      [ ! -s "$dir/number" ] || { cat "$dir/number"; break; }
      sleep 1
    done; } | cli --json pair > "$dir/out" 2> "$dir/err" &
  PAIR_PIDS+=("$!")
  for _ in $(seq 60); do
    HOST_CODE="$(sed -n -E 's/.*"code":"([^"]*)".*/\1/p' "$dir/out")"
    [ -z "$HOST_CODE" ] || break
    sleep 0.5
  done
  [ -n "$HOST_CODE" ] || { cat "$dir/err" >&2; fail "velvet pair gave no code"; }
  secret "$HOST_CODE"
}
# A setup code for the phone: PHONE_CODE.
phone_code() {
  adb_ shell run-as "$APP_ID" rm -f files/e2e-number > /dev/null 2>&1 || true
  host_code phone
  PHONE_CODE="$HOST_CODE"
}
# The setup code the phone left in e2e-code: PHONE_LEFT.
code_from_phone() {
  PHONE_LEFT="$(adb_ shell run-as "$APP_ID" cat files/e2e-code | tr -d '\r\n')"
  [ -n "$PHONE_LEFT" ] || fail "the phone left no setup code"
  secret "$PHONE_LEFT"
}
# Signs a new CLI data dir (CLI_DATA) in with the setup code $1, whose device
# gets the number: the phone ("phone"), else the last host_code's CLI.
cli_join() { # <code> [phone]
  local n= pid
  new_dir
  CLI_DATA="$NEW_DIR"
  : > "$CLI_DIR/join.err"
  printf '%s\n' "$1" | cli join - > /dev/null 2> "$CLI_DIR/join.err" &
  pid=$!
  for _ in $(seq 60); do
    n="$(sed -n -E 's/.*Choose ([0-9]+) on.*/\1/p' "$CLI_DIR/join.err")"
    [ -z "$n" ] || break
    sleep 0.5
  done
  [ -n "$n" ] || { cat "$CLI_DIR/join.err" >&2; fail "velvet join showed no number"; }
  if [ "${2:-}" = phone ]; then host_signal NUMBER "$n"; else echo "$n" > "$PAIR_DIR/number"; fi
  wait "$pid" || { cat "$CLI_DIR/join.err" >&2; fail "velvet join failed"; }
  remember_cli
}
# A second, empty CLI replica of the current account, joined with a code
# from CLI_DATA: what the server holds. Sets REPLICA (CLI_DATA stays).
fresh_replica() {
  local keep="$CLI_DATA"
  host_code
  cli_join "$HOST_CODE"
  REPLICA="$CLI_DATA"
  CLI_DATA="$keep"
}
# Hands the running test the file e2e-host-<name> holding $2 (marker.dart
# `hostSignal`); written aside first, so the test never reads half of it.
host_signal() { # <name> [content]
  printf '%s' "${2:-}" |
    adb_ shell run-as "$APP_ID" sh -c "'cat > files/e2e-host-tmp && mv files/e2e-host-tmp files/e2e-host-$1'"
}
# Fails the scenario if the device log holds a secret of this run: an
# account's key (words or raw), a session token the CLI holds, a setup code
# or the password. The match is never printed.
check_logcat() {
  local d log
  # The CLIs' keys now too (a rotation replaced one).
  for d in "$CLI_DIR" ${EXTRA_DIRS[@]+"${EXTRA_DIRS[@]}"}; do remember_cli "$d"; done
  log="$CLI_DIR/logcat.txt"
  adb_ logcat -d > "$log" 2> /dev/null || fail "couldn't read the device log"
  # No empty pattern: it would match every line.
  sed -i '/^$/d' "$SECRETS"
  if grep -F -q -f "$SECRETS" "$log"; then
    rm -f "$log"
    fail "the device log holds a secret of this run (a key, a session token, a setup code or the password)"
  fi
  rm -f "$log"
}

# Start the app from a clean store, and the device log from empty.
"$ADB" -s "$DEVICE" shell pm clear "$APP_ID" > /dev/null 2>&1 || true
"$ADB" -s "$DEVICE" logcat -c > /dev/null 2>&1 || true
for port in 8080 8190; do
  "$ADB" -s "$DEVICE" reverse "tcp:$port" "tcp:$port" > /dev/null
done

# The script's own stderr, for progress lines that must reach the console
# (and the CI test.log) at once even when a test's output goes to a file.
exec 3>&2

# How the phone signs in, for each run_test: PHONE_SIGNIN=code (a new setup
# code from CLI_DATA in VELVET_CODE) or none; with PHONE_EMAIL, VELVET_EMAIL and
# VELVET_PASSWORD too (for a test that signs up or in by itself).
PHONE_SIGNIN=code
PHONE_EMAIL=
EXTRA_DEFINES=()

# 3. Runs one integration test on the device.
run_test() { # <file> <test name>
  echo "== $(date -u +%H:%M:%S) $SCENARIO: flutter test $1 --plain-name '$2'" >&3
  # Markers left by an earlier run (the app is not always uninstalled).
  adb_ shell run-as "$APP_ID" sh -c "'rm -f files/e2e-*'" > /dev/null 2>&1 || true
  local defs=(--dart-define=VELVET_E2E=true --dart-define=SYNC_URL="$PHONE_URL")
  if [ "$PHONE_SIGNIN" = code ]; then
    phone_code
    # base64url: on Windows `flutter` is a batch file, and cmd.exe would
    # split the code's `&`s into commands (support.dart e2eCode decodes it).
    local enc
    enc="$(printf '%s' "$PHONE_CODE" | base64 | tr -d '\n=' | tr '+/' '-_')"
    secret "$enc"
    defs+=(--dart-define=VELVET_CODE="$enc")
  fi
  [ -z "$PHONE_EMAIL" ] ||
    defs+=(--dart-define=VELVET_EMAIL="$PHONE_EMAIL" --dart-define=VELVET_PASSWORD="$PASSWORD")
  (cd "$HERE" && timeout 900 flutter test "integration_test/$1" -d "$DEVICE" \
    "${defs[@]}" ${EXTRA_DEFINES[@]+"${EXTRA_DEFINES[@]}"} --plain-name "$2")
}

# Like run_test, but a PROFILE build driven by `flutter drive` (`flutter test`
# has no --profile). No --plain-name there: the test is picked by VELVET_PERF_ONLY.
# The perf tests run local only: no account.
run_profile() { # <file> (extra --dart-define flags in EXTRA_DEFINES)
  (cd "$HERE" && timeout 1500 flutter drive --profile \
    --driver=test_driver/integration_test.dart \
    --target="integration_test/$1" \
    -d "$DEVICE" \
    --dart-define=SYNC_URL="$PHONE_URL" \
    ${EXTRA_DEFINES[@]+"${EXTRA_DEFINES[@]}"})
}

# Every device call is capped, so a wedged emulator fails the run.
adb_() { timeout 60 "$ADB" -s "$DEVICE" "$@"; }
fail() { echo "FAIL: $1" >&2; exit 1; }
# Kills the `flutter test` runner of a test file (and its dart processes),
# so it cannot clean up (uninstall the app) when the app dies. Matches on the
# command line; a job's pid is not enough on Windows, where the runner is a
# native process outside the shell's tree.
kill_runner() { # <test file>
  if command -v powershell.exe > /dev/null 2>&1; then
    powershell.exe -NoProfile -Command "Get-CimInstance Win32_Process | Where-Object { \$_.CommandLine -match 'flutter_tools' -and \$_.CommandLine -match '$1' } | ForEach-Object { Stop-Process -Id \$_.ProcessId -Force }" > /dev/null 2>&1 || true
  else
    pkill -KILL -f "flutter_tools.*$1" 2> /dev/null || true
  fi
}
# Waits (up to 5 minutes) for a marker from the test (integration_test/marker.dart):
# a line in its log, or the file e2e-<name> it creates in the app's files
# directory. On the CI runner the log line arrived only when the test ended, so
# the file, read over adb, is what the host usually sees first.
wait_marker() { # <log> <marker, E2E-NAME>
  for _ in $(seq 150); do
    grep -q "$2" "$1" && return 0
    adb_ shell run-as "$APP_ID" ls "files/e2e-${2#E2E-}" > /dev/null 2>&1 && return 0
    sleep 2
  done
  cat "$1" >&2; fail "never saw $2"
}
  # flutter installs the app for each run and removes it afterwards, so the
  # notification permission is granted from here once it is installed. It is
  # checked every two seconds for the whole run and granted again only when
  # missing: a grant that lands while the install is still settling can be
  # lost, which left a test waiting on a permission that never came. (Setting
  # the alarm app-op again when it is already allowed is not harmless: exact
  # alarms then went missing.)
  run_granted() {
    ( for _ in $(seq 300); do
        local p a
        p="$(adb_ shell dumpsys package "$APP_ID" 2> /dev/null)" || p=
        grep -q "POST_NOTIFICATIONS: granted=true" <<< "$p" ||
          adb_ shell pm grant "$APP_ID" android.permission.POST_NOTIFICATIONS > /dev/null 2>&1 || true
        a="$(adb_ shell appops get "$APP_ID" SCHEDULE_EXACT_ALARM 2> /dev/null)" || a=
        grep -q "SCHEDULE_EXACT_ALARM: allow" <<< "$a" ||
          adb_ shell appops set "$APP_ID" SCHEDULE_EXACT_ALARM allow > /dev/null 2>&1 || true
        sleep 2
      done ) &
    local g=$!
    run_test "$@"
    kill "$g" 2> /dev/null || true
  }
  # Titles of the notifications APP_ID has in the shade right now.
  shade() {
    adb_ shell dumpsys notification --noredact |
      awk -v pkg="pkg=$APP_ID " '/NotificationRecord/ { p = index($0, pkg) > 0 } p && /android\.title=/ { print }'
  }
  # Matching on captured output: `grep -q` closing a pipe early would fail
  # the pipeline under pipefail.
  in_shade() { local t; t="$(shade)"; grep -q "$1" <<< "$t"; }
  in_ui() { local t; t="$(ui)"; grep -q "$1" <<< "$t"; }
  # uiautomator now and then has no root node (an animation is running).
  # A system "isn't responding" dialog (CI's emulator: the launcher, at any
  # time in the first minutes) covers the screen until it is answered, so
  # "Wait" is tapped and the screen read again.
  ui() {
    local t b
    for _ in 1 2 3 4 5; do
      if adb_ shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1; then
        t="$(adb_ exec-out cat /sdcard/ui.xml)"
        b="$(grep -o 'resource-id="android:id/aerr_wait"[^>]*bounds="[^"]*"' <<< "$t" | head -1 |
          sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]"/\1 \2 \3 \4/')"
        if [ -n "$b" ]; then
          set -- $b
          adb_ shell input tap $(( ($1 + $3) / 2 )) $(( ($2 + $4) / 2 ))
          sleep 1
          continue
        fi
        printf '%s\n' "$t"
        return 0
      fi
      sleep 1
    done
    return 1
  }
  # Taps the centre of the first node whose attribute $1 equals $2.
  tap_node() {
    local b
    b="$(ui | grep -o "$1=\"$2\"[^>]*bounds=\"[^\"]*\"" | head -1 |
      sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]"/\1 \2 \3 \4/')"
    [ -n "$b" ] || return 1
    set -- $b
    adb_ shell input tap $(( ($1 + $3) / 2 )) $(( ($2 + $4) / 2 ))
  }
  # Opens the shade with the app's notification group expanded.
  open_shade() {
    adb_ shell cmd statusbar expand-notifications
    sleep 3
    tap_node resource-id android:id/expand_button || true
    sleep 2
  }


# Starts a second server (8190, so the one on 8080 stays up) on the data dir
# S2_WIN, open to signups like the host's, with the extra settings in S2_ENV
# (NAME=value words); fails at once when it never answers.
S2_ENV=()
S2_DIR=
start_server2() {
  velvet_server
  if [ -z "$S2_DIR" ]; then
    S2_DIR="$(mktemp -d)"; EXTRA_DIRS+=("$S2_DIR")
    S2_WIN="$(cygpath -m "$S2_DIR" 2>/dev/null || echo "$S2_DIR")"
  fi
  env LISTEN=127.0.0.1:8190 DATA_DIR="$S2_WIN" WEB_URL=http://web.test SIGNUP=open \
    RATE_SIGNUP_PER_HOUR=100000 RATE_LOGIN_PER_MIN=100000 \
    RATE_LOGIN_IP_PER_MIN=100000 RATE_PAIR_PER_MIN=100000 \
    ${S2_ENV[@]+"${S2_ENV[@]}"} \
    "$PS" >> "$S2_DIR/server.log" 2>&1 &
  SERVER2_PID=$!
  for _ in $(seq 30); do
    curl -s -m 2 http://127.0.0.1:8190/ | grep -q '^Velvet server v' && return 0
    sleep 1
  done
  cat "$S2_DIR/server.log" >&2
  fail "the second server (8190) never answered"
}
stop_server2() {
  kill "$SERVER2_PID" 2> /dev/null || true
  wait "$SERVER2_PID" 2> /dev/null || true
  SERVER2_PID=
  for _ in $(seq 20); do curl -s -m 1 http://127.0.0.1:8190/ > /dev/null || return 0; sleep 1; done
  fail "the second server did not stop"
}

# ---- instant_sync: a local ntfy as the phone's UnifiedPush distributor ----
# The pinned ntfy server (tag and digest) and ntfy Android app (the F-Droid
# build: no Google services). The APK is downloaded once into tool/.cache
# (git-ignored; never committed) and checked against its SHA-256 on every run.
NTFY_IMAGE='binwiederhier/ntfy:v2.38.4@sha256:921f9adcb8687d2e72904519b572f7dafdcba51fc37984d0df5466c88ec15559'
NTFY_NAME=velvet-e2e-ntfy
NTFY_PORT=2586
NTFY_PKG=io.heckel.ntfy
NTFY_APK_VERSION=1.25.2
NTFY_APK_SHA256=8a1075c0963caa1e0dc404996531bc641cb2b982f92a4bc692d4999f9eb53f39
NTFY_APK_URL="https://github.com/binwiederhier/ntfy-android/releases/download/v$NTFY_APK_VERSION/ntfy-$NTFY_APK_VERSION-fdroid-release.apk"
# Docker on the host, or inside WSL on a Windows machine without it.
docker_() {
  if [ -z "${DOCKER_MODE:-}" ]; then
    if command -v docker > /dev/null 2>&1 && timeout 30 docker info > /dev/null 2>&1; then
      DOCKER_MODE=native
    elif command -v wsl > /dev/null 2>&1 && timeout 60 wsl -e docker info > /dev/null 2>&1; then
      DOCKER_MODE=wsl
    else
      fail "no docker (nor docker in WSL) for the ntfy server"
    fi
  fi
  if [ "$DOCKER_MODE" = wsl ]; then wsl -e docker "$@"; else docker "$@"; fi
}
NTFY_STARTED=
NTFY_KEEP=
instant_sync_cleanup() {
  [ -z "$NTFY_STARTED" ] || docker_ rm -f "$NTFY_NAME" > /dev/null 2>&1 || true
  [ -z "$NTFY_KEEP" ] || kill "$NTFY_KEEP" > /dev/null 2>&1 || true
  [ -z "$NTFY_STARTED" ] || "$ADB" -s "$DEVICE" reverse --remove "tcp:$NTFY_PORT" > /dev/null 2>&1 || true
  return 0
}
# Starts the ntfy server on the host's 127.0.0.1:$NTFY_PORT, and lets the
# phone reach it at its own 127.0.0.1:$NTFY_PORT (adb reverse). The phone and
# velvet-server then see one address, so the push endpoint the phone registers
# (http://127.0.0.1:2586/up...) is also one the host's velvet-server can post
# to (a 10.0.2.2 address would work from the phone only).
ntfy_start() {
  docker_ info > /dev/null 2>&1 # settles DOCKER_MODE
  local cfg="$HERE/tool/ntfy/server.yml"
  if [ "$DOCKER_MODE" = wsl ]; then
    cfg="$(wsl wslpath -a "$(cygpath -m "$cfg")" | tr -d '\r')"
    # The WSL VM stops soon after its last process: keep one running.
    wsl -e sleep 3600 > /dev/null 2>&1 &
    NTFY_KEEP=$!
  fi
  docker_ rm -f "$NTFY_NAME" > /dev/null 2>&1 || true
  NTFY_STARTED=1
  docker_ run -d --name "$NTFY_NAME" -p "127.0.0.1:$NTFY_PORT:80" \
    -v "$cfg:/etc/ntfy/server.yml:ro" "$NTFY_IMAGE" serve > /dev/null ||
    fail "couldn't start the ntfy server"
  local health=
  for _ in $(seq 30); do
    health="$(curl -s -m 2 "http://127.0.0.1:$NTFY_PORT/v1/health")" || health=
    [[ "$health" == *'"healthy":true'* ]] && break
    sleep 1
  done
  [[ "$health" == *'"healthy":true'* ]] ||
    { docker_ logs "$NTFY_NAME" >&2 || true; fail "the ntfy server never became healthy"; }
  adb_ reverse "tcp:$NTFY_PORT" "tcp:$NTFY_PORT" > /dev/null
}
# The ntfy app's APK in the cache, checked against NTFY_APK_SHA256.
ntfy_apk() {
  NTFY_APK="$HERE/tool/.cache/ntfy-$NTFY_APK_VERSION-fdroid-release.apk"
  mkdir -p "$HERE/tool/.cache"
  local got=
  [ ! -f "$NTFY_APK" ] || got="$(sha256sum "$NTFY_APK" | cut -d' ' -f1)"
  if [ "$got" != "$NTFY_APK_SHA256" ]; then
    curl -fsSL -m 300 -o "$NTFY_APK" "$NTFY_APK_URL" || fail "couldn't download the ntfy app"
    got="$(sha256sum "$NTFY_APK" | cut -d' ' -f1)"
    [ "$got" = "$NTFY_APK_SHA256" ] || { rm -f "$NTFY_APK"; fail "the ntfy app's SHA-256 is not the pinned one"; }
  fi
  NTFY_APK="$(cygpath -m "$NTFY_APK" 2> /dev/null || echo "$NTFY_APK")"
}
# Waits (about 40 s) until the screen has a node whose attribute $1 is $2,
# then taps it (ui answers an "isn't responding" dialog on the way). On
# failure the screen's labels go to stderr.
tap_when() { # <attribute> <value>
  for _ in $(seq 20); do
    tap_node "$1" "$2" && return 0
    sleep 2
  done
  echo "the screen:" >&2
  ui | grep -o -E '(text|content-desc|resource-id)="[^"]+"' >&2 || true
  fail "nothing with $1=\"$2\" on the screen"
}
# Installs the ntfy app on the phone with its default server set to the local
# ntfy, and the notification permission. The app has no intent for the server,
# so this writes the file its Settings screen writes (checked for
# NTFY_APK_VERSION: Repository.kt, MainPreferences and DefaultBaseURL), before
# the app first runs.
ntfy_phone() {
  ntfy_apk
  adb_ uninstall "$NTFY_PKG" > /dev/null 2>&1 || true
  adb_ install -r "$NTFY_APK" > /dev/null
  adb_ shell pm grant "$NTFY_PKG" android.permission.POST_NOTIFICATIONS > /dev/null
  local url="http://127.0.0.1:$NTFY_PORT" data="/data/data/$NTFY_PKG"
  printf '%s\n' "<?xml version='1.0' encoding='utf-8' standalone='yes' ?>" \
    "<map><string name=\"DefaultBaseURL\">$url</string></map>" |
    adb_ shell "su 0 sh -c 'set -e; cd $data; mkdir -p shared_prefs; cat > shared_prefs/MainPreferences.xml; \
      chown -R \$(stat -c %u:%g .) shared_prefs; chmod 771 shared_prefs; chmod 660 shared_prefs/MainPreferences.xml; \
      restorecon -R shared_prefs 2> /dev/null'" > /dev/null || fail "couldn't write the ntfy app's preferences"
  adb_ shell am start -W -n "$NTFY_PKG/.ui.MainActivity" > /dev/null
  # The app rewrites the file as it starts, so wait for it. Read whole before
  # the check: under pipefail, a `grep -q` that stops reading early fails the
  # command before it.
  local prefs= kept=
  for _ in $(seq 10); do
    prefs="$(adb_ shell "su 0 cat $data/shared_prefs/MainPreferences.xml")" || prefs=
    [[ "$prefs" == *"$url"* ]] && { kept=1; break; }
    sleep 1
  done
  [ -n "$kept" ] || { echo "the ntfy app's preferences: $prefs" >&2; fail "the ntfy app did not keep its default server"; }
  adb_ shell input keyevent HOME
}

# Starts ntfy's foreground subscriber service by opening the ntfy app: on
# Android 12+ a registration that arrives while ntfy is in the background
# does not start it, and without it nothing receives the pushes.
ntfy_service_up() {
  local s=
  # A fresh start: only its first screen starts the service.
  adb_ shell am force-stop "$NTFY_PKG"
  adb_ shell am start -n "$NTFY_PKG/.ui.MainActivity" > /dev/null
  for _ in $(seq 20); do
    s="$(adb_ shell dumpsys activity services "$NTFY_PKG")"
    grep -q 'isForeground=true' <<< "$s" && return 0
    sleep 1
  done
  fail "the ntfy app's subscriber service never started"
}
# Starts the app, signed in with a new setup code handed over in a file
# (through stdin: no process list shows it), and waits for Home.
phone_signin_file() {
  phone_code
  printf '%s' "$PHONE_CODE" |
    adb_ shell run-as "$APP_ID" sh -c "'mkdir -p files && cat > files/e2e-setup-code'"
  adb_ shell am start -n "$APP_ID/$ACTIVITY" > /dev/null
  for _ in $(seq 30); do
    in_ui 'content-desc="Create new task"' && return 0
    sleep 2
  done
  adb_ logcat -d | grep -E 'flutter.*e2e sign-in' >&2 || echo "no e2e sign-in in the log: is the app built with VELVET_E2E_SIGNIN=true?" >&2
  fail "the phone never reached Home after the setup code"
}
# True when the device log (since the last `logcat -c`) matches the regex $1.
log_has() {
  local t
  t="$(adb_ logcat -d 2> /dev/null)" || return 1
  grep -qE -- "$1" <<< "$t"
}
# Waits for the text $1 in the device log until the epoch second $2.
wait_log() { # <text> <deadline>
  while :; do
    log_has "$1" && return 0
    [ "$(date +%s)" -lt "$2" ] || return 1
    sleep 1
  done
}
# Waits for the text $1 on the phone's screen until the epoch second $2.
wait_ui() { # <text> <deadline>
  while :; do
    in_ui "$1" && return 0
    [ "$(date +%s)" -lt "$2" ] || return 1
    sleep 1
  done
}
# The app's process is gone, as when it is swiped away from the recents.
swipe_away() {
  local p
  adb_ shell input keyevent HOME
  sleep 1
  p="$(adb_ shell pidof "$APP_ID" | tr -d '\r')"
  [ -z "$p" ] || adb_ shell run-as "$APP_ID" kill -9 $p > /dev/null 2>&1 || true
  sleep 2
  adb_ shell pidof "$APP_ID" > /dev/null && fail "the app's process survived the kill"
  return 0
}

# Fails when the app's side of the device log holds a push endpoint (a
# capability URL: it must never be logged). The ntfy app's own lines are its
# business, not the app's.
no_endpoint_logged() {
  local t
  t="$(adb_ logcat -d 2> /dev/null)" || fail "couldn't read the device log"
  if grep -E '(flutter|UnifiedPush)' <<< "$t" | grep -qE "127\.0\.0\.1:$NTFY_PORT|/up[A-Za-z0-9]{6,}"; then
    fail "the app's log lines hold a push endpoint"
  fi
}

# The account the scenario starts with (the CLI's), for those that use one.
case "$SCENARIO" in
  sync | perf | reminders_shade | persists_across_force_stop | tz_change_replans | offline_then_online | instant_sync) ;;
  *) new_account ;;
esac

case "$SCENARIO" in
  smoke)
    # 2. The CLI adds a task and syncs.
    cli add "From CLI" > /dev/null
    cli sync > /dev/null
    run_test smoke_test.dart opens_adds_syncs
    # 4. The phone's task reached the server.
    cli sync > /dev/null
    grep -q "From phone" <<< "$(cli show)" || { echo "FAIL: 'From phone' not synced to the CLI" >&2; exit 1; }
    echo "smoke: ok"
    ;;
  reminders | reminders_shade)
    fail() { echo "FAIL: $1" >&2; exit 1; }

    if [ "$SCENARIO" = reminders_shade ]; then
    # ---- `reminders_shade`: an OPTIONAL MANUAL tool, not part of any check
    # (the on-device tests in integration_test/reminders_test.dart cover the
    # same ground deterministically). It drives the notification shade through uiautomator,
    # so it is sensitive to a slow emulator): the real app, seeded with three tasks due 60 s after start,
    # notifications and exact alarms allowed (the in-app prompts are covered
    # by widget tests).
    (cd "$HERE" && flutter build apk --debug --target-platform android-x64 \
      --dart-define=VELVET_SEED=true --dart-define=VELVET_SEED_SOON=60 > /dev/null)
    APK="$HERE/build/app/outputs/flutter-apk/app-debug.apk"
    # The emulator is short of storage: replace, don't overwrite.
    adb_ uninstall "$APP_ID" > /dev/null 2>&1 || true
    adb_ install -r "$(cygpath -m "$APK" 2>/dev/null || echo "$APK")" > /dev/null
    adb_ shell pm clear "$APP_ID" > /dev/null
    adb_ shell pm grant "$APP_ID" android.permission.POST_NOTIFICATIONS
    adb_ shell appops set "$APP_ID" SCHEDULE_EXACT_ALARM allow
    adb_ shell am start -n "$APP_ID/$ACTIVITY" > /dev/null
    sleep 20
    adb_ shell input keyevent HOME

    # A timed reminder fires with the app in the background.
    for _ in $(seq 60); do in_shade "Soon tap" && break; sleep 2; done
    in_shade "Soon tap" || fail "no 'Soon tap' notification in the shade"
    echo "reminders: timed_reminder_notifies_in_background ok"

    # Tapping a notification opens that task.
    opened=
    for _ in 1 2 3; do
      open_shade
      tap_node text "Soon tap" || fail "'Soon tap' not found in the shade"
      sleep 3
      if in_ui 'text="Soon tap"' && in_ui 'content-desc="Add subtasks"'; then opened=1; break; fi
      adb_ shell input keyevent HOME
      sleep 1
    done
    [ -n "$opened" ] || fail "tapping the notification did not open the task"
    echo "reminders: tap_opens_task ok"

    # "Mark completed" with the app's process gone (the background handler).
    adb_ shell input keyevent HOME
    sleep 1
    PID="$(adb_ shell pidof "$APP_ID" | tr -d '\r\n')"
    [ -z "$PID" ] || adb_ shell run-as "$APP_ID" kill -9 $PID > /dev/null 2>&1 || true
    sleep 2
    open_shade
    # Expand the "Soon done" row, then its action.
    tap_node text "Soon done" || fail "'Soon done' not found in the shade"
    sleep 1.5
    tap_node text "Mark completed" || fail "no 'Mark completed' action"
    sleep 6
    if in_shade "Soon done"; then fail "'Soon done' is still in the shade"; fi
    adb_ shell cmd statusbar collapse
    adb_ shell am start -n "$APP_ID/$ACTIVITY" > /dev/null
    sleep 8
    in_ui 'content-desc="Completed (2)"' || fail "'Soon done' was not completed"
    echo "reminders: mark_completed ok"

    exit 0
    fi
    # ---- `reminders`: the on-device tests; those that sync sign in to the
    # CLI's account with a setup code. (flutter
    # test removes the app when it ends, so this comes last.)
    # Not 00:00: a task due at midnight counts as one without a time.
    stamp() { date -d "$1" +%Y-%m-%dT%H:%M | sed s/T00:00/T00:01/; }
    cli add "E2E late" --date "$(stamp '10 minutes ago')" > /dev/null
    SHOWN="$(cli add "E2E elsewhere shown" --date "$(stamp '1 minute ago')")"
    ELSEWHERE="$(cli add "E2E elsewhere" --date "$(stamp '30 minutes')")"
    cli sync > /dev/null
    # The first three need no account: no setup code.
    PHONE_SIGNIN=none
    run_granted reminders_test.dart timed_reminder_notifies_in_background
    echo "reminders: timed_reminder_notifies_in_background ok"
    run_granted reminders_test.dart tap_opens_task
    echo "reminders: tap_opens_task ok"
    run_granted reminders_test.dart missed_repeat_reminds
    echo "reminders: missed_repeat_reminds ok"
    PHONE_SIGNIN=code
    # A task that came late through a sync fires at once, marked late.
    run_granted reminders_test.dart late_after_sync
    echo "reminders: late_after_sync ok"
    # Completed elsewhere: armed, then cancelled after the next sync. The test
    # prints a marker once armed; only then does the CLI complete the task.
    LOG="$CLI_DIR/elsewhere.log"
    run_granted reminders_test.dart complete_elsewhere_cancels > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-ARMED
    cli done "$ELSEWHERE" > /dev/null
    cli done "$SHOWN" > /dev/null
    cli sync > /dev/null
    wait "$TEST" || { cat "$LOG" >&2; fail "complete_elsewhere_cancels"; }
    echo "reminders: complete_elsewhere_cancels ok"
    echo "reminders: ok"
    ;;
  worker_syncs | worker_foreground | worker_tap | action_complete | worker_unreachable)
    # The background sync and the notification action, on the device.
    # Not 00:00: a task due at midnight counts as one without a time.
    stamp() { date -d "$1" +%Y-%m-%dT%H:%M | sed s/T00:00/T00:01/; }
    case "$SCENARIO" in
      worker_syncs)
        cli add "Worker task" > /dev/null
        cli add "Worker late" --date "$(stamp '10 minutes ago')" > /dev/null
        cli sync > /dev/null
        run_granted background_test.dart worker_syncs_and_replans
        ;;
      worker_foreground)
        cli add "Worker task" > /dev/null
        cli sync > /dev/null
        run_granted background_test.dart worker_while_foreground_shares_engine
        ;;
      worker_tap)
        # After a worker run with the app open, tapping the notification in
        # the shade still opens the task (the foreground tap callback was not
        # replaced). Needs a responsive emulator: it drives the shade.
        cli add "Worker task" > /dev/null
        cli add "Worker late" --date "$(stamp '10 minutes ago')" > /dev/null
        cli sync > /dev/null
        LOG="$CLI_DIR/tap.log"
        run_granted background_test.dart tap_after_worker_opens_task > "$LOG" 2>&1 &
        TEST=$!
        wait_marker "$LOG" E2E-TAP-NOW
        for _ in 1 2 3; do
          open_shade
          tap_node text "Late: Worker late" || true
          sleep 4
          kill -0 "$TEST" 2> /dev/null || break
        done
        wait "$TEST" || { cat "$LOG" >&2; fail "tap_after_worker_opens_task"; }
        ;;
      action_complete)
        cli add "Action task" > /dev/null
        cli sync > /dev/null
        run_granted background_test.dart action_mark_completed_completes_and_syncs
        # The completion reached the server.
        cli sync > /dev/null
        grep -q "Action task" <<< "$(cli show | sed -n '/^Completed/,$p')" ||
          fail "'Action task' was not completed on the server"
        ;;
      worker_unreachable)
        # The test signs in, then points the server setting at a closed port
        # (the discard port) on the host.
        run_granted background_test.dart unreachable_worker_is_silent
        ;;
    esac
    echo "$SCENARIO: ok"
    ;;
  create_join_local_modes)
    # create: the phone signs up a new account by itself and leaves a setup
    # code (e2e-code); the host's CLI joins with it and finds the task.
    PHONE_SIGNIN=none
    PHONE_EMAIL="$(new_email)"
    LOG="$CLI_DIR/create.log"
    run_test sync_test.dart "create_join_local_modes: create" > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-CODE-READY
    code_from_phone
    cli_join "$PHONE_LEFT" phone
    host_signal JOINED
    wait "$TEST" || { cat "$LOG" >&2; fail "create_join_local_modes: create"; }
    grep -q "Phone local" <<< "$(cli show)" || fail "create: 'Phone local' not on the server"
    echo "create_join_local_modes: create ok"
    PHONE_EMAIL=
    # The others: each against its own account, seeded by the CLI beforehand.
    for mode in merge keep_remote local; do
      new_account
      cli add "CLI one" > /dev/null
      cli add "CLI two" > /dev/null
      cli sync > /dev/null
      PHONE_SIGNIN=code
      [ "$mode" != local ] || PHONE_SIGNIN=none
      run_test sync_test.dart "create_join_local_modes: $mode"
      fresh_replica
      out="$("$VELVET" --data "$REPLICA" show)"
      case "$mode" in
        merge)
          for t in "CLI one" "CLI two" "Phone local"; do
            grep -q "$t" <<< "$out" || fail "merge: '$t' missing on the server"
          done ;;
        keep_remote)
          grep -q "CLI one" <<< "$out" && grep -q "CLI two" <<< "$out" ||
            fail "keep_remote: the server's tasks changed"
          ! grep -q "Phone local" <<< "$out" || fail "keep_remote: the phone's task was uploaded" ;;
        local)
          ! grep -q "Phone only" <<< "$out" || fail "local mode uploaded a task" ;;
      esac
      echo "create_join_local_modes: $mode ok"
    done
    echo "create_join_local_modes: ok"
    ;;
  both_directions_with_cli)
    cli add "CLI A" > /dev/null
    cli sync > /dev/null
    LOG="$CLI_DIR/both.log"
    run_test sync_test.dart both_directions_with_cli > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-PHONE-PUSHED
    cli sync > /dev/null
    grep -q "Phone B" <<< "$(cli show)" || fail "'Phone B' did not reach the CLI"
    cli add "CLI C" > /dev/null
    cli done "$(cli show | awk '/CLI A/ { print $1 }')" >&2
    cli sync >&2
    wait "$TEST" || {
      cat "$LOG" >&2
      echo "--- the CLI's view after its last sync:" >&2
      cli show >&2
      fail "both_directions_with_cli"
    }
    echo "both_directions_with_cli: ok"
    ;;
  completed_repeating_one_successor)
    stamp() { date -d "$1" +%Y-%m-%d; }
    ID="$(cli add "Repeater" --date "$(stamp '2 days ago')" --repeat FREQ=DAILY)"
    cli sync > /dev/null
    # Offline: no sync after this.
    cli done "$ID" > /dev/null
    LOG="$CLI_DIR/repeat.log"
    run_test sync_test.dart completed_repeating_one_successor > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-PHONE-COMPLETED
    cli sync > /dev/null
    # The successor is tomorrow's, so `show` hides it: count the open
    # (`iterative`) records.
    OPEN="$(cli export --taskwarrior | grep '"description":"Repeater"' | grep -c '"status":"iterative"' || true)"
    [ "$OPEN" = 1 ] || { cli export --taskwarrior >&2; fail "expected one open Repeater, got $OPEN"; }
    wait "$TEST" || { cat "$LOG" >&2; fail "completed_repeating_one_successor"; }
    echo "completed_repeating_one_successor: ok"
    ;;
  persists_across_force_stop)
    # The test adds a task and waits; the host kills the test runner first (so
    # it cannot uninstall the app on its way out) and then the app. The second
    # run finds the same build installed and asserts the task is there.
    PHONE_SIGNIN=none
    LOG="$CLI_DIR/persist.log"
    run_test sync_test.dart "persists_across_force_stop: add" > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-PERSIST-ADDED
    kill_runner sync_test.dart
    kill "$TEST" 2> /dev/null || true
    # Let the runner be gone before the app dies, or it would clean up.
    sleep 3
    adb_ shell am force-stop "$APP_ID"
    sleep 2
    adb_ shell pidof "$APP_ID" > /dev/null && fail "the app survived force-stop"
    # The same build is reinstalled over the old one; free cache space so a
    # short-of-storage device does not fall back to uninstalling first.
    adb_ shell pm trim-caches 1G > /dev/null 2>&1 || true
    run_test sync_test.dart "persists_across_force_stop: check" ||
      fail "the task did not survive force-stop"
    echo "persists_across_force_stop: ok"
    ;;
  offline_then_online)
    # The host runs its own server (8190) so the one on 8080 stays up.
    start_server2
    SERVER_URL=http://127.0.0.1:8190
    PHONE_URL=http://127.0.0.1:8190
    new_account "$SERVER_URL"
    cli add "Offline base" > /dev/null
    cli sync > /dev/null
    LOG="$CLI_DIR/offline.log"
    run_granted sync_test.dart "offline_then_online_syncs_pending_edits: offline" > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-ONLINE
    stop_server2
    wait_marker "$LOG" E2E-EDITED-OFFLINE
    start_server2
    wait "$TEST" || { cat "$LOG" >&2; fail "offline_then_online"; }
    grep -q E2E-SYNCED-ONLINE "$LOG" || fail "the app never synced after the server returned"
    cli sync > /dev/null
    grep -q "Offline edit" <<< "$(cli show)" || fail "'Offline edit' did not reach the CLI"
    echo "offline_then_online: ok"
    ;;
  server_upload_and_switch)
    # A second, empty server (8190); 8080 stays up. The phone signs in to the
    # CLI's account on 8080 ("CLI base"), adds "Phone A", signs out, signs up
    # on 8190 with a new account (PHONE_EMAIL) and uploads its tasks there,
    # then leaves a setup code for it. The host's CLI joins with it, finds
    # both tasks and adds "CLI on new", which must reach the phone.
    start_server2
    cli add "CLI base" > /dev/null
    cli sync > /dev/null
    PHONE_EMAIL="$(new_email)"
    LOG="$CLI_DIR/server.log"
    EXTRA_DEFINES=(--dart-define=SERVER2=http://127.0.0.1:8190)
    run_test sync_test.dart server_upload_and_switch > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-PHONE-UPLOADED
    code_from_phone
    cli_join "$PHONE_LEFT" phone
    grep -q "Phone A" <<< "$(cli show)" || { cli show >&2; fail "'Phone A' is not on the new server"; }
    grep -q "CLI base" <<< "$(cli show)" || { cli show >&2; fail "'CLI base' is not on the new server"; }
    cli add "CLI on new" > /dev/null
    cli sync > /dev/null
    wait "$TEST" || { cat "$LOG" >&2; fail "server_upload_and_switch"; }
    echo "server_upload_and_switch: ok"
    ;;
  signin_codes_and_signout)
    # The phone signs in with a code and adds "Phone signed"; the CLI sees
    # it, then revokes the phone's session; the phone reads signed out at
    # its next sync and signs in again with the password only (PHONE_EMAIL).
    # A second sign-up there stops at its words step, where the host kills
    # the app; the next run finds the first account, not a new one.
    PHONE_EMAIL="$EMAIL"
    LOG="$CLI_DIR/signout.log"
    run_test sync_test.dart "signin_codes_and_signout: sign in" > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-PHONE-ADDED
    cli sync > /dev/null
    grep -q "Phone signed" <<< "$(cli show)" || fail "'Phone signed' did not reach the CLI"
    # The phone's session: its device name (support.dart e2eDeviceName).
    PHONE_ID="$(cli --json devices | awk '
      /^  \{/ { id = ""; name = "" }
      /"id":/ { id = $0; gsub(/[^0-9]/, "", id) }
      /"name":/ { name = $0 }
      /^  \}/ { if (name ~ /^ *"name": "Velvet e2e phone",?$/) print id }')"
    [ "$(grep -c . <<< "$PHONE_ID")" = 1 ] ||
      { cli devices >&2; fail "expected one session of the phone in velvet devices"; }
    cli devices revoke "$PHONE_ID" > /dev/null
    host_signal REVOKED
    wait_marker "$LOG" E2E-AT-WORDS
    # As persists_across_force_stop: the runner first, so it can't uninstall.
    kill_runner sync_test.dart
    kill "$TEST" 2> /dev/null || true
    sleep 3
    adb_ shell am force-stop "$APP_ID"
    sleep 2
    adb_ shell pidof "$APP_ID" > /dev/null && fail "the app survived force-stop"
    adb_ shell pm trim-caches 1G > /dev/null 2>&1 || true
    grep -q "E2E-TEST end" "$LOG" && { cat "$LOG" >&2; fail "the first run ended before the kill"; }
    PHONE_SIGNIN=none
    run_test sync_test.dart "signin_codes_and_signout: after kill" ||
      fail "the phone holds the half-made account"
    echo "signin_codes_and_signout: ok"
    ;;
  instant_sync)
    S2_ENV=(ALLOW_HTTP_ENDPOINTS=true ENDPOINT_HOSTS=127.0.0.1 LOG_LEVEL=debug)
    start_server2
    SERVER_URL=http://127.0.0.1:8190
    PHONE_URL=http://127.0.0.1:8190
    new_account "$SERVER_URL"
    ntfy_start
    ntfy_phone
    echo "instant_sync: ntfy app set up"
    APK="${VELVET_APK:-}"
    if [ -z "$APK" ]; then
      (cd "$HERE" && flutter build apk --debug --target-platform android-x64 --dart-define=VELVET_E2E_SIGNIN=true > /dev/null)
      APK="$HERE/build/app/outputs/flutter-apk/app-debug.apk"
    fi
    APK="$(cygpath -m "$APK" 2>/dev/null || echo "$APK")"
    adb_ uninstall "$APP_ID" > /dev/null 2>&1 || true
    adb_ install -r "$APK" > /dev/null
    adb_ shell pm grant "$APP_ID" android.permission.POST_NOTIFICATIONS
    phone_signin_file
    echo "instant_sync: signed in"
    # Settings shows what the registration came to.
    tap_when content-desc Settings
    for _ in $(seq 15); do in_ui 'On, through ntfy' && break; sleep 2; done
    in_ui 'content-desc="Instant sync' || fail "no Instant sync row in Settings"
    in_ui 'On, through ntfy' || fail "the Instant sync row does not say 'On, through ntfy'"
    echo "instant_sync: row ok"
    ntfy_service_up

    # 1. The app's process is gone: the push starts its background engine,
    # which syncs.
    swipe_away
    adb_ logcat -c
    T0="$(date +%s)"
    cli add "Pushed while dead" > /dev/null
    cli sync > /dev/null
    wait_log "push: message \(background entry\)" $((T0 + 10)) ||
      fail "no push reached the app's background entry within 10 s"
    wait_log "background sync: idle \(changed\)" $((T0 + 10)) ||
      fail "the background entry did not sync the CLI's task within 10 s"
    log_has "push: decrypted" || fail "the push did not arrive decrypted"
    echo "instant_sync: background entry ok ($(($(date +%s) - T0)) s)"
    no_endpoint_logged
    ntfy_service_up

    # 1b. The app is opened and closed with BACK: its engine is gone but the
    # process stays, with a plugin instance that no Dart listens to (the same
    # as after a WorkManager run). The push must still reach a background
    # engine.
    adb_ shell am start -n "$APP_ID/$ACTIVITY" > /dev/null
    for _ in $(seq 30); do in_ui 'content-desc="Create new task"' && break; sleep 2; done
    sleep 5
    adb_ shell input keyevent BACK
    sleep 4
    adb_ shell pidof "$APP_ID" > /dev/null || fail "the process did not survive closing the app"
    in_ui 'content-desc="Create new task"' && fail "the app is still on screen after BACK"
    adb_ logcat -c
    T0="$(date +%s)"
    cli add "Pushed after close" > /dev/null
    cli sync > /dev/null
    wait_log "push: message \(background entry\)" $((T0 + 10)) ||
      fail "no push reached a background engine after the app was closed (10 s)"
    wait_log 'background sync: idle \(changed\)' $((T0 + 10)) ||
      fail "the background engine did not sync after the app was closed (10 s)"
    echo "instant_sync: closed app ok ($(($(date +%s) - T0)) s)"
    no_endpoint_logged
    ntfy_service_up

    # 1c. Once more: the cycle must not pile up background engines (the old
    # one is destroyed when a new one starts; the service logs how many are
    # alive, and one engine is the right answer).
    adb_ shell am start -n "$APP_ID/$ACTIVITY" > /dev/null
    for _ in $(seq 30); do in_ui 'content-desc="Create new task"' && break; sleep 2; done
    sleep 5
    adb_ shell input keyevent BACK
    sleep 4
    adb_ logcat -c
    T0="$(date +%s)"
    cli add "Pushed after close again" > /dev/null
    cli sync > /dev/null
    wait_log "push: message \(background entry\)" $((T0 + 10)) ||
      fail "no push reached a background engine after the second close (10 s)"
    wait_log "background engines alive: 1" $((T0 + 10)) ||
      fail "the old background engine was not replaced"
    log_has "background engines alive: [2-9]" && fail "background engines piled up"
    echo "instant_sync: one background engine ok"
    no_endpoint_logged
    ntfy_service_up

    # 2. The app is opened (the process may still be the one the push
    # started) and a push arrives with it on screen: the list refreshes.
    adb_ shell am start -n "$APP_ID/$ACTIVITY" > /dev/null
    for _ in $(seq 30); do in_ui 'content-desc="Create new task"' && break; sleep 2; done
    in_ui 'Pushed while dead' || fail "'Pushed while dead' is not on screen after the app opened"
    sleep 8
    adb_ logcat -c
    T0="$(date +%s)"
    cli add "Pushed while open" > /dev/null
    cli sync > /dev/null
    wait_ui 'Pushed while open' $((T0 + 10)) ||
      fail "'Pushed while open' did not reach the open app within 10 s"
    echo "instant_sync: open app ok ($(($(date +%s) - T0)) s)"
    # Which isolate took it (the app's, or the background entry's engine that
    # may still be alive in the same process): for the record.
    for m in 'push: message \(foreground\)' 'push: message \(background entry\)'; do
      if log_has "$m"; then echo "instant_sync: open app: got ${m//\\/}"; fi
    done
    no_endpoint_logged

    # 3. The app is sent home (its process stays): the push syncs it there.
    adb_ shell input keyevent HOME
    sleep 3
    adb_ logcat -c
    T0="$(date +%s)"
    cli add "Pushed in background" > /dev/null
    cli sync > /dev/null
    # The sync must have brought the task: a sync that changed something.
    wait_log 'sync: changed|background sync: idle \(changed\)' $((T0 + 10)) ||
      fail "the backgrounded app did not sync the CLI's task within 10 s"
    echo "instant_sync: backgrounded ok ($(($(date +%s) - T0)) s)"
    for m in 'push: message \(background\)' 'push: message \(background entry\)'; do
      if log_has "$m"; then echo "instant_sync: backgrounded: got ${m//\\/}"; fi
    done
    no_endpoint_logged

    # 4. The CLI revokes the phone's session; the server tells the phone to
    # sync first, and the phone reads signed out.
    PHONE_ID="$(cli --json devices | awk '
      /^  \{/ { id = ""; name = "" }
      /"id":/ { id = $0; gsub(/[^0-9]/, "", id) }
      /"name":/ { name = $0 }
      /^  \}/ { if (name ~ /^ *"name": "Velvet on /) print id }')"
    [ "$(grep -c . <<< "$PHONE_ID")" = 1 ] ||
      { cli devices >&2; fail "expected one session of the phone in velvet devices"; }
    adb_ logcat -c
    T0="$(date +%s)"
    cli devices revoke "$PHONE_ID" > /dev/null
    wait_log 'push: background sync signedOut|background sync: signedOut' $((T0 + 10)) ||
      { tail -25 "$S2_DIR/server.log" | cut -c1-200 >&2; fail "the backgrounded app did not read signed out within 10 s of the revoke"; }
    echo "instant_sync: revoked ok ($(($(date +%s) - T0)) s)"
    adb_ shell am start -n "$APP_ID/$ACTIVITY" > /dev/null
    wait_ui 'Signed out' $(($(date +%s) + 20)) || fail "the app does not show signed out"
    no_endpoint_logged
    echo "instant_sync: ok"
    ;;
  rotation_with_cli)
    # The phone signs in, then stops syncing and adds "Phone offline edit";
    # the CLI replaces the key (signing the phone out) and hands the phone a
    # new code, with which it signs in again and adds its edit (a rejoin).
    LOG="$CLI_DIR/rotation.log"
    run_test sync_test.dart rotation_with_cli > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-EDITED
    # No terminal: `--yes` confirms and stdin's line is the password.
    printf '%s\n' "$PASSWORD" | cli key rotate --yes > /dev/null 2> "$CLI_DIR/rotate.err" ||
      { cat "$CLI_DIR/rotate.err" >&2; fail "velvet key rotate failed"; }
    remember_cli
    phone_code
    host_signal CODE "$PHONE_CODE"
    wait_marker "$LOG" E2E-REJOINED
    cli sync > /dev/null
    grep -q "Phone offline edit" <<< "$(cli show)" ||
      { cli show >&2; fail "the phone's offline edit did not reach the CLI"; }
    wait "$TEST" || { cat "$LOG" >&2; fail "rotation_with_cli"; }
    echo "rotation_with_cli: ok"
    ;;
  tz_change_replans)
    NOW_TZ="$(adb_ shell getprop persist.sys.timezone | tr -d '\r\n')"
    # No property: use the zone `date` reports if it is an IANA name, else
    # UTC. Something is always restored.
    if [ -z "$NOW_TZ" ]; then
      NOW_TZ="$(adb_ shell date +%Z | tr -d '\r\n')"
      case "$NOW_TZ" in */*) ;; *) NOW_TZ=UTC ;; esac
    fi
    TARGET=Asia/Tokyo
    [ "$NOW_TZ" != "$TARGET" ] || TARGET=America/New_York
    TZ_RESTORE="$NOW_TZ"
    PHONE_SIGNIN=none
    EXTRA_DEFINES=(--dart-define=TZ_TARGET="$TARGET")
    LOG="$CLI_DIR/tz.log"
    run_granted sync_test.dart tz_change_replans > "$LOG" 2>&1 &
    TEST=$!
    wait_marker "$LOG" E2E-TZ-READY
    adb_ shell cmd alarm set-timezone "$TARGET" > /dev/null
    sleep 3
    # Resume: leave the app and come back.
    adb_ shell input keyevent HOME
    sleep 1
    adb_ shell monkey -p "$APP_ID" -c android.intent.category.LAUNCHER 1 > /dev/null 2>&1 || true
    wait "$TEST" || { cat "$LOG" >&2; fail "tz_change_replans"; }
    adb_ shell cmd alarm set-timezone "$NOW_TZ" > /dev/null
    TZ_RESTORE=
    echo "tz_change_replans: ok"
    ;;
  perf)
    # Profile mode: debug numbers are not meaningful.
    # Both run even if the first fails, so every number is printed.
    rc=0
    # An emulator's software renderer has a raster floor: the test skips its
    # raster/jank assertions there and prints the control's floor instead.
    EMU=false
    [ "$(adb_ shell getprop ro.kernel.qemu | tr -d '\r\n')" = 1 ] && EMU=true
    PERF=(--dart-define=VELVET_PERF=true --dart-define=VELVET_EMULATOR=$EMU)
    EXTRA_DEFINES=("${PERF[@]}")
    run_profile perf_control_test.dart || true
    EXTRA_DEFINES=("${PERF[@]}" --dart-define=VELVET_PERF_ONLY=open)
    run_profile perf_test.dart || rc=1
    EXTRA_DEFINES=("${PERF[@]}" --dart-define=VELVET_PERF_ONLY=scroll)
    run_profile perf_test.dart || rc=1
    [ "$rc" = 0 ] || fail "perf budgets missed (see the E2E-PERF lines)"
    echo "perf: ok"
    ;;
  sync)
    for sc in create_join_local_modes both_directions_with_cli server_upload_and_switch completed_repeating_one_successor persists_across_force_stop offline_then_online tz_change_replans signin_codes_and_signout rotation_with_cli; do
      "$0" "$sc"
    done
    ;;
  *)
    echo "unknown scenario: $SCENARIO" >&2
    exit 2
    ;;
esac

[ "$SCENARIO" = sync ] || check_logcat
