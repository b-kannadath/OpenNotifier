# OpenNotifier

OpenNotifier is an OpenDeck action plugin that shows notifications from [ntfy](https://ntfy.sh) topics on a key.

- **Multiple channels per key.** Each channel is a server + topic (ntfy.sh by default, or self-hosted). You can also paste a full topic URL.
- **Private topics.** Log in with a username and password or an access token (`tk_…`).
- **Key face.** Shows the latest unread title and message, an unread count, and a colour bar for priority (red = urgent, orange = high). A red dot in the corner means a channel can't connect. Hover the key's settings to see why.
- **Press** opens a desktop dialog with the unread messages, then clears them. If the newest message has a click URL or an attachment, the dialog offers an **Open link** button. When nothing is unread, a press shows connection status and recent messages.
- **Hold** (>0.6 s) clears without a dialog. Settings can also make a press "clear only".
- Unread messages persist across restarts (`~/.local/share/com.bijun.opennotifier/state.json`). Messages that arrived while OpenDeck was off are fetched on reconnect (within the server's cache window, 12 h on ntfy.sh).

The dialog uses `kdialog`, falling back to `zenity` and then `notify-send`. Linux only.

## Build / install

```sh
./package.sh install     # builds, zips to dist/, copies into ~/.config/opendeck/plugins
```
Then restart OpenDeck once. You can also install `dist/com.bijun.opennotifier.sdPlugin.zip` with OpenDeck's *Install from file*.

## Tests

```sh
cargo test                                   # unit tests
cargo test live -- --ignored                 # round-trip against ntfy.sh with a random topic
RENDER_PREVIEW_DIR=/tmp/x cargo test render_preview -- --ignored   # sample key faces as SVG
```

Credentials are stored in the OpenDeck profile JSON in plain text.
