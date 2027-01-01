# Windows Mark of the Web (MOTW) and disk-image open warnings

## Problem

On Windows, files saved from Telegram chats or opened directly from TDLib's
cache had two security gaps compared to browsers and hardened desktop clients:

1. **Missing Mark of the Web (`:Zone.Identifier`)**: saved copies in Downloads,
   Save As destinations, bulk-saved media, and cached files handed to
   `ShellExecuteW` did not carry the NTFS Alternate Data Stream
   `:Zone.Identifier` (`ZoneId=3`, Internet Zone). Without MOTW, Windows
   SmartScreen, Defender, and Microsoft Office Protected View treat Telegram
   downloads as trusted local files.
2. **Disk-image containers treated as benign**: `img`, `iso`, and `vcd` were
   listed in `OTHER_BENIGN` in `src/file_prefs.rs`, and `vhd`/`vhdx` were only
   unknown. On Windows 10/11, opening `.iso`, `.img`, `.vhd`, or `.vhdx`
   silently auto-mounts a virtual drive in Explorer, a common MOTW-bypass
   delivery vector.

## Decision

1. **Classify mountable disk-image containers as `Executable` on Windows**
   (`src/file_prefs.rs`): add `img`, `iso`, `vcd`, `vhd`, and `vhdx` to the
   Windows `EXECUTABLE` list. Because `detect_name_type` checks `EXECUTABLE`
   before `OTHER_BENIGN`, opening any of these files on Windows now triggers
   `OpenWarning::Executable` unless explicitly allowlisted by the user, while
   non-Windows behavior stays unchanged.
2. **Tag downloaded files with `:Zone.Identifier` (`ZoneId=3`) on Windows**
   (`src/file_prefs.rs`): add `zone_identifier_path`, `mark_downloaded_file`,
   and `copy_downloaded_file`.
   - `zone_identifier_path` appends `:Zone.Identifier` to the path and returns
     `None` for empty paths or paths whose final file name already contains `:`
     (an existing alternate data stream).
   - `mark_downloaded_file` writes `[ZoneTransfer]\r\nZoneId=3\r\n` on Windows
     as best-effort so non-NTFS filesystems (FAT32, exFAT, network shares
     without ADS support) or read-only destinations never fail a file save or
     open. It is a no-op off Windows.
   - `copy_downloaded_file` wraps `std::fs::copy` + `mark_downloaded_file`.
3. **Wire every Telegram file save and guarded open path**:
   - `src/media_viewer/save.rs` (`copy_into_dir`: media viewer Save, story
     Save, and `folder_saves` default/custom download folder copies)
   - `src/ui/folder_saves.rs` (`SaveTarget::Exact`)
   - `src/ui/message_menu_ui/mod.rs` (Save As)
   - `src/ui/playlist_manage.rs` (Save As)
   - `src/ui/privacy_extra.rs` (`save_file_asking` and `open_file_now` before
     handing cached files to the OS)
   - `src/ui/selection_mode/save_selection.rs` (bulk Save Selected)

User-authored local files (style files, exports, backups) are not tagged.
