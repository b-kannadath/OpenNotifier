<img src="docs/icon.png" width="96" align="right" alt="">

# OpenNotifier

An [OpenAction](https://openaction.amankhanna.me) plugin for [OpenDeck](https://github.com/nekename/OpenDeck) that shows [ntfy](https://ntfy.sh) notifications on a key.

![Key faces: idle, not set up, connection error, and unread notifications at normal, urgent and high priority](docs/keys.png)

## Features

- **Live notifications.** The key shows the latest unread title and message, how long ago it arrived, and an unread count. A colour bar shows priority: red is urgent, orange is high.
- **Multiple channels per key.** Subscribe to several topics on ntfy.sh or a self-hosted server. You can paste a full topic URL.
- **Private topics.** Log in with a username and password, or an access token (`tk_…`).
- **Press to read.** A press opens a desktop dialog with the unread messages and clears the key. If a message has a click URL or attachment, the dialog offers **Open link**. With nothing unread, a press shows each channel's connection status and recent messages.
- **Hold to clear.** Holding for more than half a second clears without the dialog. You can also set a press to only clear.
- **Nothing missed.** Unread messages survive restarts. Messages that arrived while OpenDeck was closed are fetched on reconnect, within the server's cache window (12 hours on ntfy.sh).
- A red dot in the corner of the key means a channel can't connect. The key's settings say why.

## Requirements

- OpenDeck on Linux (x86_64). The binary is static, so it does not depend on your glibc version.
- For the dialog: `kdialog` (KDE) or `zenity` (GNOME and others). With neither, it falls back to `notify-send`.

## Install

In OpenDeck, open **Plugins**, find **OpenNotifier** and install it. You can also download `com.bijun.opennotifier.sdPlugin.zip` from the [latest release](https://github.com/b-kannadath/OpenNotifier/releases/latest) and use **Install from file**.

## Setup

1. Drag **OpenNotifier** onto a key.
2. In the key's settings, click **Add channel**. Enter the topic, and the server if it isn't ntfy.sh.
3. For a private topic, pick a login type and enter your credentials. **Test login** checks them.
4. Click **Apply**. **Send test message** publishes a message to the topic so you can see it arrive.

Credentials are stored in your OpenDeck profile on this computer, in plain text.

## Build

```sh
rustup target add x86_64-unknown-linux-musl
./package.sh            # static binary + dist/com.bijun.opennotifier.sdPlugin.zip
./package.sh install    # also copies it into ~/.config/opendeck/plugins (stop OpenDeck first)
```

Tests:

```sh
cargo test                                   # unit tests
cargo test live -- --ignored                 # round trip against ntfy.sh on a random topic
RENDER_PREVIEW_DIR=/tmp/x cargo test render_preview -- --ignored   # sample key faces as SVG
```

## Releasing

Bump the version in `Cargo.toml` and in `manifest.json`, add a `CHANGELOG.md` section, then push a tag `vX.Y.Z`. The Release workflow builds the zip and publishes the GitHub release.

## License

MIT. This plugin was written with AI assistance (Claude).
