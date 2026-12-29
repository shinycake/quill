//! Long-session stress tests for bounded session caches (`perf/bounded-session-caches`).
use super::common::{AtomicU64, apply_json, session, tray_json};
use super::*;
use crate::ids::{FileId, UserId};
use crate::state::fetch::Fetch;
use crate::state::paged::Paged;
use crate::story_page::{ArchivedStories, ChatPageStories};
use crate::telegram::envelope::{
    CallState, CommunityAdminRights, ContactContent, MemberStatus, MessageSender, ParsedChatMember,
    ParsedCommunityAdmin, ParsedCommunityBannedMember, ParsedStory, ParsedUser, ServiceAction,
    StoryContentView, StoryInteractionKind, StoryInteractionView,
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
fn shared_media_tab_enforces_cap_hysteresis_and_drops_old_full_messages() {
    let mut gallery = SharedMediaState::default();
    let chat = ChatId(10);
    gallery.open_for(chat);

    let first_req = RequestId(1);
    gallery.begin_fetch(SharedMediaTab::Media, first_req);
    let first_page: Vec<SharedMediaItem> = (1001..=1500).rev().map(media_item).collect();
    gallery.accept(
        chat,
        SharedMediaTab::Media,
        first_req,
        first_page,
        2000,
        MessageId(1001),
    );

    let second_req = RequestId(2);
    assert!(gallery.begin_fetch_more(SharedMediaTab::Media, second_req));
    let second_page: Vec<SharedMediaItem> = (501..=1000).rev().map(media_item).collect();
    gallery.accept_more(
        chat,
        SharedMediaTab::Media,
        second_req,
        second_page,
        2000,
        MessageId(501),
    );

    let third_req = RequestId(3);
    assert!(gallery.begin_fetch_more(SharedMediaTab::Media, third_req));
    // Crossing SHARED_MEDIA_CAP (1500) truncates the oldest tail back to
    // SHARED_MEDIA_TRIM_TO (1200) while keeping the newest items at the top.
    let third_page: Vec<SharedMediaItem> = (0..=500).rev().map(media_item).collect();
    gallery.accept_more(
        chat,
        SharedMediaTab::Media,
        third_req,
        third_page,
        2000,
        MessageId(1),
    );

    let tab = gallery.tab_at(SharedMediaTab::Media);
    assert!(tab.is_some());
    if let Some(tab) = tab {
        assert_eq!(tab.items.len(), SHARED_MEDIA_TRIM_TO);
        assert_eq!(
            tab.items.first().map(|i| i.message_id),
            Some(MessageId(1500)),
            "newest item stays at the top of the panel"
        );
        assert_eq!(
            tab.items.last().map(|i| i.message_id),
            Some(MessageId(301)),
            "oldest tail past 1200 is truncated"
        );
        assert_eq!(
            tab.next_from,
            MessageId(0),
            "paging stops once the cap trims the oldest tail"
        );
        assert!(!tab.has_more);
        let kept_full = tab
            .items
            .iter()
            .take(SHARED_MEDIA_MESSAGES_KEEP)
            .all(|item| item.message.is_some());
        let dropped_full = tab
            .items
            .iter()
            .skip(SHARED_MEDIA_MESSAGES_KEEP)
            .all(|item| item.message.is_none() && !item.label.is_empty());
        assert!(
            kept_full,
            "newest 250 items at the top keep Box<HistoryMessage> for in-place viewer paging"
        );
        assert!(
            dropped_full,
            "older items past 250 drop Box<HistoryMessage> while keeping lightweight metadata"
        );
    }
}

#[test]
fn long_session_100_chats_15000_users_bounds_every_cache_and_keeps_active_entries() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(1);

    session.my_user_id = Some(1);
    session.users_state.contacts = Fetch::Ready(vec![2, 3]);
    session.users_state.open_info_panel = Some(InfoPanelTarget::User(4));

    // Seed 5 DM chats (peer users 10..=14) and 100 supergroup chats (1001..=1100).
    for uid in 10..=14_i64 {
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateNewChat","chat":{{"id":{uid},"title":"DM {uid}","type":{{"@type":"chatTypePrivate","user_id":{uid}}},"unread_count":0}}}}"#
            ),
        );
    }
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
            let sender = if chat == 1100 && msg_id == 120 {
                Some(25)
            } else {
                Some(5000 + (chat - 1001) * 10 + (msg_id % 10))
            };
            session.upsert_message(msg_with_sender(chat, msg_id, sender), false);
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

    // Seed active/recent calls, close friends, story viewer, and reply target users.
    session.calls.active_call = Some(ActiveCall::fresh(
        1,
        20,
        true,
        false,
        CallState::Pending {
            is_created: true,
            is_received: false,
        },
    ));
    session.calls.summary = Some(CallSummary {
        call_id: 2,
        user_id: 21,
        is_outgoing: false,
        is_video: false,
        duration_secs: 12,
        had_audio: true,
        end_line: "Ended".into(),
        end: CallEnd::Ended,
        rating: CallRating::NotNeeded,
        debug_information: CallUpload::NotNeeded,
        log: CallUpload::NotNeeded,
        final_transport: None,
        reconnect_attempts: 0,
        muted: false,
    });
    session.calls.recent_calls = RecentCalls::List(Paged::Ready(CallPage::new(
        vec![msg_with_sender(22, 99, Some(22))],
        String::new(),
    )));
    session.stories.close_friends = CloseFriendsList::Ready(vec![23]);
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
    session.messages.reply_targets.insert(
        (active_chat, 120),
        ReplyTarget::Loaded(Box::new(history_message(
            msg_with_sender(active_chat, 1, Some(26)),
            false,
        ))),
    );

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
        session.chat_list.note_chat_preview(cid);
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
        session.groups.note_chat_statistics(chat);
    }
    for chat in 1061..=1100_i64 {
        session.groups.invite_links.insert(
            chat,
            InviteLinkFetch::Loaded(InviteLinkList {
                total_count: 0,
                links: Vec::new(),
            }),
        );
        session.groups.note_invite_links(chat);
        session.groups.revoked_invite_links.insert(
            chat,
            InviteLinkFetch::Loaded(InviteLinkList {
                total_count: 0,
                links: Vec::new(),
            }),
        );
        session.groups.note_revoked_invite_links(chat);
        session
            .groups
            .admin_lists
            .insert(chat, AdminListFetch::Loaded(Vec::new()));
        session.groups.note_admin_list(chat);
        session
            .groups
            .welcome_messages
            .insert(chat, Fetch::Ready(Vec::new()));
        session.groups.note_welcome_messages(chat);
    }
    for sg in 1..=320_i64 {
        let id = if sg == 1 { active_chat } else { 5000 + sg };
        session
            .groups
            .supergroup_full_infos
            .insert(id, SupergroupFullInfoData::default());
        session.groups.note_supergroup_full_info(id);
    }

    // 3. users_state caches: user_full_infos, user_profile_photos, chat_photo_history.
    let protected_u = session.protected_users();
    for uid in 1..=600_i64 {
        session.users_state.user_full_infos.insert_protecting(
            uid,
            UserFullInfoData::default(),
            |id| protected_u.contains(id),
        );
        session.users_state.user_profile_photos.insert(
            uid,
            ProfilePhotosFetch::Loaded {
                total_count: 0,
                photos: Vec::new(),
                next_page: PhotoPage::Idle,
            },
        );
        session.users_state.note_user_profile_photos(uid);
    }
    for i in 1..=600_i64 {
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
        session.users_state.note_chat_photo_history(cid);
    }

    // 4. stories caches: active tray story (500, 1), viewer story (501, 2),
    // open chat page story (active_chat, 3), plus > 600 older stories/pages.
    apply_json(
        &mut session,
        &seq,
        &sink,
        &tray_json(500, r#"{"@type":"storyListMain"}"#, 10, 0, &[1]),
    );
    for &(poster, sid) in &[(500_i64, 1_i32), (501, 2), (active_chat, 3)] {
        session
            .stories
            .stories
            .insert((poster, sid), dummy_story(poster, sid));
        session.stories.note_story((poster, sid));
    }
    session.stories.chat_page_stories.insert(
        active_chat,
        ChatPageStories {
            story_ids: vec![3],
            ..Default::default()
        },
    );
    session.stories.note_chat_page_stories(active_chat);
    for i in 1..=650_i32 {
        let key = (9000 + i64::from(i), i);
        session
            .stories
            .stories
            .insert(key, dummy_story(key.0, key.1));
        session.stories.note_story(key);
    }
    for i in 1..=600_i64 {
        let cid = if i == 1 { active_chat } else { 12_000 + i };
        session
            .stories
            .archived_stories
            .insert(cid, ArchivedStories::default());
        session.stories.note_archived_stories(cid);
        if cid != active_chat {
            session
                .stories
                .chat_page_stories
                .insert(cid, ChatPageStories::default());
            session.stories.note_chat_page_stories(cid);
        }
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
        session.messages.note_poll_voters(key);
    }
    for i in 1..=180_i64 {
        let req = session.begin_summary(ChatId(active_chat), MessageId(i), None);
        if i > 2 {
            session.finish_summary(req, format!("summary {i}"), Vec::new());
        }
    }

    // 6. Populate 15,000 users in Session::users (multi-day supergroup session).
    for uid in 1..=15_000_i64 {
        session.users.insert(
            uid,
            ParsedUser {
                id: uid,
                first_name: format!("U{uid}"),
                ..Default::default()
            },
        );
    }
    assert_eq!(session.users.len(), 15_000);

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

    // Verify Session::users sweep reclaimed unreferenced users while preserving every live reference.
    assert!(
        session.users.len() <= USERS_SWEEP_THRESHOLD,
        "users swept down from 15,000 (got {})",
        session.users.len()
    );
    for &must_keep in &[
        1_i64, 2, 3, 4, 10, 11, 12, 13, 14, 20, 21, 22, 23, 24, 25, 26,
    ] {
        assert!(
            session.users.contains_key(&must_keep),
            "referenced user {must_keep} must survive sweep"
        );
    }
    assert!(
        !session.users.contains_key(&14_999),
        "unreferenced user evicted by sweep"
    );
    // Keep UserId import used via DM verification.
    assert_eq!(
        session.chats.get(&10).map(|c| &c.kind),
        Some(&ChatKind::Private {
            user_id: UserId(10)
        })
    );
}

#[test]
fn update_user_above_threshold_does_not_self_evict_and_sweep_preserves_live_references() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(1);

    // Fill Session::users past USERS_SWEEP_THRESHOLD before a fresh updateUser lands.
    let initial_total = USERS_SWEEP_THRESHOLD as i64 + 500;
    for uid in 1..=initial_total {
        session.users.insert(
            uid,
            ParsedUser {
                id: uid,
                first_name: format!("U{uid}"),
                ..Default::default()
            },
        );
    }
    assert_eq!(session.users.len(), initial_total as usize);

    // TDLib sends `updateUser` before the enclosing message/member envelope.
    // It must NEVER self-evict mid-batch even when users.len() > USERS_SWEEP_THRESHOLD.
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateUser","user":{"id":99001,"first_name":"Fresh","type":{"@type":"userTypeRegular"},"is_contact":false}}"#,
    );
    assert!(
        session.users.contains_key(&99_001),
        "fresh updateUser must survive mid-batch without synchronous sweep"
    );
    assert_eq!(
        session.users.len(),
        initial_total as usize + 1,
        "UpdateUser must not run synchronous sweep mid-batch"
    );

    // Seed every live reference category in Session.
    session.settings.blocked_senders = Fetch::Ready(vec![301]);
    session.groups.supergroup_members.insert(
        (700, MemberListFilter::Recent),
        MemberList::of(
            "",
            SupergroupMembersFetch::Loaded {
                members: vec![ParsedChatMember {
                    member_id: MessageSender::User { user_id: 302 },
                    standing: MemberStatus::Member,
                    tag: String::new(),
                    inviter_user_id: 303,
                    joined_chat_date: 1,
                }],
                total_count: 1,
            },
        ),
    );
    session.groups.basic_group_members.insert(
        701,
        SupergroupMembersFetch::Stale {
            last: Some(MembersPage {
                members: vec![ParsedChatMember {
                    member_id: MessageSender::User { user_id: 304 },
                    standing: MemberStatus::Banned,
                    tag: String::new(),
                    inviter_user_id: 305,
                    joined_chat_date: 1,
                }],
                total_count: 1,
            }),
        },
    );
    session.communities.administrators.insert(
        800,
        Fetch::Ready(vec![ParsedCommunityAdmin {
            user_id: 306,
            is_creator: false,
            can_be_edited: true,
            rights: CommunityAdminRights::ALL,
        }]),
    );
    let mut banned = CommunityBannedState::default();
    banned.list = Fetch::Ready(BannedMemberList {
        members: vec![ParsedCommunityBannedMember {
            member: MessageSender::User { user_id: 307 },
            banned_by_user_id: 308,
            ban_date: 1,
        }],
        total_count: 1,
    });
    session.communities.banned_members.insert(800, banned);
    session.messages.poll_voters.insert(
        (700, 10, 0),
        PollVotersFetch::Loaded {
            voters: vec![MessageSender::User { user_id: 309 }],
            total_count: 1,
            more: VotersMore::Ready,
        },
    );
    session.messages.composer_reply_fetch.insert(
        (700, 11),
        ComposerReplyFetch::Loaded(Box::new(history_message(
            msg_with_sender(700, 11, Some(310)),
            false,
        ))),
    );
    session
        .users_state
        .user_full_infos
        .insert(311, UserFullInfoData::default());

    // Loaded chat messages referencing a contact card user and a service-action member.
    session.open_chat(ChatId(700));
    let mut contact_msg = msg_with_sender(700, 20, None);
    contact_msg.content = MessageContent::Contact(ContactContent {
        phone_number: "+15550312".into(),
        first_name: "Con".into(),
        last_name: "Tact".into(),
        vcard: String::new(),
        user_id: 312,
    });
    session.upsert_message(contact_msg, false);
    let mut action_msg = msg_with_sender(700, 21, None);
    action_msg.content =
        MessageContent::Action(Box::new(ServiceAction::AddMembers { users: vec![313] }));
    session.upsert_message(action_msg, false);

    // Run sweep at a safe settle boundary.
    let swept = session.sweep_users();
    assert!(swept > 0);
    for &must_keep in &[
        301_i64, 302, 303, 304, 305, 306, 307, 308, 309, 310, 311, 312, 313, 99_001,
    ] {
        assert!(
            session.users.contains_key(&must_keep),
            "live referenced or freshly received user {must_keep} must survive sweep"
        );
    }
    assert!(
        !session.users.contains_key(&5_000),
        "unreferenced user must be evicted by sweep"
    );

    // Verify the recent-users protection ring is itself bounded at RECENT_USERS_KEEP.
    for offset in 1..=(RECENT_USERS_KEEP as i64 + 50) {
        let uid = 100_000 + offset;
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateUser","user":{{"id":{uid},"first_name":"R{uid}","type":{{"@type":"userTypeRegular"}}}}}}"#
            ),
        );
    }
    for uid in 200_000..=(200_000 + USERS_SWEEP_THRESHOLD as i64) {
        session.users.insert(
            uid,
            ParsedUser {
                id: uid,
                first_name: format!("Bulk{uid}"),
                ..Default::default()
            },
        );
    }
    session.sweep_users();
    assert!(
        !session.users.contains_key(&100_001),
        "user pushed past RECENT_USERS_KEEP is eligible for eviction"
    );
    assert!(
        session
            .users
            .contains_key(&(100_000 + RECENT_USERS_KEEP as i64 + 50)),
        "newest updateUser inside RECENT_USERS_KEEP survives sweep"
    );
}
