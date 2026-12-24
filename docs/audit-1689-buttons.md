# Chat and message controls against Telegram Desktop (#1689)

Branch `claude/button-check`, base `8b8385f`. Nothing is fixed here.

## Read this first

- **27 faults**, each with a test that fails today. Six more tests pass and stay as evidence.
- The existing app suite passed on this base: 5,086 passed, 0 failed, 1 ignored (two runs, because the first hit a time limit).
- **This is not a click-through of every control in the running app.** "How checked" says what stands behind each row. A row marked *read* or *suite* had no new task-style probe, so faults can still hide there.
- New tests drive the real window over a recording TDLib stub or demo data. No account or network was used.
- Contexts probed by new tests: group, forum topic, channel, comments, bot chat, scheduled list, viewer. Secret chat and Saved Messages were **not** probed.
- Telegram Desktop refs are under `Telegram/SourceFiles` at `ee5819b`; lib_ui at `821c450`. A "same" from *read* or *suite* compares the main behaviour, not every edge.

Run the faults: `cargo test --features demo-capture --locked --bin quill audit_`

## Faults, most likely first

Test files: `src/ui/audit_send_tests.rs` (S), `audit_pickers_tests.rs` (P), `audit_menu_tests.rs` (M), `media_viewer/audit_save_tests.rs` (V).

| # | How likely | Fault (what the person sees) | Test | Cause | Telegram Desktop |
|---|---|---|---|---|---|
| 1 | High | Type a caption, pause, send the file: the caption stays behind as the chat's draft | S `a_sent_caption_is_not_left_as_a_draft` | no empty draft follows a media send; `connect/composer.rs:206` is the clear (why it is not reached: not traced) | `history/history_widget.cpp:2763` |
| 2 | High | Channel comments: a person not in the discussion group gets "Join group" instead of a text box | S `comments_can_be_written_without_joining_the_group` | `ui/bottom_action.rs:87` only exempts forum topics | `data/data_chat_participant_status.cpp:276` |
| 3 | High | Editing a message, look at another chat, come back: the edit and typed text are gone. The state docs describe the drop; the owner decides if it is wanted | M `an_edit_is_still_there_after_a_chat_switch` | `ui/chat_ui_state.rs:822` | `history/history_widget.cpp:2569` (`setLocalEditDraft`) |
| 4 | High | A group message starting "@name hello" opens a panel saying "@name doesn't support inline mode" | P `a_message_that_starts_with_a_persons_name_opens_no_bot_panel` | `ui/inline_mode.rs:102` | `history/history_widget.cpp:2222` shows nothing |
| 5 | Medium | Ctrl/Cmd+Enter (with Enter set to send) joins "one" and "two" instead of breaking the line | S `ctrl_enter_breaks_the_line_when_enter_sends` | `ui/appearance/mod.rs:363`, `ui/composer_events.rs:115` | `lib_ui ui/widgets/fields/input_field.cpp:4622` |
| 6 | Medium | Type "@bob", press Enter before the answer arrives: Alice is mentioned | P `enter_never_mentions_someone_the_typed_name_does_not_match` | `ui/composer/mod.rs:824` shows the older query's members unfiltered | `chat_helpers/field_autocomplete.cpp:385` |
| 7 | Medium | Bot chat: "/st", Esc, Enter sends `/start` | P `enter_after_escape_sends_the_typed_command` | `ui/composer/command_menu.rs:159` keeps no dismissed state; Enter path `ui/composer_events.rs:131` (mechanism inferred) | `chat_helpers/field_autocomplete.cpp:1067` |
| 8 | Medium | Group bot keyboard button sends a plain message, not a reply, so the bot can ignore it | P `a_keyboard_press_in_a_group_replies_to_the_bots_message` | `ui/custom_keyboard.rs:186` to `ui/entity_links.rs:275` pass no reply | `history/history_widget.cpp:7139` |
| 9 | Medium | Viewer Save before the large photo arrives writes the 320 px copy and says "saved" | V `save_does_not_write_the_thumbnail_as_the_photo` | `media_viewer/items.rs:98`, `ui/message_media/mod.rs:108` | `media/view/media_view_overlay_widget.cpp:3496` waits for the large size |
| 10 | Medium | Open another chat while recording voice: the recording is thrown away, no question | P `opening_another_chat_does_not_throw_a_recording_away` | `ui/chat_ui_state.rs:835` | `history/history_widget.cpp:7873` asks |
| 11 | Medium | Press the round mic button again while recording: nothing happens | P `the_microphone_pressed_again_sends_the_recording` | `ui/send_button_ui.rs:172`, `ui/recording.rs:104` | `history/view/controls/history_view_voice_record_bar.cpp:3828` sends |
| 12 | Medium | Slow mode: a second message sent while the first is pending leaves the box and gets refused | S `slow_mode_holds_a_second_message_while_the_first_is_sent` | `ui/chat.rs:32` looks only at the server timer | `history/history_widget.cpp:10123` |
| 13 | Medium | Forum topic: an inline bot result (GIF, etc.) goes to General and loses the reply | P `an_inline_result_goes_to_the_open_topic_and_the_reply` | `ui/inline_mode.rs:481` passes neither | `history/history_widget.cpp:2283` |
| 14 | Medium | Channel set to post silently: stickers notify everyone | P `a_silent_channels_sticker_is_silent` | `ui/composer_ui/send_sticker_pick.rs:9` | `api/api_sending.cpp:149` |
| 15 | Medium-low | Emoji button while recording discards the recording | P `the_emoji_button_does_not_throw_a_recording_away` | `ui/media_panel/mod.rs:313` | `history/view/controls/history_view_voice_record_bar.cpp:4084` |
| 16 | Medium-low | Group owner has no text box in a topic where members may not write | S `an_owner_writes_in_a_topic_where_members_may_not` | `ui/conversation/mod.rs:361` | `data/data_chat_participant_status.cpp:287` |
| 17 | Low-medium | Group owner has no text box in a closed topic | S `an_owner_writes_in_a_closed_topic` | `ui/conversation/mod.rs:361` | `data/data_chat_participant_status.cpp:227` |
| 18 | Low-medium | Forum "view as messages": typed text is lost after a chat switch | S `text_typed_in_a_forums_all_view_survives_a_chat_switch` | draft slot, `ui/drafts.rs:43` (not traced further) | `history/history_widget.cpp:2543` |
| 19 | Low | A refused scheduled message still reads "scheduled for …" | S `a_refused_scheduled_message_does_not_look_scheduled` | `ui/scheduled.rs:43` ignores the send state | failed mark on the row (see note) |
| 20 | Low | Scheduling is refused during a slow-mode wait | S `a_message_is_scheduled_during_the_slow_mode_wait` | `ui/composer/mod.rs:503` | `history/history_widget.cpp:6254` |
| 21 | Low | Edit a message while recording, send: the edited text becomes the voice caption | P `an_edited_message_does_not_become_the_voice_messages_caption` | `ui/recording_send.rs:141` takes the composer | `history/history_widget.cpp:2419` |
| 22 | Low | "Send with Ctrl+Enter": Enter adds a newline instead of picking the mention | P `enter_picks_a_mention_when_ctrl_enter_sends` | `ui/composer_events.rs:117` gates picks on the send key | `chat_helpers/field_autocomplete.cpp:1075` |
| 23 | Low | Editing a message that becomes "@gif cats" runs the inline bot | P `an_edited_message_runs_no_inline_query` | `ui/inline_mode.rs:142` | `history/history_widget.cpp:2217` |
| 24 | Low | Esc leaves the recent inline bots list open over a lone "@" | P `escape_closes_the_recent_bots_of_a_lone_at_sign` | `ui/composer/mod.rs:824`, `ui/window_keys.rs:173` | `chat_helpers/field_autocomplete.cpp:954` |
| 25 | Low | Command list keeps the old highlight after the filter changes | P `a_narrowed_command_list_highlights_its_first_row` | `ui/composer/command_menu.rs:74` | `chat_helpers/field_autocomplete.cpp:942` |
| 26 | Low | Editing, type an emoji at the end: sticker suggestions appear; picking one sends it mid-edit | P `an_edited_message_offers_no_stickers` (proves the row shows) | `ui/stickers_ui.rs:154` | `chat_helpers/field_autocomplete.cpp:2134` suggests only for a lone emoji |
| 27 | Low | Recording hits its time limit while "Discard?" is open: it is sent | P `the_time_limit_does_not_send_what_the_user_is_discarding` | `ui/chat_window/recording.rs:48` | `history/view/controls/history_view_voice_record_bar.cpp:4084` |

Note on 19: the Telegram Desktop side (a red failed mark on the row) comes from general message rendering and was not pinned to a line.

## Every control

How checked: **new** = task test on this branch; **suite** = covered by existing tests that passed; **read** = source only; **not run** = I did not check it.

| Control | Task tried | What Quill did | Telegram Desktop | How checked | Verdict |
|---|---|---|---|---|---|
| Send button | caption + file, then look at drafts | draft left (#1) | history_widget.cpp:6244 | new | broken |
| Enter / Ctrl+Enter | break a line | #5 | input_field.cpp:4622 | new | broken |
| Long text | send over the limit | splits | history_widget.cpp:6244 | suite | same |
| Send options: silent | silent channel, send sticker | #14 (text is silent) | api_sending.cpp:149 | new + suite | broken |
| Send options: schedule | during slow wait; refused | #19, #20 | history_widget.cpp:6254 | new | broken |
| Send options: when online | open and send | no probe | history_widget.cpp:5827 | read | not run |
| Send options: effects | pick and send | covered | history_widget.cpp:5827 | suite | same |
| Send as | pick sender | covered lightly | history_widget.cpp:1055 | suite | same |
| Scheduled list: send now, reschedule, edit, delete | refused row | #19 | history_widget.cpp:5827 | new + suite | broken (row state), rest same |
| Slow mode button | second send while pending | #12 | history_widget.cpp:10123 | new | broken |
| Failed message: resend / delete | resend from menu | resends | history_view_context_menu.cpp:699 | suite | same |
| Join / Start / Unblock bar | comments as non-member | #2 (others fine) | data_chat_participant_status.cpp:276 | new + suite | broken |
| Text box in topics | owner, restricted or closed | #16, #17 | data_chat_participant_status.cpp:227 | new | broken |
| Drafts | switch chats, forum all view | #1, #18; ordinary chats keep text | history_widget.cpp:2543 | new + suite | broken |
| Formatting: menu, shortcuts, markdown, code language | format and send or edit | covered; edit formatting fixed in #1727 | message_field.cpp:149 | suite | same |
| Spoiler formatting | apply | covered | message_field.cpp:149 | suite | same |
| Undo / redo in box | after paste and format | covered | input_field.cpp | suite | same |
| Link box (add, edit, remove) | add to selection | covered | message_field.cpp:149 | suite | same |
| Link preview above box and its options | toggle, move above | covered | history_widget.cpp:2763 | suite | same |
| Custom emoji in text | insert, send | covered | message_field.cpp:149 | suite | same |
| Paste text / image / files | paste into box | images and files attach; on Linux a lone path of an existing file attaches the file (on purpose, `ui/clipboard_files.rs:88`) | history_widget.cpp:8473 | read + suite | different |
| Drag and drop | drop files, drop while editing | zones, one file when editing | history_widget.cpp:8469 | suite | same |
| Attach: photo or video, file | pick, switch chats while picker open | files stay with the chat they were picked in | history_widget.cpp:6943 | read + suite | same |
| Attach: poll, checklist, contact, location, dice, attach bots, round video | open each | not probed | history_widget.cpp:6943 | not run | not run |
| Send box: caption, add, cancel, send | cancel, resend | caption returns to box | send_files_box.cpp:2982 | suite | same |
| Send box: compress, as file, group, spoiler, price, cover, edit image | toggle then send | covered | send_files_box.cpp:2292 | suite | same |
| Emoji panel (tabs, search, recent) | insert while editing, while recording | #15 | tabbed_selector.cpp:485 | new + suite | broken (recording only) |
| Sticker panel, favorites, its menu | send in silent channel | #14 | stickers_list_widget.cpp:3071 | new + suite | broken |
| GIF panel, its menu | pick, reply | covered; silent channel not probed | gifs_list_widget.cpp:387 | suite | same |
| Sticker suggestions by emoji | while editing | #26 | field_autocomplete.cpp:2134 | new | broken |
| `:word` and hashtag suggestions | type, Enter | covered | field_autocomplete.cpp:1039 | suite | same |
| Mention list | Enter early; Ctrl+Enter mode | #6, #22 | field_autocomplete.cpp:1075 | new | broken |
| Command list and bot menu button | Esc then Enter; refilter | #7, #25 | field_autocomplete.cpp:954 | new | broken |
| Inline bots | topic, reply, edit, "@name", Esc | #4, #13, #23, #24 | history_widget.cpp:2222 | new | broken |
| Bot keyboard buttons | press with text typed; press in group | typed text kept; #8 | history_widget.cpp:7122 | new | broken |
| Voice: record, lock, cancel, send, mic | switch chat, mic again, edit, limit | #10, #11, #21, #27 | history_view_voice_record_bar.cpp:3120 | new | broken |
| Voice: pause, listen, view once | pause and send | covered | history_view_voice_record_bar.cpp:672 | suite | same |
| Video message recording | same paths as voice | shares the discard paths; not probed separately | history_view_voice_record_bar.cpp:3120 | suite | not run for switch cases |
| Menu: Reply, Quote & Reply, double-click | reply, switch chats | reply kept | history_view_context_menu.cpp:849 | new + suite | same |
| Menu: Reply in another chat | pick a chat | covered | history_view_context_menu.cpp:849 | suite | same |
| Menu: Reply to task / option, timecode | open on item | covered | history_view_context_menu.cpp:1896 | suite | same |
| Menu: Edit (and Up key) | Up in empty box; switch chats | Up edits; #3 | history_view_context_menu.cpp:959 | new | broken (switch) |
| Edit: Save, cancel, replace media | save, Esc | covered; fixed items in #1727 | history_widget.cpp:5916 | suite | same |
| Ctrl/Cmd+Up, Down | reply to previous | replies | history_widget.cpp:10042 | new | same |
| Menu: Pin / Unpin | pin, unpin from menu | covered | history_view_context_menu.cpp:1050 | suite | same |
| Menu: Copy text, selected text, link, image, phone | copy | covered; hidden in protected chats | history_view_context_menu.cpp:1919 | suite | same |
| Menu: Copy message link, game link, option link | copy | covered | history_view_context_menu.cpp:1668 | suite | same |
| Menu: Forward + forward box + forward bar | forward, leave chat | bar follows its chat | history_view_context_menu.cpp:602 | suite | same |
| Menu: Delete + delete box | delete album, for everyone | covered | history_view_context_menu.cpp:3168 | suite | same |
| Menu: Cancel upload | while sending | covered | history_view_context_menu.cpp:1187 | read | same |
| Menu: Translate, translate selected | open | covered | history_view_context_menu.cpp:2013 | suite | same |
| Menu: Report | report one, album | covered | history_view_context_menu.cpp:3151 | suite | same |
| Menu: Select, Select up to | select, switch chats | selection ends with the chat | history_view_context_menu.cpp:1325 | read + suite | same |
| Menu: Save as, Show in folder, sticker/GIF/sound save | Save as before download | says "choose Save As again"; Telegram asks for the place at once | history_view_context_menu.cpp:516 | read | different |
| Menu: Stop poll, Retract vote, Poll stats, Statistics | open | covered or not probed | history_view_context_menu.cpp:2518 | suite | same |
| Menu: View comments / replies | open thread | opens | history_view_context_menu.cpp:918 | suite | same |
| Menu: Seen by, sent date, author, emoji packs, fact check, offer, block sender | open | not probed beyond the suite | history_view_context_menu.cpp:2651 | suite | not run |
| Selection bar: Forward, Delete, Cancel | select then act; Delete key, Esc | work | history_view_top_bar_widget.cpp:123 | new + suite | same |
| Selection bar: Copy as text (and Ctrl+C) | copy | copies | history_inner_widget.cpp:4486 | new | same |
| Selection bar: Download, Save, Save as HTML, Unpin, Report | act on selection | read only | history_inner_widget.cpp:4498 | read + suite | same |
| Drag to select, drag to chat | drag rows | covered | history_inner_widget.cpp | suite | same |
| Reactions: quick button, double-click, strip, full picker | react, again | covered (recent work #1713-#1725) | history_view_reactions_selector.cpp:994 | suite | same |
| Reaction chips, who reacted, paid reaction | toggle | covered; paid not probed | api_who_reacted.cpp:594 | suite | same |
| Down button | after jumping | fixed in #1727, not repeated | history_view_corner_buttons.cpp:307 | suite | same |
| Mention and reaction jump buttons, their menus | click, repeat | covered | history_view_corner_buttons.cpp:315 | suite | same |
| Reply quote click and return | jump and back | covered | history_widget.cpp:6859 | suite | same |
| Pinned bar: click, list, hide, unpin all | cycle, hide | covered | history_view_pinned_bar.cpp:229 | suite | same |
| Search in chat: field, Enter, older/newer, list | type, Enter twice | Enter jumps to the selected hit | history_view_compose_search.cpp:419 | read + suite | same |
| Search: from sender, calendar, hashtag, Esc | filter, close | covered | history_view_compose_search.cpp:710 | suite | same |
| Comment threads and topic navigation | open, write | #2 | data_chat_participant_status.cpp:276 | new + suite | broken |
| Message links | open | covered | history_widget.cpp:3476 | suite | same |
| Viewer: arrows, zoom, rotate, flip, keys | page and zoom | covered | media_view_overlay_widget.cpp:8443, 3098 | suite | same |
| Viewer: Save / Ctrl+S | before large photo | #9; video not yet local says "download first" instead of saving later | media_view_overlay_widget.cpp:3496 | new + read | broken |
| Viewer: Copy | copy photo | may copy the small size like #9 (read, not proven) | media_view_overlay_widget.cpp:4003 | read | not run |
| Viewer: Forward, Delete, Go to message, View all, Reply | act | covered; forward closes the viewer in both | media_view_overlay_widget.cpp:3815, 3834, 2325 | read + suite | same |
| Video: play, seek, speed, quality, full screen, PiP | control | covered | media_view_overlay_widget.cpp:5876, 6429, 6086 | suite | same |
| Voice / audio player bar: play, seek, speed, next, repeat | across chats | covered | media_player_widget.cpp:52-69, media_player_instance.cpp:1263 | suite | same |
| Transcribe | press | almost no coverage | history_view_transcribe_button.cpp:77 | not run | not run |
| Round video in chat | play | covered | media_player_instance.cpp:1298 | suite | same |
| Files: download, cancel, open, re-download | cancel, open deleted | covered | history_view_document.cpp:553 | suite | same |
| Albums | select, forward, delete whole or one | covered | history_view_context_menu.cpp:1325 | suite | same |
| GIF, spoiler, self-destruct media | reveal, play | covered (AV1 excluded) | history_view_context_menu.cpp:463 | suite | same |
