#!/usr/bin/env bash
# The integration tests of the `ios` CI job, on the booted simulator $1. Pictures of the app's screens go to $2.
# Run from apps/mobile with velvet-server on port 8080.
set -euo pipefail
UDID="${1:?usage: tool/ci_ios.sh <simulator udid> <folder for the pictures>}"
SHOTS="${2:?usage: tool/ci_ios.sh <simulator udid> <folder for the pictures>}"
mkdir -p "$SHOTS"

# ios_test.dart leaves e2e-shot-<name> in the app's files when a screen is ready, and waits until it is gone. The app's
# folder is a new one after each install.
pictures() {
  local home f name
  while sleep 0.5; do
    home="$(xcrun simctl get_app_container "$UDID" app.velvettasks data 2> /dev/null)" || continue
    for f in "$home/Library/Application Support"/e2e-shot-*; do
      [ -f "$f" ] || continue
      name="${f##*/e2e-shot-}"
      xcrun simctl io "$UDID" screenshot "$SHOTS/$name.png" > /dev/null 2>&1 || true
      rm -f "$f"
    done
  done
}
pictures &
PICTURES=$!
trap 'kill "$PICTURES" 2> /dev/null || true' EXIT

for t in smoke_test ios_test; do
  flutter test -r expanded "integration_test/$t.dart" -d "$UDID" --dart-define=SYNC_URL=http://127.0.0.1:8080
done
