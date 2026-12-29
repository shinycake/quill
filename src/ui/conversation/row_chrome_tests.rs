//! Who a channel's post is from, and that your own keeps being yours.

use super::*;
// Not GPUI's, which the glob above brings.
use crate::ui::history_row::is_yours;
use quill::ids::AccountKey;
use quill::style::{OwnPost, PostLook, Shown};
use std::prelude::v1::test;

const CHANNEL: i64 = 13;

/// A channel with one post of yours, sent as `sender` (JSON).
fn channel(sender: &str) -> Session {
    let mut session = Session::new(AccountKey::primary(), Arc::new(MemorySink::new()));
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let seq = AtomicU64::new(session.last_seq);
    for json in [
        format!(
            r#"{{"@type":"updateNewChat","chat":{{"id":{CHANNEL},"title":"News","type":{{"@type":"chatTypeSupergroup","supergroup_id":3,"is_channel":true}},"unread_count":0}}}}"#
        ),
        format!(
            r#"{{"@type":"updateNewMessage","message":{{"id":5,"chat_id":{CHANNEL},{sender}"is_outgoing":true,"is_channel_post":true,"date":1790700000,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"A post","entities":[]}}}}}}}}"#
        ),
    ] {
        let update = copy_and_parse(&json, &seq, &sink);
        session.apply(update.expect("the update is read"));
    }
    session
}

fn chrome(session: &Session, posts: PostLook, message: &HistoryMessage) -> RowChrome {
    let inputs = ChromeInputs {
        session: Some(session),
        chat: session.chats.get(&CHANNEL),
        sender_name: "News",
        media_roots: &[],
        wide: false,
        posts,
        thread: None,
    };
    let spot = ChromeSpot {
        sender_changed: true,
        next_same_sender: false,
        with_headers: false,
    };
    inputs.chrome(message, spot)
}

fn post(session: &Session) -> &HistoryMessage {
    let post = session.loaded_message(ChatId(CHANNEL), MessageId(5));
    post.expect("the post")
}

#[test]
fn a_post_without_a_sender_has_the_channel_s_name() {
    let session = channel("");
    let received = HistoryMessage {
        is_outgoing: false,
        ..post(&session).clone()
    };
    assert_eq!(received.sender, None);
    let named = PostLook {
        own: OwnPost::Incoming,
        name: Shown::Shown,
    };
    let sender = chrome(&session, named, &received).sender.expect("a name");
    assert_eq!(sender.name, "News");
    let hidden = PostLook {
        name: Shown::Hidden,
        ..named
    };
    assert!(chrome(&session, hidden, &received).sender.is_none());
}

/// A post sent as the channel and one sent under your own name.
#[test]
fn a_post_drawn_as_received_is_known_as_yours() {
    let look = PostLook {
        own: OwnPost::Incoming,
        name: Shown::Shown,
    };
    for sender in [
        r#""sender_id":{"@type":"messageSenderChat","chat_id":13},"#,
        r#""sender_id":{"@type":"messageSenderUser","user_id":77},"#,
    ] {
        let session = channel(sender);
        let post = post(&session);
        let drawn = chrome(&session, look, post);
        let drawn = drawn.drawn(std::slice::from_ref(post));
        let drawn = drawn.first().expect("the post");
        assert!(!drawn.is_outgoing, "{sender}");
        assert!(is_yours(drawn, Some(&session)), "{sender}");
        // Someone else's stays theirs.
        let theirs = HistoryMessage {
            id: MessageId(6),
            ..drawn.clone()
        };
        assert!(!is_yours(&theirs, Some(&session)), "{sender}");
    }
}
