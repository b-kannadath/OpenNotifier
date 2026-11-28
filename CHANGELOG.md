# Changelog

## 0.1.0 - 2026-11-28

First release.

- Shows the latest unread ntfy notification on a key, with an unread count and a priority colour bar.
- Multiple channels per key, on ntfy.sh or a self-hosted server. Private topics work with a username and password or an access token.
- Press opens a desktop dialog (kdialog, zenity or notify-send) with the unread messages and clears them. It offers "Open link" when a message has a click URL or attachment. Hold to clear without the dialog.
- Unread messages survive restarts. Messages missed while offline are fetched on reconnect.
- Silent dialogs, so a broken audio stack can't keep the window open.
