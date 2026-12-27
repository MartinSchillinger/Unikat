#!/usr/bin/env bash
# Checks that every update package was signed with Unikat's release key.
# Installed copies refuse any other signature, so a release signed with the
# wrong key would cut them off from updates without anybody noticing.
#
#   scripts/check-signatures.sh <dist dir> [<public key>]
#
# Needs minisign (apt: minisign).
set -euo pipefail

dist=$1
key=${2:-$(cd "$(dirname "$0")/.." && pwd)/crates/unikat-desktop/update-key.pub}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [ ! -s "$key" ]; then
  echo "::error::$key is empty. README.md, \"The signing key\", says how to make a key"
  exit 1
fi
# cargo-packager stores keys and signatures as minisign does, but in base64.
base64 --decode "$key" > "$work/key"

shopt -s nullglob
signatures=("$dist"/*.sig)
if [ ${#signatures[@]} -eq 0 ]; then
  echo "::error::no signatures in $dist" >&2
  exit 1
fi
for signature in "${signatures[@]}"; do
  base64 --decode "$signature" > "$work/signature"
  if ! minisign -Vq -p "$work/key" -x "$work/signature" -m "${signature%.sig}"; then
    echo "::error::$(basename "${signature%.sig}") was not signed with the release key"
    exit 1
  fi
  echo "$(basename "${signature%.sig}"): signed with the release key"
done
