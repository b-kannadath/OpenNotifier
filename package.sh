#!/bin/sh
# Build and assemble the plugin. ./package.sh [install]
set -e
cd "$(dirname "$0")"
cargo build --release
ID=com.bijun.opennotifier.sdPlugin
cp target/release/opennotifier "$ID/opennotifier-linux"
mkdir -p dist && rm -f "dist/$ID.zip" && zip -qr "dist/$ID.zip" "$ID"
echo "dist/$ID.zip"
if [ "$1" = install ]; then
  DEST="$HOME/.config/opendeck/plugins/$ID"
  mkdir -p "$DEST" && cp -r "$ID"/. "$DEST"/
  echo "installed to $DEST (restart OpenDeck once to load a new binary)"
fi
