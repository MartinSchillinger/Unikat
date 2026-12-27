#!/usr/bin/env bash
# Starts Unikat on a virtual display and checks that it opens its window and
# keeps running. Needs Xvfb and a Vulkan driver, such as Mesa's lavapipe.
set -euo pipefail

cargo build --locked -p unikat-desktop
data=$(mktemp -d)
trap 'rm -rf "$data"' EXIT

# `timeout` ends Unikat after a while with 124: until then it was running.
# Without a window Unikat quits by itself.
status=0
UNIKAT_DATA_DIR="$data" xvfb-run -a timeout 15 "${CARGO_TARGET_DIR:-target}/debug/unikat" || status=$?
if [[ $status -ne 124 ]]; then
  echo "Unikat ended by itself with status $status" >&2
  exit 1
fi
grep -h "window is open" "$data"/logs/unikat*.log
