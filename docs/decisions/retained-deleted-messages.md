# Retained deleted messages

Quill keeps a display copy of an ordinary, already loaded message when TDLib
reports its permanent deletion. The copy appears with a red highlight in its
original chat, topic or thread. Live history still receives the deletion.
Messages never loaded by Quill cannot be recovered. Secret chats, messages in
unknown chat types, self-destructing, auto-deleting and ephemeral messages are
excluded.

The account's `retained-deletions.bin` contains authenticated, encrypted
snapshots. Its key is derived from the account database key using HKDF-SHA-256
with a separate context. XChaCha20-Poly1305 uses a fresh nonce per write and
binds the Telegram user ID as associated data. The file is opened only after
the account owner is confirmed. Logout and account removal remove the file
and invalidate queued writes. An unreadable or incompatible file is left
untouched. Files larger than 16 MiB are rejected.

Writes run on an account-owned worker and use atomic, synced replacement.
Snapshots include message metadata and media references. Media availability
after restart depends on TDLib's local cache. The store does not copy media
files or download deleted content. The version marker in the file and key
context must change when the serialized format becomes incompatible.
