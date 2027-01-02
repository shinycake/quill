# Received voice messages turned into text on this device

As Telegram Desktop's `Speech::Transcriber` and `Api::Transcribes`
(`VoiceOnDevice`, `VoiceCloudInEffect`, `RecordedRoute`). The library, its
guard and its models are those of `dictation.md`.

## Who transcribes what

| Message | Without Premium | With Premium |
| --- | --- | --- |
| Voice message, received or own | this device, where Telegram offers the account the models; else the server with its free weekly count, as before | as chosen in Settings, Dictation; the server unless changed |
| Round video | the server, as before | the server |
| In a secret chat | no button; nothing leaves the device | the same |
| View-once or self-destructing | no button | the same |
| The server's text is there, also one the sender's app attached | that text; the button closes and opens it | the same |
| Not sent yet, or failed to send | nothing | nothing |

Telegram Desktop has no button in a secret chat or on a message that destroys
itself, whoever would do the work, although this device could. Quill follows.

Changing the setting, or Premium coming or ending, drops what was heard the
other way. Nothing of it is saved: after a restart the message is as before.

## One state per message

`session.media.transcripts` holds one `Transcript` per message: in line, being
heard, heard, or failed with the reason. Every window reads that value. A press
makes an `AskId`; an answer is taken only while the value waits for that very
press and the message still has the file that was pressed. The server's text or
its "pending" always comes first, and ends the work here, so the two never
write one message.

`DictationUi::hearing` is the line for the whole app. One message is heard at a
time. Dictation goes first: while someone speaks none begins, and the one begun
rests with its text and its model in memory (`Recognizer::hold`). A message is
heard no further once it is deleted or edited, no window shows its chat, or its
account leaves.

## The language

The person did not speak it, so the candidates are the language last dictated in
that chat and those that are downloaded. The one used is shown under the text;
another is one click away, and is downloaded if it is not there while others in
line go on. It is not remembered as the person's own language for the chat.

## Differences from Telegram Desktop

- It keeps one message and a second press replaces it; here they wait in line.
- It forgets a message whose file, model or recognition failed; here the message
  says what went wrong, with Retry where another try may end otherwise.
- It can find any of Telegram's languages and downloads it unasked; here a
  language that is not downloaded is offered when it was used in the chat or is
  picked. Among all languages detection errs too often (see `dictation.md`).
- No word can be clicked to play from there: that needs the times of the words,
  which Quill does not keep.

## Limits

A message of 81 minutes or more is refused, as there (`kMaxSamples`). One of ten
minutes takes 19 MB while it is heard. The file is decoded to the end before the
recognition starts.
