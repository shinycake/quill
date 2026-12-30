//! Bounded session cache tests (`perf/bounded-session-caches`).
use super::common::{AtomicU64, apply_json, session, tray_json};
use super::*;
use crate::ids::FileId;
use crate::state::fetch::Fetch;
use crate::story_page::{ArchivedStories, ChatPageStories};
use crate::telegram::envelope::{
    MessageSender, ParsedStory, ServiceAction, StoryContentView, StoryInteractionKind,
    StoryInteractionView,
};

fn msg_with_sender(chat: i64, id: i64, sender_user: Option<i64>) -> ParsedMessage {
    ParsedMessage {
        sender: sender_user.map(|user_id| MessageSender::User { user_id }),
        id: MessageId(id),
        chat_id: ChatId(chat),
        date: id as i32,
        is_outgoing: false,
        is_pinned: false,
        ephemeral: None,
        media_album_id: 0,
        author_signature: None,
        scheduling_state: None,
        send_state: Default::default(),
        content: MessageContent::Text("hi".into()),
        files: Vec::new(),
        reply_to: None,
        forward_info: None,
        extras: Default::default(),
        interaction_info: None,
        reply_markup: None,
        self_destruct: None,
        auto_delete: None,
    }
}

fn dummy_story(poster_chat_id: i64, id: i32) -> ParsedStory {
    ParsedStory {
        id,
        poster_chat_id,
        date: id,
        content: StoryContentView::Unsupported,
        caption: String::new(),
        caption_entities: Vec::new(),
        chosen_reaction: None,
        interaction_info: None,
        can_be_deleted: false,
        can_be_replied: false,
        can_get_interactions: false,
        can_be_edited: false,
        can_set_privacy_settings: false,
        can_be_forwarded: false,
        is_edited: false,
        repost_info: None,
        privacy_settings: None,
        area_link_url: None,
        area_reaction_emojis: Vec::new(),
        can_be_added_to_album: false,
        is_posted_to_chat_page: false,
        can_toggle_is_posted_to_chat_page: false,
        can_get_statistics: false,
        music: None,
        areas: Vec::new(),
    }
}

fn update_story_json(poster_chat_id: i64, id: i32) -> String {
    format!(
        r#"{{"@type":"updateStory","story":{{"@type":"story","id":{id},"poster_chat_id":{poster_chat_id},"date":{id},"content":{{"@type":"storyContentUnsupported"}},"caption":{{"@type":"formattedText","text":"","entities":[]}}}}}}"#
    )
}

fn media_item(id: i64) -> SharedMediaItem {
    SharedMediaItem {
        message_id: MessageId(id),
        glyph: "🖼",
        label: format!("photo-{id}"),
        message: Some(Box::new(history_message(
            msg_with_sender(10, id, None),
            false,
        ))),
        date: id as i32,
        action: SharedMediaAction::Message,
        visual: SharedMediaVisual::None,
        meta: SharedMediaMeta::None,
        file: FileId(id as i32),
    }
}

#[test]
fn shared_media_accept_more_deduplicates_without_truncating() {
    let mut gallery = SharedMediaState::default();
    let chat = ChatId(10);
    gallery.open_for(chat);

    let first_req = RequestId(1);
    gallery.begin_fetch(SharedMediaTab::Media, first_req);
    // Page 1: ids 1201..=1800 (600 items).
    let first_page: Vec<SharedMediaItem> = (1201..=1800).rev().map(media_item).collect();
    gallery.accept(
        chat,
        SharedMediaTab::Media,
        first_req,
        first_page,
        2400,
        MessageId(1201),
    );

    let second_req = RequestId(2);
    assert!(gallery.begin_fetch_more(SharedMediaTab::Media, second_req));
    // Page 2: overlaps 1201..=1250, has an internal duplicate (900), and adds 601..=1200 (600 new).
    let mut second_page: Vec<SharedMediaItem> = (601..=1250).rev().map(media_item).collect();
    second_page.push(media_item(900));
    gallery.accept_more(
        chat,
        SharedMediaTab::Media,
        second_req,
        second_page,
        2400,
        MessageId(601),
    );

    let third_req = RequestId(3);
    assert!(gallery.begin_fetch_more(SharedMediaTab::Media, third_req));
    // Page 3: overlaps 601..=650 and adds 1..=600 (600 new items; total 1800 unique).
    let third_page: Vec<SharedMediaItem> = (1..=650).rev().map(media_item).collect();
    gallery.accept_more(
        chat,
        SharedMediaTab::Media,
        third_req,
        third_page,
        2400,
        MessageId(1),
    );

    let tab = gallery.tab_at(SharedMediaTab::Media).expect("media tab");
    assert_eq!(
        tab.items.len(),
        1800,
        "O(1) dedup drops overlapping duplicates without truncating loaded pages"
    );
    assert_eq!(
        tab.items.first().map(|i| i.message_id),
        Some(MessageId(1800))
    );
    assert_eq!(tab.items.last().map(|i| i.message_id), Some(MessageId(1)));
    assert_eq!(tab.next_from, MessageId(1));
    assert!(tab.can_load_more());
    assert!(tab.more_askable());
    assert!(
        tab.items.iter().all(|item| item.message.is_some()),
        "every loaded gallery item keeps its full HistoryMessage"
    );
}

#[test]
fn production_write_paths_bound_supergroup_full_info_previews_invites_and_poll_voters() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(1);

    // 1. Real SupergroupFullInfo + UpdateSupergroupFullInfo envelopes:
    // keep the open chat's supergroup alive while bounding at SUPERGROUP_FULL_INFOS_CAP.
    let active_sg = 1001_i64;
    apply_json(
        &mut session,
        &seq,
        &sink,
        &format!(
            r#"{{"@type":"updateNewChat","chat":{{"id":{active_sg},"title":"Open SG","type":{{"@type":"chatTypeSupergroup","supergroup_id":{active_sg},"is_channel":false}},"unread_count":0}}}}"#
        ),
    );
    session.open_chat(ChatId(active_sg));
    let full_req = session.request_for_supergroup(RequestPurpose::GetSupergroupFullInfo, active_sg);
    apply_json(
        &mut session,
        &seq,
        &sink,
        &format!(
            r#"{{"@type":"supergroupFullInfo","@extra":"{}","description":"open chat","member_count":42}}"#,
            full_req.0
        ),
    );
    assert!(session.supergroup_full_info(active_sg).is_some());

    let extra_sgs = SUPERGROUP_FULL_INFOS_CAP as i64 + 40;
    for offset in 1..=extra_sgs {
        let sg_id = 2000 + offset;
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateSupergroupFullInfo","supergroup_id":{sg_id},"supergroup_full_info":{{"@type":"supergroupFullInfo","description":"sg {sg_id}","member_count":10}}}}"#
            ),
        );
    }
    assert_eq!(
        session.groups.supergroup_full_infos.len(),
        SUPERGROUP_FULL_INFOS_CAP
    );
    assert!(
        session.supergroup_full_info(active_sg).is_some(),
        "open chat supergroup full info survives updateSupergroupFullInfo storm"
    );
    assert!(
        session.supergroup_full_info(2001).is_none(),
        "oldest unprotected supergroup evicted"
    );
    assert!(
        session.supergroup_full_info(2000 + extra_sgs).is_some(),
        "newest supergroup retained"
    );

    // 2. Real GetChatPreview path (entry().or_default() + messages answer):
    // evicts oldest settled preview while preserving in-flight Loading previews.
    for cid in [ChatId(3001), ChatId(3002)] {
        let req = session.request(RequestPurpose::GetChatPreview, Some(cid));
        session
            .chat_list
            .chat_preview_fetch
            .entry(cid)
            .or_default()
            .begin_with(req);
    }
    let total_settled_previews = CHAT_PREVIEW_CAP as i64 + 6;
    for i in 1..=total_settled_previews {
        let cid = ChatId(3002 + i);
        let req = session.request(RequestPurpose::GetChatPreview, Some(cid));
        session
            .chat_list
            .chat_preview_fetch
            .entry(cid)
            .or_default()
            .begin_with(req);
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"messages","@extra":"{}","messages":[{{"@type":"message","id":1,"chat_id":{},"is_outgoing":false,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"peek","entities":[]}}}}}}],"total_count":1}}"#,
                req.0, cid.0
            ),
        );
    }
    assert_eq!(
        session.chat_list.chat_preview_fetch.len(),
        CHAT_PREVIEW_CAP,
        "chat_preview_fetch stays bounded at CHAT_PREVIEW_CAP"
    );
    assert!(
        session.chat_list.chat_preview_fetch[&ChatId(3001)].is_loading(),
        "in-flight preview 3001 is not wiped"
    );
    assert!(
        session.chat_list.chat_preview_fetch[&ChatId(3002)].is_loading(),
        "in-flight preview 3002 is not wiped"
    );
    assert!(
        !session
            .chat_list
            .chat_preview_fetch
            .contains_key(&ChatId(3003)),
        "oldest settled preview evicted"
    );
    assert!(
        session
            .chat_list
            .chat_preview_fetch
            .contains_key(&ChatId(3002 + total_settled_previews)),
        "newest settled preview retained"
    );

    // 3. Real invite_links path (set_invite_links + chatInviteLinks answer):
    let inflight_invite_chat = 4001_i64;
    let inflight_req = session.request(
        RequestPurpose::GetChatInviteLinks,
        Some(ChatId(inflight_invite_chat)),
    );
    session
        .groups
        .set_invite_links(inflight_invite_chat, InviteLinkFetch::Loading(inflight_req));
    let invite_total = GROUP_ADMIN_CACHE_CAP as i64 + 10;
    for i in 1..=invite_total {
        let chat = 4001 + i;
        let req = session.request(RequestPurpose::GetChatInviteLinks, Some(ChatId(chat)));
        session
            .groups
            .set_invite_links(chat, InviteLinkFetch::Loading(req));
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"chatInviteLinks","@extra":"{}","total_count":0,"invite_links":[]}}"#,
                req.0
            ),
        );
    }
    assert_eq!(session.groups.invite_links.len(), GROUP_ADMIN_CACHE_CAP);
    assert!(
        matches!(
            session.groups.invite_links.get(&inflight_invite_chat),
            Some(InviteLinkFetch::Loading(_))
        ),
        "in-flight invite_links request survives cap"
    );
    assert!(
        !session.groups.invite_links.contains_key(&4002),
        "oldest settled invite_links entry evicted"
    );
    assert!(
        session
            .groups
            .invite_links
            .contains_key(&(4001 + invite_total)),
        "newest invite_links entry retained"
    );

    // 4. Real poll_voters path (GetPollVoters + messageSenders answer):
    for opt in 0..2_i32 {
        let key = (5000, 1, opt);
        let req = session.request(
            RequestPurpose::Messages(MessagesPurpose::GetPollVoters {
                chat_id: ChatId(5000),
                message_id: MessageId(1),
                option_id: opt,
                offset: 0,
            }),
            Some(ChatId(5000)),
        );
        session
            .messages
            .poll_voters
            .insert(key, PollVotersFetch::Loading(req));
    }
    let voters_total = POLL_VOTERS_CAP as i64 + 20;
    for msg_id in 2..=(voters_total + 1) {
        let key = (5000, msg_id, 0);
        let req = session.request(
            RequestPurpose::Messages(MessagesPurpose::GetPollVoters {
                chat_id: ChatId(5000),
                message_id: MessageId(msg_id),
                option_id: 0,
                offset: 0,
            }),
            Some(ChatId(5000)),
        );
        session
            .messages
            .poll_voters
            .insert(key, PollVotersFetch::Loading(req));
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"pollVoters","@extra":"{}","total_count":1,"voters":[{{"voter_id":{{"@type":"messageSenderUser","user_id":70}}}}]}}"#,
                req.0
            ),
        );
    }
    assert_eq!(session.messages.poll_voters.len(), POLL_VOTERS_CAP);
    assert!(
        matches!(
            session.messages.poll_voters.get(&(5000, 1, 0)),
            Some(PollVotersFetch::Loading(_))
        ),
        "in-flight poll_voters entry 0 survives cap"
    );
    assert!(
        matches!(
            session.messages.poll_voters.get(&(5000, 1, 1)),
            Some(PollVotersFetch::Loading(_))
        ),
        "in-flight poll_voters entry 1 survives cap"
    );
    assert!(
        !session.messages.poll_voters.contains_key(&(5000, 2, 0)),
        "oldest loaded poll_voters entry evicted"
    );
    assert!(
        session
            .messages
            .poll_voters
            .contains_key(&(5000, voters_total + 1, 0)),
        "newest loaded poll_voters entry retained"
    );
}

#[test]
fn story_cache_never_evicts_newly_inserted_story_and_protects_tray_and_shown_messages() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(1);

    // Open a chat whose shown messages reference two stories: a story card
    // (`ServiceAction::Story`) and a story reply (`MessageReplyTo::Story`).
    let open_chat = 777_i64;
    session.open_chat(ChatId(open_chat));
    let mut card_msg = msg_with_sender(open_chat, 1, None);
    card_msg.content = MessageContent::Action(Box::new(ServiceAction::Story {
        via_mention: false,
        poster_chat_id: 888,
        story_id: 7,
    }));
    session.upsert_message(card_msg, false);
    let mut reply_msg = msg_with_sender(open_chat, 2, None);
    reply_msg.reply_to = Some(MessageReplyTo::Story {
        poster_chat_id: ChatId(889),
        story_id: 8,
    });
    session.upsert_message(reply_msg, false);

    apply_json(&mut session, &seq, &sink, &update_story_json(888, 7));
    apply_json(&mut session, &seq, &sink, &update_story_json(889, 8));

    // Fill the active story tray with STORIES_CACHE_CAP (512) protected stories.
    let tray_ids: Vec<i32> = (1..=(STORIES_CACHE_CAP as i32)).collect();
    apply_json(
        &mut session,
        &seq,
        &sink,
        &tray_json(600, r#"{"@type":"storyListMain"}"#, 100, 0, &tray_ids),
    );
    for &sid in &tray_ids {
        apply_json(&mut session, &seq, &sink, &update_story_json(600, sid));
    }
    assert_eq!(
        session.stories.stories.len(),
        STORIES_CACHE_CAP + 2,
        "all 512 tray stories plus 2 shown-message stories stay cached"
    );

    // Deliver a brand-new unprotected story while all 514 cached stories are protected.
    // The newly inserted story MUST NOT self-evict (temporary overflow to 515).
    apply_json(&mut session, &seq, &sink, &update_story_json(9999, 1));
    assert_eq!(session.stories.stories.len(), STORIES_CACHE_CAP + 3);
    assert!(
        session.stories.stories.contains_key(&(9999, 1)),
        "newly inserted story must never be immediately evicted"
    );
    assert!(
        session.stories.stories.contains_key(&(888, 7)),
        "story card in shown message must survive"
    );
    assert!(
        session.stories.stories.contains_key(&(889, 8)),
        "story reply in shown message must survive"
    );
    assert!(
        session.stories.stories.contains_key(&(600, 1)),
        "active tray story must survive"
    );

    // Once the tray clears, the next insert trims back to STORIES_CACHE_CAP
    // while keeping shown-message stories and the newly arrived story.
    apply_json(
        &mut session,
        &seq,
        &sink,
        &tray_json(600, r#"{"@type":"storyListMain"}"#, 100, 0, &[]),
    );
    apply_json(&mut session, &seq, &sink, &update_story_json(9999, 2));
    assert_eq!(session.stories.stories.len(), STORIES_CACHE_CAP);
    assert!(
        !session.stories.stories.contains_key(&(600, 1)),
        "oldest unprotected story evicted after leaving tray"
    );
    assert!(
        session.stories.stories.contains_key(&(888, 7)),
        "shown story card survives trim"
    );
    assert!(
        session.stories.stories.contains_key(&(889, 8)),
        "shown story reply survives trim"
    );
    assert!(
        session.stories.stories.contains_key(&(9999, 2)),
        "newest story survives trim"
    );
}

#[test]
fn user_full_infos_computes_protected_users_lazily_only_on_eviction() {
    let mut infos = UserFullInfos::default();
    let mut calls = 0usize;

    // Below USER_FULL_INFOS_CAP: neither needs_eviction_for nor insert/answered
    // should build the protected user set.
    for uid in 1..=(USER_FULL_INFOS_CAP as i64) {
        assert!(!infos.needs_eviction_for(&uid));
        infos.insert_protecting_with(uid, UserFullInfoData::default(), || {
            calls += 1;
            |_: &i64| false
        });
    }
    assert_eq!(calls, 0, "below cap must never compute protected users");

    // Updating an already-present user at cap must NOT compute protected users.
    assert!(!infos.needs_eviction_for(&1));
    infos.insert_protecting_with(1, UserFullInfoData::default(), || {
        calls += 1;
        |_: &i64| false
    });
    infos.answered_protecting_with(2, None, UserFullInfoData::default(), || {
        calls += 1;
        |_: &i64| false
    });
    assert_eq!(
        calls, 0,
        "updating existing entries at cap must never compute protected users"
    );

    // Inserting a brand-new user at cap DOES trigger eviction and invokes
    // build_protected once, preserving protected user 3 and evicting unprotected 4.
    let newcomer = USER_FULL_INFOS_CAP as i64 + 1;
    assert!(infos.needs_eviction_for(&newcomer));
    infos.answered_protecting_with(newcomer, None, UserFullInfoData::default(), || {
        calls += 1;
        |id: &i64| *id == 3
    });
    assert_eq!(calls, 1, "new entry at cap invokes build_protected once");
    assert_eq!(infos.len(), USER_FULL_INFOS_CAP);
    assert!(infos.get(&3).is_some(), "protected user survives eviction");
    assert!(infos.get(&4).is_none(), "oldest unprotected user evicted");
    assert!(infos.get(&newcomer).is_some(), "newcomer retained");
}

#[test]
fn long_session_100_chats_bounds_every_cache_and_keeps_active_entries() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(1);

    session.my_user_id = Some(1);
    session.users_state.open_info_panel = Some(InfoPanelTarget::User(4));

    // Seed 100 supergroup chats (1001..=1100).
    for sg in 1001..=1100_i64 {
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateNewChat","chat":{{"id":{sg},"title":"Group {sg}","type":{{"@type":"chatTypeSupergroup","supergroup_id":{sg},"is_channel":false}},"unread_count":0}}}}"#
            ),
        );
    }

    // Visit all 100 supergroups with 120 messages each; keep chat 1100 open at the end.
    for chat in 1001..=1100_i64 {
        session.open_chat(ChatId(chat));
        session.set_history_holds(std::iter::empty());
        for msg_id in 1..=120_i64 {
            session.upsert_message(msg_with_sender(chat, msg_id, Some(25)), false);
        }
    }
    let active_chat = 1100_i64;
    assert_eq!(session.open_chat_id(), Some(ChatId(active_chat)));

    // Bound tombstones in both the open chat history and a topic history.
    if let Some(history) = session.histories.get_mut(&active_chat) {
        for deleted in 1..=(TOMBSTONES_MAX as i64 + 500) {
            history.tombstones.insert(deleted);
        }
        assert_eq!(history.tombstones.len(), TOMBSTONES_MAX);
        assert!(!history.tombstones.contains(&1));
        assert!(history.tombstones.contains(&(TOMBSTONES_MAX as i64 + 500)));
    }
    let topic = session.topic_history_entry(ChatId(active_chat), 42);
    for deleted in 1..=(TOMBSTONES_MAX as i64 + 200) {
        topic.tombstones.insert(deleted);
    }
    assert_eq!(topic.tombstones.len(), TOMBSTONES_MAX);
    assert!(!topic.tombstones.contains(&1));
    assert!(topic.tombstones.contains(&(TOMBSTONES_MAX as i64 + 200)));

    session.stories.viewers = Some(StoryViewersState {
        chat_id: 501,
        story_id: 2,
        total_count: 1,
        rows: vec![StoryInteractionView {
            actor: MessageSender::User { user_id: 24 },
            interaction_date: 1,
            reaction: None,
            kind: StoryInteractionKind::View,
        }],
        next_offset: String::new(),
        page: PageFetch::Idle,
    });

    // 1. chat_preview_fetch: 20 entries (2 Loading, 18 Ready).
    for i in 1..=20_i64 {
        let cid = ChatId(2000 + i);
        let fetch = if i <= 2 {
            let mut f = Fetch::Idle;
            f.begin_with(RequestId(i as u64));
            f
        } else {
            Fetch::Ready(Vec::new())
        };
        session.chat_list.chat_preview_fetch.insert(cid, fetch);
    }

    // 2. groups caches: event_logs, chat_statistics, admin caches, supergroup_full_infos.
    for chat in 1081..=1100_i64 {
        session.groups.event_logs.insert(
            chat,
            EventLog {
                fetch: ChatEventLogFetch::Loaded(ChatEventLogPage::default()),
                ..Default::default()
            },
        );
        session
            .groups
            .chat_statistics
            .insert(chat, ChatStatisticsFetch::Failed("none".into()));
    }
    for chat in 1061..=1100_i64 {
        session.groups.set_invite_links(
            chat,
            InviteLinkFetch::Loaded(InviteLinkList {
                total_count: 0,
                links: Vec::new(),
            }),
        );
        session.groups.revoked_invite_links.insert(
            chat,
            InviteLinkFetch::Loaded(InviteLinkList {
                total_count: 0,
                links: Vec::new(),
            }),
        );
        session
            .groups
            .admin_lists
            .insert(chat, AdminListFetch::Loaded(Vec::new()));
        session
            .groups
            .welcome_messages
            .insert(chat, Fetch::Ready(Vec::new()));
    }
    for i in 1..=100_i64 {
        let chat = if i == 100 { active_chat } else { 7000 + i };
        session
            .groups
            .admin_rights
            .insert((chat, i), AdminRightsFetch::Failed("not admin".into()));
    }
    for sg in 1..=320_i64 {
        let id = if sg == 1 { active_chat } else { 5000 + sg };
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateSupergroupFullInfo","supergroup_id":{id},"supergroup_full_info":{{"@type":"supergroupFullInfo","description":"sg {id}","member_count":5}}}}"#
            ),
        );
    }

    // 3. users_state caches: user_full_infos, user_profile_photos, chat_photo_history.
    for uid in 1..=600_i64 {
        let protected = session
            .users_state
            .user_full_infos
            .needs_eviction_for(&uid)
            .then(|| session.protected_users());
        session.users_state.user_full_infos.insert_protecting_with(
            uid,
            UserFullInfoData::default(),
            || move |id: &i64| protected.as_ref().is_some_and(|set| set.contains(id)),
        );
    }
    for uid in (1..=600_i64).rev() {
        session.users_state.user_profile_photos.insert(
            uid,
            ProfilePhotosFetch::Loaded {
                total_count: 0,
                photos: Vec::new(),
                next_page: PhotoPage::Idle,
            },
        );
    }
    for i in (1..=600_i64).rev() {
        let cid = if i == 1 { active_chat } else { 8000 + i };
        session.users_state.chat_photo_history.insert(
            cid,
            ChatPhotosFetch::Loaded {
                total_count: 0,
                changes: Vec::new(),
                next_from_message_id: MessageId(0),
                next_page: PhotoPage::Idle,
            },
        );
    }

    // 4. stories caches: active tray story (500, 1), viewer story (501, 2),
    // open chat page story (active_chat, 3), plus > 600 older stories/pages.
    apply_json(
        &mut session,
        &seq,
        &sink,
        &tray_json(500, r#"{"@type":"storyListMain"}"#, 10, 0, &[1]),
    );
    for i in (1..=600_i64).rev() {
        let cid = if i == 1 { active_chat } else { 12_000 + i };
        session
            .stories
            .archived_stories
            .insert(cid, ArchivedStories::default());
        if cid != active_chat {
            session
                .stories
                .chat_page_stories
                .insert(cid, ChatPageStories::default());
        }
    }
    session.stories.chat_page_stories.insert(
        active_chat,
        ChatPageStories {
            story_ids: vec![3],
            ..Default::default()
        },
    );
    for &(poster, sid) in &[(500_i64, 1_i32), (501, 2), (active_chat, 3)] {
        session.insert_story_protected((poster, sid), dummy_story(poster, sid));
    }
    for i in 1..=650_i32 {
        let key = (9000 + i64::from(i), i);
        session.insert_story_protected(key, dummy_story(key.0, key.1));
    }

    // 5. messages caches: poll_voters (2 Loading + 178 Loaded) and summaries (2 Asking + 178 Shown).
    for i in 1..=180_i64 {
        let key = (active_chat, i, 0);
        let fetch = if i <= 2 {
            PollVotersFetch::Loading(RequestId(500 + i as u64))
        } else {
            PollVotersFetch::Loaded {
                voters: Vec::new(),
                total_count: 0,
                more: VotersMore::Ready,
            }
        };
        session.messages.poll_voters.insert(key, fetch);
    }
    for i in 1..=180_i64 {
        let req = session.begin_summary(ChatId(active_chat), MessageId(i), None);
        if i > 2 {
            session.finish_summary(req, format!("summary {i}"), Vec::new());
        }
    }

    // Run full bounded prune pass.
    session.prune_bounded_caches();

    // Verify history bounds (1 open + CLOSED_CHATS_MAX closed tails).
    assert_eq!(session.histories.len(), CLOSED_CHATS_MAX + 1);
    assert!(session.histories.contains_key(&active_chat));

    // Verify chat_preview_fetch cap + Loading survival.
    assert!(session.chat_list.chat_preview_fetch.len() <= CHAT_PREVIEW_CAP);
    assert!(
        session
            .chat_list
            .chat_preview_fetch
            .contains_key(&ChatId(2001))
    );
    assert!(
        session
            .chat_list
            .chat_preview_fetch
            .contains_key(&ChatId(2002))
    );

    // Verify groups caps + active chat survival.
    assert!(session.groups.event_logs.len() <= EVENT_LOGS_CAP);
    assert!(session.groups.event_logs.contains_key(&active_chat));
    assert!(session.groups.chat_statistics.len() <= CHAT_STATISTICS_CAP);
    assert!(session.groups.chat_statistics.contains_key(&active_chat));
    assert!(session.groups.invite_links.len() <= GROUP_ADMIN_CACHE_CAP);
    assert!(session.groups.invite_links.contains_key(&active_chat));
    assert!(session.groups.revoked_invite_links.len() <= GROUP_ADMIN_CACHE_CAP);
    assert!(
        session
            .groups
            .revoked_invite_links
            .contains_key(&active_chat)
    );
    assert!(session.groups.admin_lists.len() <= GROUP_ADMIN_CACHE_CAP);
    assert!(session.groups.admin_lists.contains_key(&active_chat));
    assert!(session.groups.welcome_messages.len() <= GROUP_ADMIN_CACHE_CAP);
    assert!(session.groups.welcome_messages.contains_key(&active_chat));
    assert!(session.groups.admin_rights.len() <= ADMIN_RIGHTS_CAP);
    assert!(
        session
            .groups
            .admin_rights
            .contains_key(&(active_chat, 100))
    );
    assert!(session.groups.supergroup_full_infos.len() <= SUPERGROUP_FULL_INFOS_CAP);
    assert!(
        session
            .groups
            .supergroup_full_infos
            .contains_key(&active_chat)
    );

    // Verify users_state caps + protected profile/me/open-chat survival.
    assert!(session.users_state.user_full_infos.len() <= USER_FULL_INFOS_CAP);
    assert!(session.users_state.user_full_infos.get(&1).is_some());
    assert!(session.users_state.user_full_infos.get(&4).is_some());
    assert!(session.users_state.user_profile_photos.len() <= USER_PROFILE_PHOTOS_CAP);
    assert!(session.users_state.user_profile_photos.contains_key(&1));
    assert!(session.users_state.user_profile_photos.contains_key(&4));
    assert!(session.users_state.chat_photo_history.len() <= CHAT_PHOTO_HISTORY_CAP);
    assert!(
        session
            .users_state
            .chat_photo_history
            .contains_key(&active_chat)
    );

    // Verify stories caps + active tray/viewer/open-chat story survival.
    assert!(session.stories.stories.len() <= STORIES_CACHE_CAP);
    assert!(
        session.stories.stories.contains_key(&(500, 1)),
        "tray story kept"
    );
    assert!(
        session.stories.stories.contains_key(&(501, 2)),
        "viewer story kept"
    );
    assert!(
        session.stories.stories.contains_key(&(active_chat, 3)),
        "open chat story kept"
    );
    assert!(session.stories.archived_stories.len() <= ARCHIVED_STORIES_CAP);
    assert!(session.stories.archived_stories.contains_key(&active_chat));
    assert!(session.stories.chat_page_stories.len() <= CHAT_PAGE_STORIES_CAP);
    assert!(session.stories.chat_page_stories.contains_key(&active_chat));

    // Verify poll_voters & summaries caps + in-flight survival.
    assert!(session.messages.poll_voters.len() <= POLL_VOTERS_CAP);
    assert!(
        session
            .messages
            .poll_voters
            .contains_key(&(active_chat, 1, 0))
    );
    assert!(
        session
            .messages
            .poll_voters
            .contains_key(&(active_chat, 2, 0))
    );
    assert!(session.messages.summaries.entries.len() <= SUMMARIES_CAP);
    assert!(
        session
            .message_summary(ChatId(active_chat), MessageId(1))
            .is_some()
    );
    assert!(
        session
            .message_summary(ChatId(active_chat), MessageId(2))
            .is_some()
    );
}
