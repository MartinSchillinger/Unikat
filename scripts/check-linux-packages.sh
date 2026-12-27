#!/usr/bin/env bash
# Installs the .deb and .rpm package in a container of each distribution they
# are meant for, and checks that every library Unikat needs is there.
#
#   scripts/check-linux-packages.sh <packages dir>
#
# Needs Docker and a network connection.
set -euo pipefail

packages=$(cd "$1" && pwd)
check() { # <package> <images...>
  local package=$1
  shift
  for image in "$@"; do
    echo "::group::$image"
    docker run --rm -i -v "$package:/tmp/unikat.${package##*.}:ro" "$image" bash -euo pipefail <<'CHECK'
      if command -v apt-get > /dev/null; then
        apt-get update -q
        apt-get install -y -q --no-install-recommends /tmp/unikat.deb
      elif command -v zypper > /dev/null; then
        zypper --non-interactive install --allow-unsigned-rpm /tmp/unikat.rpm
      else
        dnf install -y /tmp/unikat.rpm
      fi

      missing=$(ldd /usr/bin/unikat | grep "not found" || true)
      # Loaded while Unikat runs, so ldd does not list them.
      for library in libvulkan.so.1 libwayland-client.so.0; do
        ldconfig -p | grep -q "$library" || missing+=" $library"
      done
      if [ -n "$missing" ]; then
        echo "missing libraries: $missing" >&2
        exit 1
      fi
      # The window finds its name and icon through this entry.
      test -f /usr/share/applications/unikat.desktop

      if command -v apt-get > /dev/null; then apt-get remove -y -q unikat; else rpm -e unikat; fi
      test ! -e /usr/bin/unikat
CHECK
    echo "::endgroup::"
    echo "$image: ok"
  done
}

shopt -s nullglob
debs=("$packages"/*.deb)
rpms=("$packages"/*.rpm)
if [ ${#debs[@]} -ne 1 ] || [ ${#rpms[@]} -ne 1 ]; then
  echo "expected one .deb and one .rpm in $packages, found ${#debs[@]} and ${#rpms[@]}" >&2
  exit 1
fi
check "${debs[0]}" docker.io/library/ubuntu:24.04 docker.io/library/debian:13
check "${rpms[0]}" docker.io/library/fedora:latest docker.io/library/almalinux:10 \
  docker.io/opensuse/leap:16.0 docker.io/opensuse/tumbleweed:latest
