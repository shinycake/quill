# Free messages links, and the topic chooser on direct messages rows

Parity items `paid-messages-free-links` and `chatlist-drop-forum-topic`.
Builds on `peer-qr-box.md`, `codex-paid-messages.md`,
`channel-direct-messages.md` and `drop-forum-topic-chooser.md`.

## Free messages links

### What TDLib 1.8.73 has

From `schema/td_api.tl` (commit `61f2c63`):

- `getUserLink remove_messages_fee return_permanent_link
  revoke_previous_links = UserLink` and `userLink url expires_in
  can_get_permanent_link` make a link.
- `internalLinkTypePublicChat`, `internalLinkTypeUserPhoneNumber` and
  `internalLinkTypeUserToken` carry `unpaid_messages_token`. In the link text
  it is the `free=` parameter (`get_url_query_unpaid_messages_token` in
  TDLib's `LinkManager.cpp`; the schema does not name it).
- `applyUnpaidMessagesToken user_id token = Ok` applies it, and
  `searchUserByToken token = User` finds the user of `t.me/contact/<token>`.
- `messageUnpaidMessagesAllowedByLink = MessageContent` precedes the first
  message sent that way.

Nothing the parity item asks for is missing from the schema.

### What Telegram Desktop does

- `ApplyNoPaidToken` (`window_no_paid_token.cpp`): once a link's user is
  found, the token is sent before the chat opens. The chat opens after the
  answer or the error. Yourself, bots and chats that are not a user's skip it.
- A success toasts "You can now message {user} for free." when a price went
  away. An error toasts why.
- Links are made only in your own QR code box (`SetupFreeCodes`).

### What Quill does

- A link with `free=` skips the local fast path and goes to
  `getInternalLinkType`. `t.me/contact/<token>` opens the user's chat. It
  used to open in the browser.
- The deep-link flow has one more stage, `ApplyingUnpaidToken`, which holds
  its `RequestId`. The answer and the error both lead to `ChatReady`. The
  stage goes with the flow, so an account switch or a newer flow drops a late
  answer.
- After the `ok`, the price held for the user is dropped and
  `canSendMessageToUser` is asked again. An ask that was already out is
  ignored, because it was sent before the change.
- The service message uses Telegram Desktop's two lines, one for the person
  who used the link and one for its owner.
- Making a link already existed: the pill in your own QR code box makes a
  temporary or permanent link, resets it and restores the fee. Settings >
  Privacy > Messages now has a "Free messages link" row that opens that box
  while messages cost Stars.

### Deviations

- The success toast shows unless writing was already known to be free. Quill
  often does not know the price before the chat opens, and Telegram Desktop
  reads it from the user object.
- A link opened by an agent's step does not apply the token: that would
  change something of the user's account that the step did not ask about.
- Telegram Desktop has no row in the Messages privacy box. Quill's points at
  the one place where links are made, rather than being a second editor.

## The topic chooser on direct messages rows

The chooser covered forums only. A drop on the direct messages a channel's
administrator reads showed a note asking to open them first.

- The chooser now lists the people writing to the channel, in the order of
  the conversation tabs, with the same search (`ChooseSublistBoxController`).
  Picking one opens the direct messages in that conversation. Files wait in
  its composer and messages wait in the forward bar.
- The topic is a `TopicId` from the chooser to the request: in `TopicChoice`,
  `ChatOpen` and `ForwardDraft`. A forward into a conversation carries
  `messageTopicDirectMessages`, bound when it is picked.
- The list pages like the forum's: the next page is asked for as the end
  nears the view. A failed first page shows the error line with Retry.
- A writer's direct messages are still an ordinary chat and take the drop at
  once.

### Drops after a key press

GPUI hovers nothing while the last input was a key press, and a window sees
no mouse move while a file is dragged in from another app. A file dropped
right after typing, or after Escape closed the chooser, reached no drop
target at all. `third_party/gpui` now counts file drag events as pointer
input. This applies to every place that takes files.

## Not verified

- A real token: no live account was used, so the server's side of
  `applyUnpaidMessagesToken` and `getUserLink` is covered by driver tests
  with TDLib's JSON shapes.
- A file drag from a real macOS, Windows or Linux file manager. The tests
  send GPUI's own file drop events.
