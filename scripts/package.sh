#!/bin/sh
set -eu
target=$1
mkdir -p "$2"
output=$(cd "$2" && pwd)
cd "$(dirname "$0")/.."
rustup target add "$target"
cargo build --release --locked --package xfmt --target "$target"
binary=target/$target/release/xfmt
"$binary" --version
"$binary" --check README.md
tar -czf "$output/xfmt-$target.tar.gz" -C "target/$target/release" xfmt
