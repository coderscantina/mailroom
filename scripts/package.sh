#!/usr/bin/env bash
# Packs a built binary with the license, third-party notices and README into dist/, as the
# release attaches it: mailroom-<release>-<target>.tar.gz, or .zip for Windows, and a .sha256 file next to it.
#
#   scripts/package.sh 26.11.29-abc1234 aarch64-apple-darwin target/aarch64-apple-darwin/release/mailroom
set -euo pipefail

if [ $# -ne 3 ]; then
  echo "usage: scripts/package.sh <release> <target> <binary>" >&2
  exit 2
fi
release=$1
target=$2
binary=$3
root=$(cd "$(dirname "$0")/.." && pwd)
name="mailroom-$release-$target"

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/$name"
cp "$binary" "$root/LICENSE" "$root/THIRD_PARTY_NOTICES" "$root/README.md" "$stage/$name/"

mkdir -p "$root/dist"
case "$target" in
  *windows*)
    archive="$name.zip"
    (cd "$stage" && 7z a -tzip -bso0 "$root/dist/$archive" "$name")
    ;;
  *)
    archive="$name.tar.gz"
    tar -czf "$root/dist/$archive" -C "$stage" "$name"
    ;;
esac

cd "$root/dist"
if command -v sha256sum > /dev/null; then
  sha256sum "$archive" > "$archive.sha256"
else
  shasum -a 256 "$archive" > "$archive.sha256"
fi
cat "$archive.sha256"
