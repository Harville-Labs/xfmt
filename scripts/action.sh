#!/bin/sh
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
case "$RUNNER_OS-$RUNNER_ARCH" in
  Linux-X64) target=x86_64-unknown-linux-musl ;;
  Linux-ARM64) target=aarch64-unknown-linux-musl ;;
  macOS-X64) target=x86_64-apple-darwin ;;
  macOS-ARM64) target=aarch64-apple-darwin ;;
  *)
    echo "::error::xfmt has no download for $RUNNER_OS on $RUNNER_ARCH. Use a Linux or macOS runner." >&2
    exit 2
    ;;
esac
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)
folder=$RUNNER_TEMP/xfmt-$version
archive=xfmt-$target.tar.gz
if [ ! -x "$folder/xfmt" ]; then
  mkdir -p "$folder"
  for file in "$archive" SHA256SUMS; do
    curl -fsSL --retry 3 --output "$folder/$file" \
      "https://github.com/Harville-Labs/xfmt/releases/download/v$version/$file"
  done
  sum=sha256sum
  command -v "$sum" >/dev/null || sum="shasum -a 256"
  (cd "$folder" && grep " $archive\$" SHA256SUMS | $sum -c - >/dev/null)
  tar -xzf "$folder/$archive" -C "$folder"
fi
echo "$folder" >> "$GITHUB_PATH"
echo "::add-matcher::$root/.github/xfmt-matcher.json"
set -f
"$folder/xfmt" --check $XFMT_ARGS -- $XFMT_PATHS
echo "xfmt $version found nothing to fix."
