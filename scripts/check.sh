#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo package --workspace --locked --allow-dirty --no-verify --quiet
cargo run --quiet --locked --package xfmt -- --check .
uvx zensical@0.1.7 build --clean --strict
cd editors/vscode
bun install --frozen-lockfile
bun run check
bun run build
