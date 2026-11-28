#!/bin/sh
# Build a static (musl) binary and assemble the plugin zip.
#   ./package.sh            -> dist/com.bijun.opennotifier.sdPlugin.zip
#   ./package.sh install    -> also copy into ~/.config/opendeck/plugins (stop OpenDeck first)
set -e
cd "$(dirname "$0")"
ID=com.bijun.opennotifier.sdPlugin
TARGET=x86_64-unknown-linux-musl

manifest_version=$(sed -n 's/.*"Version": *"\([^"]*\)".*/\1/p' "$ID/manifest.json")
cargo_version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ "$manifest_version" != "$cargo_version" ]; then
  echo "version mismatch: manifest $manifest_version, Cargo.toml $cargo_version" >&2; exit 1
fi
grep -q "^## $manifest_version " CHANGELOG.md || { echo "CHANGELOG.md has no section for $manifest_version" >&2; exit 1; }

# ring needs a C compiler for the musl target; plain gcc works when musl-gcc is absent.
if [ -z "$CC_x86_64_unknown_linux_musl" ]; then
  if command -v musl-gcc >/dev/null; then export CC_x86_64_unknown_linux_musl=musl-gcc
  else export CC_x86_64_unknown_linux_musl=gcc; fi
fi
cargo build --release --locked --target "$TARGET"
cp "target/$TARGET/release/opennotifier" "$ID/opennotifier-linux"
mkdir -p dist && rm -f "dist/$ID.zip"
# Only tracked files plus the fresh binary, so stray local files never ship.
{ git ls-files "$ID"; echo "$ID/opennotifier-linux"; } | zip -q "dist/$ID.zip" -@
echo "dist/$ID.zip ($manifest_version)"

if [ "$1" = install ]; then
  DEST="$HOME/.config/opendeck/plugins/$ID"
  mkdir -p "$DEST" && cp -r "$ID"/. "$DEST"/
  echo "installed to $DEST; start OpenDeck"
fi
