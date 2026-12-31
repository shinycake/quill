use crate::ids::{ChatId, MessageId, RequestId};
use crate::telegram::envelope::ReactionType;
use crate::telegram::requests::{
    add_profile_audio, delete_chat_messages_by_sender, get_message_added_reactions,
    get_message_read_date, get_message_viewers, report_chat_messages, report_supergroup_spam,
};
use serde_json::Value;

fn parse(json: &str) -> Value {
    serde_json::from_str(json).unwrap()
}

#[test]
fn report_chat_messages_carries_ids_option_and_text() {
    let value = parse(&report_chat_messages(
        RequestId(5),
        ChatId(-100),
        "b3B0",
        &[MessageId(7), MessageId(8)],
        "details",
    ));
    assert_eq!(value["@type"], "reportChat");
    assert_eq!(value["chat_id"], -100);
    assert_eq!(value["option_id"], "b3B0");
    assert_eq!(value["message_ids"], serde_json::json!([7, 8]));
    assert_eq!(value["text"], "details");
    // The first call has an empty option id, as the schema documents.
    let first = parse(&report_chat_messages(
        RequestId(6),
        ChatId(1),
        "",
        &[MessageId(1)],
        "",
    ));
    assert_eq!(first["option_id"], "");
}

#[test]
fn audience_requests_match_the_schema() {
    let viewers = parse(&get_message_viewers(RequestId(1), ChatId(2), MessageId(3)));
    assert_eq!(viewers["@type"], "getMessageViewers");
    assert_eq!(viewers["message_id"], 3);
    let read = parse(&get_message_read_date(
        RequestId(1),
        ChatId(2),
        MessageId(3),
    ));
    assert_eq!(read["@type"], "getMessageReadDate");
    let all = parse(&get_message_added_reactions(
        RequestId(1),
        ChatId(2),
        MessageId(3),
        None,
        "",
        50,
    ));
    assert_eq!(all["@type"], "getMessageAddedReactions");
    assert!(all["reaction_type"].is_null());
    assert_eq!(all["limit"], 50);
    let one = parse(&get_message_added_reactions(
        RequestId(1),
        ChatId(2),
        MessageId(3),
        Some(&ReactionType::emoji("👍")),
        "next",
        10,
    ));
    assert_eq!(one["reaction_type"]["@type"], "reactionTypeEmoji");
    assert_eq!(one["offset"], "next");
}

#[test]
fn moderation_requests_match_the_schema() {
    let delete = parse(&delete_chat_messages_by_sender(
        RequestId(1),
        ChatId(-100),
        &crate::telegram::requests::MessageSenderRef::User(42),
    ));
    assert_eq!(delete["@type"], "deleteChatMessagesBySender");
    assert_eq!(delete["sender_id"]["@type"], "messageSenderUser");
    assert_eq!(delete["sender_id"]["user_id"], 42);
    let spam = parse(&report_supergroup_spam(RequestId(2), 9, &[MessageId(4)]));
    assert_eq!(spam["@type"], "reportSupergroupSpam");
    assert_eq!(spam["supergroup_id"], 9);
    assert_eq!(spam["message_ids"], serde_json::json!([4]));
}

#[test]
fn member_moderation_requests_match_the_schema() {
    let reactions = parse(
        &crate::telegram::requests::delete_message_reactions_from_sender(
            RequestId(1),
            ChatId(-100),
            MessageId(9),
            &serde_json::json!({ "@type": "messageSenderUser", "user_id": 5 }),
        ),
    );
    assert_eq!(reactions["@type"], "deleteMessageReactionsFromSender");
    assert_eq!(reactions["message_id"], 9);
    assert_eq!(reactions["sender_id"]["user_id"], 5);
    let ban = parse(&crate::telegram::requests::ban_chat_member(
        RequestId(2),
        -100,
        5,
        0,
        false,
    ));
    assert_eq!(ban["@type"], "banChatMember");
    assert_eq!(ban["member_id"]["@type"], "messageSenderUser");
    assert_eq!(ban["revoke_messages"], false);
    let can = parse(&crate::telegram::requests::can_transfer_ownership(
        RequestId(3),
    ));
    assert_eq!(can["@type"], "canTransferOwnership");
    let owner = parse(&crate::telegram::requests::get_chat_owner_after_leaving(
        RequestId(4),
        -100,
    ));
    assert_eq!(owner["@type"], "getChatOwnerAfterLeaving");
    let transfer = parse(&crate::telegram::requests::transfer_chat_ownership(
        RequestId(5),
        -100,
        7,
        "hunter2",
    ));
    assert_eq!(transfer["@type"], "transferChatOwnership");
    assert_eq!(transfer["user_id"], 7);
    assert_eq!(transfer["password"], "hunter2");
}

#[test]
fn profile_audio_is_sent_by_file_id() {
    let value = parse(&add_profile_audio(RequestId(3), 12, 200, "Song", "Artist"));
    assert_eq!(value["@type"], "addProfileAudio");
    assert_eq!(value["audio"]["@type"], "inputAudio");
    assert_eq!(value["audio"]["audio"]["@type"], "inputFileId");
    assert_eq!(value["audio"]["audio"]["id"], 12);
    assert_eq!(value["audio"]["performer"], "Artist");
}

#[test]
fn a_chat_report_sends_no_message_ids() {
    let value = parse(&report_chat_messages(
        RequestId(9),
        ChatId(-100),
        "",
        &[],
        "",
    ));
    assert_eq!(value["@type"], "reportChat");
    assert_eq!(value["message_ids"], serde_json::json!([]));
    assert_eq!(value["option_id"], "");
}

#[test]
fn read_all_markers_name_the_right_request() {
    use crate::telegram::requests::{read_all_chat_markers, read_all_chat_poll_votes};
    let mentions = parse(&read_all_chat_markers(RequestId(1), ChatId(4), false));
    assert_eq!(mentions["@type"], "readAllChatMentions");
    assert_eq!(mentions["chat_id"], 4);
    let reactions = parse(&read_all_chat_markers(RequestId(2), ChatId(4), true));
    assert_eq!(reactions["@type"], "readAllChatReactions");
    let votes = parse(&read_all_chat_poll_votes(RequestId(3), ChatId(4)));
    assert_eq!(votes["@type"], "readAllChatPollVotes");
    assert_eq!(votes["chat_id"], 4);
}

#[test]
fn poll_option_and_author_requests_match_the_schema() {
    use crate::telegram::requests::{
        delete_poll_option, get_message_author, get_poll_option_properties,
    };
    let author = parse(&get_message_author(RequestId(1), ChatId(-5), MessageId(9)));
    assert_eq!(author["@type"], "getMessageAuthor");
    assert_eq!(author["chat_id"], -5);
    assert_eq!(author["message_id"], 9);
    let props = parse(&get_poll_option_properties(
        RequestId(2),
        ChatId(-5),
        MessageId(9),
        "AQ==",
    ));
    assert_eq!(props["@type"], "getPollOptionProperties");
    assert_eq!(props["poll_option_id"], "AQ==");
    let delete = parse(&delete_poll_option(
        RequestId(3),
        ChatId(-5),
        MessageId(9),
        "AQ==",
    ));
    assert_eq!(delete["@type"], "deletePollOption");
    assert_eq!(delete["option_id"], "AQ==");
}

#[test]
fn a_reply_to_a_task_or_option_names_it_on_the_wire() {
    use crate::composer::SendOptions;
    use crate::composer::{ComposerReplyTo, ReplyItem};
    use crate::telegram::requests::send_text;
    let send = |item: ReplyItem| {
        let reply = ComposerReplyTo::new(ChatId(7), MessageId(9))
            .to_item(item)
            .send_target(ChatId(7));
        parse(&send_text(
            RequestId(1),
            ChatId(7),
            None,
            "hi",
            reply,
            &SendOptions::default(),
        ))
    };
    let task = send(ReplyItem::Task(4));
    assert_eq!(task["reply_to"]["checklist_task_id"], 4);
    assert_eq!(task["reply_to"]["poll_option_id"], "");
    assert_eq!(task["reply_to"]["message_id"], 9);
    let option = send(ReplyItem::PollOption("AQ==".into()));
    assert_eq!(option["reply_to"]["poll_option_id"], "AQ==");
    assert_eq!(option["reply_to"]["checklist_task_id"], 0);
    let plain = send(ReplyItem::Message);
    assert_eq!(plain["reply_to"]["checklist_task_id"], 0);
    assert_eq!(plain["reply_to"]["poll_option_id"], "");
}
