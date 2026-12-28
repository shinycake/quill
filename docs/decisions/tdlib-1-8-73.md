# TDLib 1.8.73

Pin moved from `ba53e6aefe05047ca11c476bfad519c5d580e7d5` (1.8.72) to
`61f2c63ee8aa0020f00d1d937b3eefb47a466767` (1.8.73). Part of #1775. Every
statement below was read in the upstream diff
(`https://github.com/tdlib/td/compare/ba53e6aefe05047ca11c476bfad519c5d580e7d5...61f2c63ee8aa0020f00d1d937b3eefb47a466767`),
`td_api.tl` and the C++ behind it.

## What changed in the pin

- `src/pins.rs`: `TDLIB_GIT_COMMIT` `61f2c63ee8aa0020f00d1d937b3eefb47a466767`,
  `TDLIB_CMAKE_VERSION` `1.8.73`, `TD_API_TL_SHA256` `e5ed1166…863e716b9`,
  `TD_API_TL_BYTES` 1,301,111 to 1,313,034, `TD_API_TL_UPSTREAM_URL`.
- `schema/td_api.tl` re-vendored with `scripts/vendor-td-schema.sh`;
  `schema/README.md`, `docs/build.md`, `README.md` (toolchain line),
  `THIRD_PARTY.md`, `ROADMAP.md` and `src/agent/guide.md` updated.
- `native/patches/tdlib-quill-takeout-contacts.patch`: **the old patch did not
  apply.** Upstream now includes `td/utils/utf8.h` in `OptionManager.cpp`
  itself, so the hunk that added it is gone; the other hunks moved and are
  otherwise unchanged. Regenerated from `git diff`.
- Build: `CMakeLists.txt` changes the version and lists new source files
  (`LogEvent.cpp`, `NewsFeedSettings.*`, `SimBinding*`). No new dependency,
  option or minimum version, so `scripts/build-tdlib.sh` and
  `scripts/build-tdlib-windows.ps1` stay as they are.

Schema diff (constructors, by name): **19 added, 1 removed, 8 changed**.

## Removed and changed signatures

| Constructor | Change | Quill |
|---|---|---|
| `newsfeedActionHideChat` | removed | Quill sent it for "Hide posts from …". 1.8.73 refuses it (`Unknown class`), so that menu item would have done nothing. Replaced by `setNewsfeedChatIsHidden`. |
| `getNewsfeed` | `-chat_folder_id` | One feed, whose channels are the account's `newsfeedSettings`. `NewsfeedState` holds one feed, not one per folder. |
| `readNewsfeed` | `-chat_folder_id` | Same; one read position. |
| `updateNewsfeedReadPosition` | `-chat_folder_id` | Same. |
| `encryptedPassportElement` | `hash:string` → `bytes` | Not used. |
| `speechRecognitionModels` | `+paragraph_splitting_model:document` (may be null) | Not used. |
| `starTransactionTypeBotPaidMediaSale` | `payload:string` → `bytes` | Quill reads the type name only (`src/premium_hub/tx_type.rs`), never the payload. |
| `updateNewShippingQuery` | `invoice_payload:string` → `bytes` | Bots only. Not used. |
| `tonWalletStakingInfo` | `+expected_daily_profit_amount`, `+expected_monthly_profit_amount`, `+total_profit_amount` | TON wallet: not used, never built. |

## Added constructors

| Constructor | Quill |
|---|---|
| `newsfeedSettings`, `updateNewsfeedSettings` | Adopted: parsed into `NewsfeedState::settings`. |
| `setNewsfeedSources` | Adopted: the folder rows and pills. |
| `setNewsfeedRecommendedTabSelected` | Adopted: sent when the user picks For You or Channels; the Newsfeed opens on the tab picked last. |
| `setNewsfeedExpandedView` | Adopted: the view toggle. |
| `setNewsfeedChatIsHidden` | Adopted: "Hide posts from …" and its Undo. |
| `getNewsfeedHiddenChats`, `newsfeedHiddenChats`, `newsfeedHiddenChat` | Request builder and typed answer. No screen yet (below). |
| `setRecommendedNewsfeedTranslationSettings` | Request builder; the settings are parsed. No screen yet. |
| `translateNewsfeedMessages`, `messageFullId`, `formattedTexts` | Request builder and typed answer. No screen yet. |
| `updateSimBindingState`, `simBindingState` | Read as an unknown update, which changes nothing (tested). No screen yet. |
| `reportSimBindingDiagnostics`, `simBindingDiagnosticEvent`, `simBindingDiagnosticSubscription`, `simInfo` | For official mobile apps only: never sent, and blocked for agents. |

## How the adopted settings behave

- **The settings belong to the account, not the device.** Picking a folder or
  the expanded view in Quill now changes it in the person's other Telegram
  apps, and the other way round. The API has no per-device folder filter any
  more.
- **Folders.** Picking a folder makes it the only source, as before. The
  Channels row opens the feed as it is set, so a visit never drops folders
  picked elsewhere; pressed again there, it goes back to every joined channel.
  Several folders picked on another device all show as picked.
  `exclude_archived_chats` is kept as it is.
- **One feed, never mixed.** `setNewsfeedSources` asks the server for a page
  under the new sources, and TDLib sends `updateNewsfeedSettings` before the
  `ok`. Quill drops the messages held as soon as it asks, sends no
  `getNewsfeed` until the answer, ignores a late page of the old sources (by
  its `RequestId`), and then loads the feed. The same happens when another
  device changes the sources.
- **The view mode moved out of `chat_prefs.json`.** One owner: the account.
  Someone who had chosen the expanded view on this device sees the account's
  value after the update, collapsed until it was ever changed, and has to
  press the toggle once.
- **Hiding a channel** covers the recommended feed and its search only
  (`setNewsfeedChatIsHidden` says so), so the menu item and the Undo card now
  show there only, not in Channels. TDLib refuses a chat that is not a channel;
  the card then goes away with a note. Hidden channels leave the lists held
  when the Newsfeed reopens.

## Behavioral & nullability compatibility

- **New limit checks.** 1.8.73 checks `limit` in one helper (`check_limit`).
  Large values are clamped or passed on as before, except in two methods that
  now refuse more than 20: `getPersonalChatHistory`, which Quill does not call,
  and `getTonWalletNfts`, which the existing read-only wallet page asks for 20
  at a time (`NFT_PAGE`).
- **`createRichMessageWithAi`** now refuses an empty or too long prompt itself.
  Quill already refuses an empty one before sending.
- **`updateSuggestedActions`** can now remove an action and add its changed
  version in a second update. Quill applies removals and additions one update
  at a time.
- **Error texts** changed in a few places ("Not Found", "Message has not failed
  to be sent"). Quill compares none of them.
- **Frozen accounts.** `FROZEN_METHOD_INVALID` used to fail the request with
  406. For users TDLib now holds the request and sends it again when the
  account is unfrozen, so it stays unanswered until then. Quill already blocks
  sending for a frozen account; other requests keep their loading state.
- **SIM binding.** `SIM_BIND_REQUIRED` holds requests the same way until the
  state is no longer `is_restricted`.
- **Null**: `updateNewsfeedSettings.settings` and
  `updateNewsfeedReadPosition.read_position` are always set by the C++; a
  missing one fails to parse instead of resetting state. No other field Quill
  reads became nullable.

## Agent policy

1.8.73 adds no TON wallet, TON Connect or on-ramp method; the only wallet
change is the three staking fields above. A new test walks the vendored schema
and requires every method that names the TON wallet, TON Connect, TON Center or
an on-ramp, or takes one of their objects, to be blocked, so a later bump
cannot let one in. One method is an exception, and was before this bump:
`acceptOauthRequest` signs in to a website and has an optional
`ton_connect_connect_data`; an agent can send it only after the user allows
that one request. A second test pins the class of each method 1.8.73 added:
`reportSimBindingDiagnostics` is blocked, account-wide Newsfeed changes ask the
user, and `getNewsfeedHiddenChats` runs under the read grants, where the
existing redaction drops chats the agent may not see.

## For Idan to decide

No screen was invented here for what Quill does not have yet.

1. **SIM binding screen.** If Telegram restricts a session (`is_restricted`),
   TDLib asks the app to show a screen telling the person to verify the SIM on
   their main device. Without it Quill would look stuck: requests wait and
   nothing says why. This is the one to do first.
2. **Hidden channels list.** Undo is gone once the Newsfeed closes; after that
   a channel can only be shown again in another Telegram app. The request and
   answer are ready.
3. **Automatic translation of For You posts**, with its language and the
   languages to leave alone. The requests and answers are ready.
4. **TON Connect data in an agent's `acceptOauthRequest`**: refuse it outright,
   or keep asking the user.
5. **"Exclude archived channels"** and picking several folders at once. Quill
   keeps and shows what other apps set but offers no control.

## How verified

In a Linux cloud container:

- Patched TDLib built from the pin (`tdjson`, unoptimized, GCC): it compiles
  and links as `libtdjson.so.1.8.73`.
- Offline `ctypes` probe against that library: `version` is `1.8.73` and
  `commit_hash` is the pin; every request in the tables above that Quill sends
  or can build, plus `getQuillSavedContacts` and `getQuillTakeoutMessageRanges`,
  is accepted by the JSON parser. `newsfeedActionHideChat` is refused with
  `Unknown class`, as are a made-up method and a badly typed folder list.
- `git apply --check` of the regenerated patch on the pristine checkout.
- `cargo fmt --check`; clippy with `-D warnings` for `--no-default-features` and
  `--features demo-capture`, all targets.
- Core tests: 9,803 passed, `vendored_schema_equals_official_commit` among
  them. UI tests under Xvfb and lavapipe (`cargo nextest`): 5,680 passed.
- The `ready-newsfeed` demo in the real app: a picked folder stays picked after
  a visit to For You, and only For You offers "Hide posts from …".
- `cargo clippy --features ui --all-targets` does not compile here or before
  this change: test files use GPUI test types that only `demo-capture` enables,
  and three items are unused without it. No error is in a file this change
  touches, and CI does not run that combination.

Not run here: the release TDLib builds for macOS, Windows and Linux packages,
and a signed-in account.
