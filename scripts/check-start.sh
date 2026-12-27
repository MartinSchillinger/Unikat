#!/usr/bin/env bash
# Starts Unikat on a virtual display and checks that it opens its window and
# keeps running. Needs Xvfb and a Vulkan driver, such as Mesa's lavapipe.
#
#   scripts/check-start.sh             builds Unikat and starts it
#   scripts/check-start.sh <program>   starts this one, such as an AppImage
set -euo pipefail

if [ $# -gt 0 ]; then
  program=$(realpath "$1")
else
  cargo build --locked -p unikat-desktop
  program="${CARGO_TARGET_DIR:-target}/debug/unikat"
fi
data=$(mktemp -d)
trap 'rm -rf "$data"' EXIT

# `timeout` ends Unikat after a while with 124: until then it was running.
# Without a window Unikat quits by itself. AppImages unpack themselves here,
# since not every system can mount them.
status=0
UNIKAT_DATA_DIR="$data" UNIKAT_NO_UPDATES=1 APPIMAGE_EXTRACT_AND_RUN=1 \
  xvfb-run -a timeout 15 "$program" || status=$?
if [[ $status -ne 124 ]]; then
  echo "Unikat ended by itself with status $status" >&2
  exit 1
fi
grep -h "window is open" "$data"/logs/unikat*.log
