#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
if [ "$1" != "v$version" ]; then
  echo "Tag $1 does not match version $version in Cargo.toml. Update the version, then tag v$version." >&2
  exit 1
fi
