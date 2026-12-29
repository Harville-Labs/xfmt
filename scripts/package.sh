#!/bin/sh
set -eu
target=$1
mkdir -p "$2/wheels"
output=$(cd "$2" && pwd)
cd "$(dirname "$0")/.."
rustup target add "$target"
case "$target" in
*-linux-musl) set -- --compatibility manylinux2014 musllinux_1_2 ;;
*) set -- ;;
esac
(cd python && maturin build --release --locked --zig --target "$target" --out "$output/wheels" "$@")
binary=target/$target/release/xfmt
if [ "$target" = "$(uname -m)-unknown-linux-musl" ]; then
  "$binary" --check README.md
fi
tar -czf "$output/xfmt-$target.tar.gz" -C "target/$target/release" xfmt
