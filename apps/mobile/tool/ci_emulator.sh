#!/usr/bin/env bash
# The on-device scenarios for the android-emulator CI job, divided over several runners (one emulator runs one test at
# a time, so they can't share one).
#   tool/ci_emulator.sh <shard> <total>   runs this shard's scenarios (shards count from 1)
#   tool/ci_emulator.sh perf              runs the perf budgets (three profile builds; pushes to main only)
#   tool/ci_emulator.sh --plan <total>    prints who runs what
#   tool/ci_emulator.sh --selftest
# Run from apps/mobile with the emulator up. Logs for the failure artifact: $RUNNER_TEMP/test.log (the commands'
# output) and $RUNNER_TEMP/logcat.txt (the emulator's log).
set -euo pipefail

# <scenario of tool/e2e.sh, or integration> <usual seconds in CI> <timeout in seconds>
# To add a scenario, add a line; the seconds only balance the shards (- when not known yet).
SCENARIOS='
create_join_local_modes            235  900
reminders                          170  900
integration                         50  900
instant_sync                       100  900
signin_codes_and_signout           100  900
persists_across_force_stop          80  600
offline_then_online                 60  480
rotation_with_cli                   55  600
server_upload_and_switch            50  420
worker_unreachable                  50  600
tz_change_replans                   50  420
worker_foreground                   45  600
both_directions_with_cli            40  420
worker_syncs                        40  600
action_complete                     40  600
smoke                               35  600
completed_repeating_one_successor   35  420
'

# "<shard> <scenario> <seconds> <timeout>" for each: the longest first, each to the shard with the least to do.
plan() { # <total>
  awk 'NF { if ($2 == "-") $2 = 120; print $1, $2, $3 }' | sort -k2,2nr -k1,1 |
    awk -v n="$1" '{
      best = 1
      for (i = 2; i <= n; i++) if (load[i] + 0 < load[best] + 0) best = i
      load[best] += $2
      print best, $1, $2, $3
    }'
}

selftest() {
  local bad=0 n want got sc
  want="$(awk 'NF { print $1 }' <<< "$SCENARIOS" | sort)"
  [ -z "$(uniq -d <<< "$want")" ] || { echo "self-test: a scenario is listed twice" >&2; bad=1; }
  for n in 1 2 3 4 5 6 7 8; do
    got="$(plan "$n" <<< "$SCENARIOS")"
    [ "$(cut -d' ' -f2 <<< "$got" | sort)" = "$want" ] ||
      { echo "self-test: $n shards: not every scenario runs exactly once" >&2; bad=1; }
    [ "$(cut -d' ' -f1 <<< "$got" | sort -u | wc -l)" = "$n" ] || { echo "self-test: $n shards: an empty one" >&2; bad=1; }
  done
  got="$(printf 'a 100 1\nb - 2\n' | plan 2)"
  [ "$got" = "$(printf '1 b 120 2\n2 a 100 1')" ] || { echo "self-test: an unknown duration: $got" >&2; bad=1; }
  # `tool/e2e.sh sync` lists the sync scenarios: none may be missing here.
  for sc in $(sed -n '/^  sync)$/,/^    ;;$/s/^ *for sc in \(.*\); do$/\1/p' "$(dirname "$0")/e2e.sh"); do
    grep -qx "$sc" <<< "$want" || { echo "self-test: $sc of e2e.sh never runs in CI" >&2; bad=1; }
  done
  # `integration` runs smoke_test.dart only, so any other test file has to be one that e2e.sh or the perf job runs (ci_ios.sh
  # runs ios_test.dart).
  for sc in "$(dirname "$0")"/../integration_test/*_test.dart; do
    [[ "${sc##*/}" = @(smoke|ios)_test.dart ]] || grep -qE "skipHostDriven\('|VELVET_PERF" "$sc" ||
      { echo "self-test: ${sc##*/} never runs in CI" >&2; bad=1; }
  done
  [ "$bad" = 0 ] || exit 1
  echo "ci_emulator: self-test ok"
}

case "${1:-}" in
  --selftest) selftest; exit ;;
  --plan) plan "${2:?usage: tool/ci_emulator.sh --plan <total>}" <<< "$SCENARIOS" | sort -s -k1,1n; exit ;;
  perf) MINE='1 perf 0 1800' ;;
  *)
    SHARD="${1:?usage: tool/ci_emulator.sh <shard> <total>}"
    MINE="$(plan "${2:?usage: tool/ci_emulator.sh <shard> <total>}" <<< "$SCENARIOS" | awk -v s="$SHARD" '$1 == s')"
    [ -n "$MINE" ] || { echo "nothing to run in shard $SHARD of $2" >&2; exit 2; }
    ;;
esac

LOGS="${RUNNER_TEMP:-/tmp}"
: > "$LOGS/test.log"
adb logcat -v time > "$LOGS/logcat.txt" 2>&1 &
LOGCAT=$!
trap 'kill "$LOGCAT" 2> /dev/null || true' EXIT

run() { # <scenario> <timeout>
  echo "== $(date -u +%H:%M:%S) $1 (timeout ${2}s)"
  if [ "$1" = integration ]; then
    # The only one that runs by itself: tool/e2e.sh and the perf job run the others, which would be built here only to skip.
    timeout "$2" flutter test -r expanded integration_test/smoke_test.dart --dart-define=SYNC_URL=http://10.0.2.2:8080
  else
    timeout "$2" tool/e2e.sh "$1"
  fi
}

# pipefail keeps the commands' exit status through the tee.
{
  echo "$MINE"
  # A freshly booted emulator relaunches running activities for a minute or two (overlay restarts while system packages
  # update); a relaunch mid-test hangs `flutter test`. Wait for it to settle first.
  tool/wait_device_settled.sh
  # Not from a pipe: the scenarios must not read the list as their input.
  while read -r _ name _ limit <&3; do
    start=$SECONDS
    run "$name" "$limit"
    echo "== $name took $((SECONDS - start))s"
  done 3<<< "$MINE"
} 2>&1 | tee -a "$LOGS/test.log"
