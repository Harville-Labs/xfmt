#!/bin/sh
set -eu
target=$1
mkdir -p "$2"
output=$(cd "$2" && pwd)
cd "$(dirname "$0")/.."
rustup target add "$target"
cargo zigbuild --release --locked --package xfmt --target "$target"
binary=target/$target/release/xfmt
if [ "$target" = "$(uname -m)-unknown-linux-musl" ]; then
  "$binary" --check README.md
fi
tar -czf "$output/xfmt-$target.tar.gz" -C "target/$target/release" xfmt
