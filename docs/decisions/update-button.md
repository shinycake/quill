# One update button, no update switches

Owner, 2026-10-23: the in-app update was annoying. A found update showed a banner with no install button, installing lived in Settings behind three switches ("Check for updates on launch", "Install updates automatically", "Install beta versions"), and a downloaded update had no visible way to restart.

## What Quill does now

- It checks GitHub for the latest stable release at launch and every four hours while it runs.
- A newer release that this copy can install downloads right away, without a click (tdesktop's default, `cAutoUpdate` on).
- One button follows the update. It is derived from `UpdateState` on every render (`updater::UpdateControl::of`):
  Check for updates, then Update Quill (only when the download has not started, for example after it failed), then the download with progress ("Downloading update 19.0 / 48.0 MB…"), then Restart to update.
- While there is an update to act on, the button also sits in the title bar, left of search (owner, 2026-10-28; it used to be a full-width button at the bottom of the chat list, like tdesktop's "Update Telegram" from `Dialogs::Widget::checkUpdateStatus`). It is one accent pill whose size never changes (as wide as its widest label): Update Quill, then it empties and fills left to right with the download, showing the percentage, then the fill completes and the percentage fades into Restart to update (`ui/update_pill.rs`; still under reduced motion). The title bar is the same row on macOS, Windows and Linux (kit `TitleBar`), so every platform gets it; with the system frame on Windows/Linux the row sits under the native caption.
- Quill never restarts by itself. A downloaded update also installs at the next start (`update_install::apply_on_start`).
- A copy that a package manager owns, or a source build, only shows that a release exists and why it cannot install it. A copy on a disk image or in a read-only folder links the release page.

## Update automatically (#1790)

Settings > System > Quill updates has one switch, "Update automatically", on by default like tdesktop's `cAutoUpdate`. It is app-wide: `<app root>/app/update_prefs.json` (`settings/update_prefs.rs`), and a missing or unreadable file reads as on. The old `auto_update.json` stays ignored.

With the switch off:

- There is no launch check and no four-hour timer, and a found release is not downloaded. Check for updates still works, and its find waits behind Update Quill.
- A staged update does not install at the next start. tdesktop installs it anyway. Restart to update still does.

Turning it off stops a download Quill started, which goes back to Update Quill and keeps its bytes. A download the user clicked goes on (`updater::DownloadOrigin`); tdesktop stops both. Turning it on arms the timer, checks when idle and downloads a release already found.

## What was removed

- All three switches and their stored files (`auto_update.json`, `update_channel.json`, the `check_updates_on_launch` appearance field). Old files are ignored.
- The beta channel (`interpret_release_list` for updates). What's new still reads the releases list.
- The top banner for an available or ready update. The banner stays only for "Updated to Quill X" with its notes.
