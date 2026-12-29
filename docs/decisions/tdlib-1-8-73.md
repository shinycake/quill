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
| `getNewsfeedHiddenChats`, `newsfeedHiddenChats`, `newsfeedHiddenChat` | Adopted: the Hidden Channels list. |
| `setRecommendedNewsfeedTranslationSettings` | Adopted: Translate Posts in Newsfeed Settings. |
| `translateNewsfeedMessages`, `messageFullId`, `formattedTexts` | Adopted: For You posts are translated in the feed. |
| `updateSimBindingState`, `simBindingState` | Adopted: the "Verify your SIM card" page. |
| `reportSimBindingDiagnostics`, `simBindingDiagnosticEvent`, `simBindingDiagnosticSubscription`, `simInfo` | For official mobile apps only: never sent, and blocked for agents. |

## How the adopted settings behave

- **The settings belong to the account, not the device.** Picking a folder or
  the expanded view in Quill now changes it in the person's other Telegram
  apps, and the other way round. The API has no per-device folder filter any
  more.
- **Folders.** Picking a folder makes it the only source, as before. The
  Channels row opens the feed as it is set, so a visit never drops folders
  picked elsewhere; pressed again there, it goes back to every joined channel.
  Several folders, and leaving out archived channels, are set in Newsfeed
  Settings (below).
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
cannot let one in. `acceptOauthRequest` signs in to a website and has an
optional `ton_connect_connect_data`: without it an agent's request still asks
the user, and with it the request never runs (item 5 below). A second test pins the class of each method 1.8.73 added:
`reportSimBindingDiagnostics` is blocked, account-wide Newsfeed changes ask the
user, and `getNewsfeedHiddenChats` runs under the read grants, where the
existing redaction drops chats the agent may not see.

## The five screens and rules added after the pin

Idan's direction: as compatible with TDLib as possible, except crypto, which
Quill does not support.

1. **SIM check.** `updateSimBindingState` is parsed into the session's sync
   state. While `is_restricted` is true for a signed-in account, a page takes
   the place of the chats: verify the SIM on the main phone, requests wait
   until then. Its buttons lead to Accounts and Settings, so another account
   stays reachable; chat windows show the page without buttons, and search and
   chat shortcuts are off. It goes away when TDLib says false, on logout, and
   when another account is shown, because the state belongs to its session.
   **1.8.73 never turns it on**: `SimBindingState.cpp` sets
   `is_restricted_ = false` with the comment "state->restricted_ must be
   ignored yet". The page is ready for the TDLib version that does. An earlier
   version of this document called it the most urgent item, which was wrong.
2. **Hidden Channels.** Newsfeed Settings (the gear in the Newsfeed header and
   next to Folders) opens the list from `getNewsfeedHiddenChats`, with search,
   Load more, an empty state, and an error with Retry. Unhide sends
   `setNewsfeedChatIsHidden(false)`; the row leaves when TDLib agrees and stays
   with a note when it refuses. A late page of an older search is dropped by
   its `RequestId`.
3. **Translate Posts.** A switch, the target language and the languages left
   alone, saved with `setRecommendedNewsfeedTranslationSettings`. For You posts
   in other languages go to `translateNewsfeedMessages`, one batch at a time,
   within Telegram Desktop's limits of 20 posts and 32,000 characters. A post
   shows "Translating...", then the translation with "Show Original". A refused
   batch leaves the originals and is not asked again until the rules change. A
   result belongs to the rules it was asked under.
4. **Several folders, and "Exclude archived channels".** Checks and a switch in
   the same box, saved together in one `setNewsfeedSources`. The feed is
   emptied and loaded as described under "One feed, never mixed". The box edits
   a draft: Cancel sends nothing, Save sends only what was edited, a refusal
   shows in the box and keeps the draft. The folder rows in the sidebar still
   pick one folder.
5. **TON Connect.** An agent request that carries a non-null `ton_connect*`
   field, or an object of the TON wallet, at any depth is refused outright, and
   the user is not asked. This includes `acceptOauthRequest`; a plain website
   sign-in still asks. Quill has no TON, wallet or crypto screen for any of
   this.

Telegram Desktop also offers, inside the feed, to turn translation on, to stop
translating one language from a post's menu, and to include the archive or a
folder. Quill does not have these.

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
- Core tests: 9,816 passed, `vendored_schema_equals_official_commit` among
  them. UI tests under Xvfb and lavapipe (`cargo nextest`): 5,690 passed.
- The five additions, in those suites: the SIM page and its way out, folders
  and the archive in one request, a refused save, translation with its batches
  and late answers, hidden channels with paging, error and Retry, and the TON
  Connect refusal next to a plain sign-in.
- Their screens in the real app (`QUILL_DEMO_NEWSFEED=settings`,
  `settings-languages`, `settings-hidden`, `translated`, `sim`), across Classic
  and Floating, Glass on and off, both densities, one column and wide, folder
  strip and rail, light and dark. Each value was seen, not every combination.
- The `ready-newsfeed` demo in the real app: a picked folder stays picked after
  a visit to For You, and only For You offers "Hide posts from …".
- `cargo clippy --features ui --all-targets` does not compile here or before
  this change: test files use GPUI test types that only `demo-capture` enables,
  and three items are unused without it. No error is in a file this change
  touches, and CI does not run that combination.

Not run here, and left for a Mac, a Windows PC and a signed-in account:

- the release TDLib builds for macOS, Windows and Linux packages;
- the new screens on macOS and Windows, Glass over the real desktop above all;
- a real account: a translated post, a hidden channel shown again, several
  folders saved and seen in another Telegram app;
- the SIM page, which no account can reach with this TDLib.
