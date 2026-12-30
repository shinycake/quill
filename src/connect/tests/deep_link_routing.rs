//! Launch / OS-delivered links are routed by shape (tdesktop `openLocalUrl`),
//! with TDLib answers recorded as JSON.
use super::super::*;
use super::*;
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::platform::MemorySecretStore;
use crate::premium_hub::PremiumAutoStart;
use crate::state::{DeepLinkAction, DeepLinkState};
use crate::telegram::client::copy_and_parse;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

fn feed(
    driver: &mut ConnectDriver<Arc<RecordingSender>>,
    seq: &AtomicU64,
    sink: &Arc<dyn DiagnosticSink>,
    value: serde_json::Value,
) {
    driver
        .ingest(copy_and_parse(&value.to_string(), seq, sink).unwrap())
        .unwrap();
}

#[test]
fn a_new_launch_link_replaces_a_finished_flow_but_not_one_in_flight() {
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);
    let _keep = dir;

    driver
        .session
        .chats_state
        .enter_deep_link_stage(DeepLinkState::ShowText("old".into()));
    let sent = driver.request_deep_link_info("https://t.me/durov").unwrap();
    assert!(sent.is_some(), "an unconsumed ShowText does not block");
    assert!(matches!(
        driver.session.chats_state.deep_link_stage().cloned(),
        Some(DeepLinkState::ResolvingChat { .. })
    ));
    assert_eq!(
        driver.request_deep_link_info("https://t.me/other").unwrap(),
        None,
        "a flow in flight wins"
    );
}

#[test]
fn launch_links_resolve_locally_instead_of_get_deep_link_info() {
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);

    // tg://resolve and t.me/<user> go straight to searchPublicChat; TDLib's
    // getDeepLinkInfo answers 404 for them.
    for link in ["tg://resolve?domain=durov", "https://t.me/durov"] {
        driver.session.chats_state.deep_link = None;
        let extra = driver.request_deep_link_info(link).unwrap().unwrap();
        assert_eq!(
            sent_request(&recorder, "searchPublicChat")["username"],
            "durov"
        );
        assert!(
            !recorder
                .snapshot()
                .iter()
                .any(|j| j.contains("getDeepLinkInfo")),
            "{link}"
        );
        // Recorded shape of TDLib's searchPublicChat answer: a `chat`.
        feed(
            &mut driver,
            &seq,
            &sink,
            json!({"@type": "chat", "@extra": extra.as_extra(), "id": 42, "title": "Durov",
                "type": {"@type": "chatTypePrivate", "user_id": 42}, "unread_count": 0}),
        );
        assert!(matches!(
            driver.session.chats_state.deep_link_stage().cloned(),
            Some(DeepLinkState::ChatReady { chat_id, action: DeepLinkAction::OpenUsername { ref domain, .. }, .. })
                if chat_id.0 == 42 && domain == "durov"
        ));
    }

    // Invites (web `+hash`) go through the checked preview, never auto-join.
    driver.session.chats_state.deep_link = None;
    driver
        .request_deep_link_info("https://t.me/+AbCd")
        .unwrap()
        .unwrap();
    assert_eq!(
        sent_request(&recorder, "checkChatInviteLink")["invite_link"],
        "https://t.me/+AbCd"
    );

    // A link with no local form still asks TDLib.
    driver.session.chats_state.deep_link = None;
    driver
        .request_deep_link_info("tg://proxy?server=x&port=1")
        .unwrap()
        .unwrap();
    assert_eq!(
        sent_request(&recorder, "getInternalLinkType")["link"],
        "tg://proxy?server=x&port=1"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn failed_links_use_tdesktop_wording() {
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);
    let mut fail = |link: &str, code: i32, msg: &str| {
        driver.session.chats_state.deep_link = None;
        let extra = driver.request_deep_link_info(link).unwrap().unwrap();
        feed(
            &mut driver,
            &seq,
            &sink,
            json!({"@type": "error", "@extra": extra.as_extra(), "code": code, "message": msg}),
        );
        match driver.session.chats_state.deep_link_stage().cloned() {
            Some(DeepLinkState::ShowText(text)) => text,
            other => panic!("unexpected {other:?}"),
        }
    };
    assert_eq!(
        fail("https://t.me/nobody_here", 400, "USERNAME_NOT_OCCUPIED"),
        "The username \"nobody_here\" is not occupied by anyone."
    );
    assert_eq!(
        fail("tg://join?invite=Dead", 400, "INVITE_HASH_EXPIRED"),
        "This invite link is broken or has expired."
    );
    assert_eq!(
        fail("tg://proxy?server=x&port=1", 404, "Not Found"),
        "This link isn't supported by Quill."
    );
    assert_eq!(
        fail("tg://resolve?domain=durov", 500, "Internal"),
        "Couldn't open the link (error 500)."
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// The chat the Premium bot link resolved carries the request of the
/// `ResolvingChat` the subscribe button queued its `/start` for, so the
/// open takes it for that flow only.
#[test]
fn the_resolved_premium_chat_carries_the_request_its_start_waits_on() {
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);
    let extra = driver
        .resolve_deep_link(DeepLinkAction::OpenUsername {
            domain: "PremiumBot".into(),
            start_param: Some("ref".into()),
            post: None,
            story_id: None,
        })
        .unwrap()
        .unwrap();
    driver.session.payments.hub.auto_start = Some(PremiumAutoStart {
        username: "premiumbot".into(),
        start_ref: "ref".into(),
        request: extra,
    });
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type": "chat", "@extra": extra.as_extra(), "id": 42, "title": "Premium",
            "type": {"@type": "chatTypePrivate", "user_id": 42}, "unread_count": 0}),
    );
    let Some(DeepLinkState::ChatReady {
        action, request, ..
    }) = driver.session.chats_state.deep_link_stage().cloned()
    else {
        panic!("the bot's chat is ready");
    };
    assert_eq!(request, extra);
    let DeepLinkAction::OpenUsername { domain, .. } = action else {
        panic!("an username link");
    };
    let hub = &mut driver.session.payments.hub;
    assert!(hub.take_auto_start(&domain, Some(request)).is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Subscribe's link to the Premium bot fails to resolve (offline): its
/// `/start` is dropped with it, so a later link to that bot sends nothing
/// by itself.
#[test]
fn a_failed_premium_bot_link_drops_its_auto_start() {
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);
    let extra = driver
        .resolve_deep_link(DeepLinkAction::OpenUsername {
            domain: "PremiumBot".into(),
            start_param: Some("ref".into()),
            post: None,
            story_id: None,
        })
        .unwrap()
        .unwrap();
    driver.session.payments.hub.auto_start = Some(PremiumAutoStart {
        username: "premiumbot".into(),
        start_ref: "ref".into(),
        request: extra,
    });
    // Another flow's failure (an older request) leaves it.
    let other = driver.session.request(
        crate::state::RequestPurpose::Chats(crate::state::ChatsPurpose::DeepLinkResolve),
        None,
    );
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type": "error", "@extra": other.as_extra(), "code": 500, "message": "Network"}),
    );
    assert!(driver.session.payments.hub.auto_start.is_some());
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type": "error", "@extra": extra.as_extra(), "code": 500, "message": "Network"}),
    );
    assert_eq!(driver.session.payments.hub.auto_start, None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_web_link_tdlib_cannot_type_opens_in_the_browser() {
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);
    let extra = driver
        .request_deep_link_info("https://t.me/addtheme/Night")
        .unwrap()
        .unwrap();
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type": "error", "@extra": extra.as_extra(), "code": 404, "message": "Not Found"}),
    );
    assert_eq!(
        driver.session.chats_state.deep_link_stage().cloned(),
        Some(DeepLinkState::Ui(
            crate::deep_link_types::DeepLinkUi::Browser {
                url: "https://t.me/addtheme/Night".into()
            }
        ))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// Open `link`, answer `getInternalLinkType` with `answer`, return the state.
fn open_with(
    driver: &mut ConnectDriver<Arc<RecordingSender>>,
    seq: &AtomicU64,
    sink: &Arc<dyn DiagnosticSink>,
    link: &str,
    answer: serde_json::Value,
) -> Option<DeepLinkState> {
    driver.session.chats_state.deep_link = None;
    let extra = driver.request_deep_link_info(link).unwrap().unwrap();
    let mut answer = answer;
    answer["@extra"] = json!(extra.as_extra());
    feed(driver, seq, sink, answer);
    driver.session.chats_state.deep_link_stage().cloned()
}

fn info_action(state: Option<DeepLinkState>) -> DeepLinkAction {
    match state {
        Some(DeepLinkState::Info {
            action: Some(action),
            ..
        }) => action,
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn typed_links_route_through_get_internal_link_type() {
    use crate::deep_link_types::{DeepLinkUi, SettingsTarget};
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);

    // Sticker set: searchStickerSet, then the preview dialog's set id.
    let state = open_with(
        &mut driver,
        &seq,
        &sink,
        "https://t.me/addstickers/Cats",
        json!({"@type":"internalLinkTypeStickerSet","sticker_set_name":"Cats","expect_custom_emoji":false}),
    );
    let action = info_action(state);
    assert_eq!(
        action,
        DeepLinkAction::StickerSet {
            name: "Cats".into()
        }
    );
    let extra = driver.resolve_deep_link(action).unwrap().unwrap();
    assert_eq!(sent_request(&recorder, "searchStickerSet")["name"], "Cats");
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type":"stickerSet","@extra":extra.as_extra(),"id":"777","title":"Cats","name":"Cats",
            "is_installed":false,"stickers":[]}),
    );
    assert_eq!(
        driver.session.chats_state.deep_link_stage().cloned(),
        Some(DeepLinkState::Ui(DeepLinkUi::StickerSet { set_id: 777 }))
    );

    // Comment / thread / timestamp: message link info, then the chat.
    let state = open_with(
        &mut driver,
        &seq,
        &sink,
        "https://t.me/news/5?comment=7&t=30",
        json!({"@type":"internalLinkTypeMessage","url":"https://t.me/news/5?comment=7&t=30"}),
    );
    assert!(
        !recorder
            .snapshot()
            .iter()
            .any(|j| j.contains("searchPublicChat")),
        "parameters TDLib must parse are not routed locally"
    );
    let action = info_action(state);
    let extra = driver.resolve_deep_link(action).unwrap().unwrap();
    assert_eq!(
        sent_request(&recorder, "getMessageLinkInfo")["url"],
        "https://t.me/news/5?comment=7&t=30"
    );
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type":"messageLinkInfo","@extra":extra.as_extra(),"is_public":true,"chat_id":-1001,
            "message":{"@type":"message","id":3145728},"media_timestamp":30,
            "topic_id":{"@type":"messageTopicThread","message_thread_id":2097152}}),
    );
    let action = info_action(driver.session.chats_state.deep_link_stage().cloned());
    assert_eq!(
        action,
        DeepLinkAction::OpenChatById {
            chat_id: -1001,
            message_id: 3145728,
            media_timestamp: Some(30),
            thread_id: Some(2097152),
        }
    );
    let extra = driver.resolve_deep_link(action.clone()).unwrap().unwrap();
    assert_eq!(sent_request(&recorder, "getChat")["chat_id"], -1001);
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type":"chat","@extra":extra.as_extra(),"id":-1001,"title":"News",
            "type":{"@type":"chatTypeSupergroup","supergroup_id":1001,"is_channel":false},"unread_count":0}),
    );
    assert!(matches!(
        driver.session.chats_state.deep_link_stage().cloned(),
        Some(DeepLinkState::ChatReady { chat_id, .. }) if chat_id.0 == -1001
    ));

    // A message in a chat the account cannot see is explained, not opened.
    let state = open_with(
        &mut driver,
        &seq,
        &sink,
        "https://t.me/c/1/2?thread=3",
        json!({"@type":"internalLinkTypeMessage","url":"https://t.me/c/1/2?thread=3"}),
    );
    let extra = driver
        .resolve_deep_link(info_action(state))
        .unwrap()
        .unwrap();
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type":"messageLinkInfo","@extra":extra.as_extra(),"chat_id":0}),
    );
    assert!(matches!(
        driver.session.chats_state.deep_link_stage().cloned(),
        Some(DeepLinkState::ShowText(_))
    ));

    // Boost link: getChatBoostLinkInfo names the channel, then getChat.
    let state = open_with(
        &mut driver,
        &seq,
        &sink,
        "tg://boost?channel=1001",
        json!({"@type":"internalLinkTypeChatBoost","url":"tg://boost?channel=1001"}),
    );
    let action = info_action(state);
    assert_eq!(
        action,
        DeepLinkAction::BoostLink {
            url: "tg://boost?channel=1001".into()
        }
    );
    let extra = driver.resolve_deep_link(action).unwrap().unwrap();
    assert_eq!(
        sent_request(&recorder, "getChatBoostLinkInfo")["url"],
        "tg://boost?channel=1001"
    );
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type":"chatBoostLinkInfo","@extra":extra.as_extra(),"is_public":false,"chat_id":-1001}),
    );
    assert_eq!(
        info_action(driver.session.chats_state.deep_link_stage().cloned()),
        DeepLinkAction::OpenChannelBoost { chat_id: -1001 }
    );
    // A link that names no channel is explained, not opened.
    let state = open_with(
        &mut driver,
        &seq,
        &sink,
        "tg://boost?channel=9",
        json!({"@type":"internalLinkTypeChatBoost","url":"tg://boost?channel=9"}),
    );
    let extra = driver
        .resolve_deep_link(info_action(state))
        .unwrap()
        .unwrap();
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type":"chatBoostLinkInfo","@extra":extra.as_extra(),"is_public":false,"chat_id":0}),
    );
    assert!(matches!(
        driver.session.chats_state.deep_link_stage().cloned(),
        Some(DeepLinkState::ShowText(_))
    ));

    // +phone: searchUserByPhoneNumber, then createPrivateChat with a draft.
    let state = open_with(
        &mut driver,
        &seq,
        &sink,
        "https://t.me/+15550001?text=hi",
        json!({"@type":"internalLinkTypeUserPhoneNumber","phone_number":"15550001","draft_text":"hi","open_profile":false,"unpaid_messages_token":""}),
    );
    let action = info_action(state);
    let extra = driver.resolve_deep_link(action).unwrap().unwrap();
    assert_eq!(
        sent_request(&recorder, "searchUserByPhoneNumber")["phone_number"],
        "15550001"
    );
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type":"user","@extra":extra.as_extra(),"id":4242,"first_name":"Ann"}),
    );
    assert_eq!(
        info_action(driver.session.chats_state.deep_link_stage().cloned()),
        DeepLinkAction::OpenUserDraft {
            user_id: 4242,
            draft: "hi".into(),
            unpaid_token: None,
        }
    );

    // Proxy hands the original link to the proxy UI; no request follows.
    let state = open_with(
        &mut driver,
        &seq,
        &sink,
        "tg://proxy?server=x&port=1&secret=ab",
        json!({"@type":"internalLinkTypeProxy","proxy":{}}),
    );
    assert_eq!(
        state,
        Some(DeepLinkState::Ui(DeepLinkUi::Proxy {
            link: "tg://proxy?server=x&port=1&secret=ab".into()
        }))
    );

    // Share draft and settings need no request either.
    assert_eq!(
        open_with(
            &mut driver,
            &seq,
            &sink,
            "https://t.me/share/url?url=https://a.b&text=look",
            json!({"@type":"internalLinkTypeMessageDraft","text":{"@type":"formattedText","text":"https://a.b\nlook","entities":[]},"contains_link":true}),
        ),
        Some(DeepLinkState::Ui(DeepLinkUi::Share {
            text: "https://a.b\nlook".into()
        }))
    );
    assert_eq!(
        open_with(
            &mut driver,
            &seq,
            &sink,
            "tg://bg?slug=sky",
            json!({"@type":"internalLinkTypeBackground","background_name":"sky"}),
        ),
        Some(DeepLinkState::Ui(DeepLinkUi::Background {
            name: "sky".into()
        }))
    );
    assert_eq!(
        open_with(
            &mut driver,
            &seq,
            &sink,
            "https://t.me/addstyle/pirate",
            json!({"@type":"internalLinkTypeTextCompositionStyle","style_name":"pirate"}),
        ),
        Some(DeepLinkState::Ui(DeepLinkUi::TextCompositionStyle {
            name: "pirate".into()
        }))
    );
    assert_eq!(
        open_with(
            &mut driver,
            &seq,
            &sink,
            "tg://addlist?slug=x",
            json!({"@type":"internalLinkTypeChatFolderInvite","invite_link":"https://t.me/addlist/x"}),
        ),
        Some(DeepLinkState::Ui(DeepLinkUi::FolderInvite {
            link: "https://t.me/addlist/x".into()
        }))
    );
    assert_eq!(
        open_with(
            &mut driver,
            &seq,
            &sink,
            "tg://settings/devices",
            json!({"@type":"internalLinkTypeSettings","section":{"@type":"settingsSectionDevices"}}),
        ),
        Some(DeepLinkState::Ui(DeepLinkUi::Settings(
            SettingsTarget::Devices
        )))
    );

    // An invoice link opens the payment checkout.
    assert_eq!(
        open_with(
            &mut driver,
            &seq,
            &sink,
            "tg://invoice?slug=x",
            json!({"@type":"internalLinkTypeInvoice","invoice_name":"x"}),
        ),
        Some(DeepLinkState::Ui(DeepLinkUi::Invoice { name: "x".into() }))
    );

    // Unsupported targets say so; unknown ones ask getDeepLinkInfo.
    assert!(
        matches!(
            open_with(
                &mut driver,
                &seq,
                &sink,
                "tg://settings/themes",
                json!({"@type":"internalLinkTypeTheme","theme_name":"x"}),
            ),
            Some(DeepLinkState::ShowText(_))
        ),
        "tg://settings/themes"
    );
    let state = open_with(
        &mut driver,
        &seq,
        &sink,
        "tg://nope",
        json!({"@type":"internalLinkTypeUnknownDeepLink","link":"tg://nope"}),
    );
    assert_eq!(
        state,
        Some(DeepLinkState::Unknown {
            link: "tg://nope".into()
        })
    );
    driver.request_deep_link_text("tg://nope").unwrap().unwrap();
    assert_eq!(
        sent_request(&recorder, "getDeepLinkInfo")["link"],
        "tg://nope"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn typed_link_failures_use_clear_wording() {
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);
    let state = open_with(
        &mut driver,
        &seq,
        &sink,
        "https://t.me/+1555000",
        json!({"@type":"internalLinkTypeUserPhoneNumber","phone_number":"1555000","draft_text":"","open_profile":false,"unpaid_messages_token":""}),
    );
    let extra = driver
        .resolve_deep_link(info_action(state))
        .unwrap()
        .unwrap();
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type":"error","@extra":extra.as_extra(),"code":400,"message":"PHONE_NOT_OCCUPIED"}),
    );
    assert_eq!(
        driver.session.chats_state.deep_link_stage().cloned(),
        Some(DeepLinkState::ShowText(
            "The phone number +1555000 is not on Telegram yet.".into()
        ))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bot_links_resolve_the_bot_with_search_public_chat() {
    use crate::bot_invite::{Invite, Scope};
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);

    let game = DeepLinkAction::ShareGame {
        domain: "chessbot".into(),
        game_short_name: "chess".into(),
    };
    driver.resolve_deep_link(game.clone()).unwrap().unwrap();
    assert_eq!(
        sent_request(&recorder, "searchPublicChat")["username"],
        "chessbot"
    );
    assert!(matches!(
        driver.session.chats_state.deep_link_stage().cloned(),
        Some(DeepLinkState::ResolvingChat { ref action, .. }) if *action == game
    ));

    driver
        .resolve_deep_link(DeepLinkAction::AddBot {
            domain: "helper".into(),
            invite: Invite {
                scope: Scope::GroupAdmin,
                ..Default::default()
            },
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        sent_request(&recorder, "searchPublicChat")["username"],
        "helper"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// The origin of a deep-link flow stays with that flow: a link the user
/// sends while an agent's link is resolving neither starts nor relabels
/// the flow, so the agent's chat open is still checked when it lands; a
/// fresh `resolve_deep_link` is the running handler's.
#[test]
fn a_flow_in_progress_wins_over_another_link() {
    let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let seq = AtomicU64::new(0);
    let mut driver = ready_driver(&recorder, prepared, &sink, &seq);

    let extra = driver
        .request_deep_link_info_from("https://t.me/agentpick", true)
        .unwrap()
        .unwrap();
    assert!(
        driver
            .session
            .chats_state
            .deep_link
            .as_ref()
            .is_some_and(|flow| flow.from_agent)
    );
    // The user's link waits: the flow in progress wins and keeps its origin.
    assert_eq!(
        driver
            .request_deep_link_info_from("https://t.me/userpick", false)
            .unwrap(),
        None
    );
    // So does a pasted text link: it does not replace the flow in flight.
    assert_eq!(
        driver
            .request_deep_link_text_from("https://t.me/userpick", false)
            .unwrap(),
        None
    );
    assert!(
        !recorder
            .snapshot()
            .iter()
            .any(|json| json.contains("getDeepLinkInfo")),
        "no second lookup went out"
    );
    assert!(
        driver
            .session
            .chats_state
            .deep_link
            .as_ref()
            .is_some_and(|flow| flow.from_agent)
    );
    feed(
        &mut driver,
        &seq,
        &sink,
        json!({"@type": "chat", "@extra": extra.as_extra(), "id": 77, "title": "Agent pick",
            "type": {"@type": "chatTypePrivate", "user_id": 77}, "unread_count": 0}),
    );
    assert!(matches!(
        driver.session.chats_state.deep_link_stage().cloned(),
        Some(DeepLinkState::ChatReady { chat_id, .. }) if chat_id.0 == 77
    ));
    assert!(
        driver
            .session
            .chats_state
            .deep_link
            .as_ref()
            .is_some_and(|flow| flow.from_agent)
    );

    // A fresh flow started outside an injected step is the user's.
    driver.session.chats_state.deep_link = None;
    driver
        .resolve_deep_link(DeepLinkAction::OpenUsername {
            domain: "userpick".into(),
            start_param: None,
            post: None,
            story_id: None,
        })
        .unwrap();
    assert!(
        !driver
            .session
            .chats_state
            .deep_link
            .as_ref()
            .is_some_and(|flow| flow.from_agent)
    );
    std::fs::remove_dir_all(dir).unwrap();
}
