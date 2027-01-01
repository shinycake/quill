use super::{SEARCH_DELAY, SaveStage};
use crate::ui::task_rig_tests::*;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt;
use quill::telegram::envelope::NewsfeedTranslationRules;
use serde_json::{Value, json};

const RU: &str = "Привет, это новости о погоде и дорогах в городе сегодня";
const CHANNEL: i64 = -1_000_018;

fn settings(archived_out: bool, folders: &[i32], to: &str, skip: &[&str]) -> Value {
    json!({"@type": "updateNewsfeedSettings", "settings": {"@type": "newsfeedSettings",
        "exclude_archived_chats": archived_out, "chat_folder_ids": folders,
        "is_recommended_newsfeed_selected": true, "use_expanded_view": false,
        "recommended_newsfeed_translation_language_code": to,
        "recommended_newsfeed_do_not_translate_language_codes": skip}})
}

fn text(id: i64, text: &str) -> Value {
    json!({"@type": "message", "id": id, "chat_id": CHANNEL, "date": 1_790_000_000,
        "is_outgoing": false, "content": {"@type": "messageText",
            "text": {"@type": "formattedText", "text": text, "entities": []}}})
}

/// Signed in, with three folders and the Newsfeed open on one Russian post.
fn newsfeed(cx: &mut TestAppContext, settings: Value) -> Live {
    let mut rig = Live::new(cx);
    rig.take(
        json!({"@type": "updateOption", "name": "is_newsfeed_available",
        "value": {"@type": "optionValueBoolean", "value": true}}),
    );
    let folder = |id: i32, name: &str| {
        json!({"@type": "chatFolderInfo", "id": id, "is_shareable": false,
            "name": {"@type": "chatFolderName", "animate_custom_emoji": false,
                "text": {"@type": "formattedText", "text": name, "entities": []}}})
    };
    rig.take(
        json!({"@type": "updateChatFolders", "main_chat_list_position": 0,
        "chat_folders": [folder(3, "Work"), folder(5, "Tech"), folder(7, "Fun")]}),
    );
    rig.take(settings);
    rig.app.act(&mut rig.vcx, |app, cx| {
        app.chat_prefs.show_newsfeed = true;
        app.open_newsfeed(cx);
    });
    rig.answer(
        "getRecommendedNewsfeed",
        json!({"@type": "newsfeedRecommendations", "recommendation_id": "1", "items": [
            {"@type": "newsfeedItemMessage", "message": text(501, RU),
                "recommendation_rank": 1}]}),
    );
    rig
}

fn open(rig: &mut Live) {
    rig.app.act_in(&mut rig.vcx, |app, window, cx| {
        app.open_newsfeed_settings(window, cx)
    });
    frames(&mut rig.vcx);
}

fn click(rig: &mut Live, id: impl Into<gpui_kit::ElementId>) {
    let id = id.into();
    rig.vcx.update(|window, cx| window.click(id, cx));
    frames(&mut rig.vcx);
}

/// Types `name` in the box's search, then picks the row `id`.
fn pick_language(rig: &mut Live, name: &str, id: &'static str) {
    rig.app.act_in(&mut rig.vcx, |app, window, cx| {
        let open = app.newsfeed.settings.as_ref().expect("the box is open");
        let search = open.search.clone();
        search.update(cx, |input, cx| input.set_value(name, window, cx));
    });
    frames(&mut rig.vcx);
    click(rig, id);
}

fn shown(rig: &mut Live, selector: &'static str) -> bool {
    rig.vcx.debug_bounds(selector).is_some()
}

fn is_open(rig: &Live) -> bool {
    rig.app
        .peek(&rig.vcx, |app, _| app.newsfeed.settings.is_some())
}

fn stage(rig: &Live) -> Option<SaveStage> {
    rig.app.peek(&rig.vcx, |app, _| {
        app.newsfeed.settings.as_ref().map(|open| open.save.clone())
    })
}

#[gpui_kit::test]
fn several_folders_and_the_archive_are_saved_in_one_request(cx: &mut TestAppContext) {
    let mut rig = newsfeed(cx, settings(false, &[5], "", &[]));
    open(&mut rig);
    assert!(shown(&mut rig, "newsfeed-settings"));
    click(&mut rig, "newsfeed-settings-folder-7");
    click(&mut rig, "newsfeed-settings-folder-3");
    click(&mut rig, "newsfeed-settings-archive");
    assert!(rig.sent("setNewsfeedSources").is_empty(), "a draft");
    click(&mut rig, "newsfeed-settings-save");
    let sent = rig.sent("setNewsfeedSources");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["chat_folder_ids"], json!([3, 5, 7]));
    assert_eq!(sent[0]["exclude_archived_chats"], true);
    assert!(
        rig.sent("setRecommendedNewsfeedTranslationSettings")
            .is_empty(),
        "not edited"
    );
    assert!(matches!(stage(&rig), Some(SaveStage::Saving { .. })));

    // Refused: the box says so and keeps the draft; a second Save closes it.
    rig.answer(
        "setNewsfeedSources",
        json!({"@type": "error", "code": 400, "message": "Invalid chat folder"}),
    );
    assert!(shown(&mut rig, "newsfeed-settings-refused"));
    click(&mut rig, "newsfeed-settings-save");
    assert_eq!(rig.sent("setNewsfeedSources").len(), 2);
    rig.take(settings(true, &[3, 5, 7], "", &[]));
    rig.answer("setNewsfeedSources", json!({"@type": "ok"}));
    assert!(!is_open(&rig));
    rig.app.peek(&rig.vcx, |app, _| {
        assert!([3, 5, 7].iter().all(|id| app.newsfeed_folder_picked(*id)));
    });
}

/// Save changes the folders and the translation: the folders are saved, the
/// translation is refused. Then the folders go back to what they were.
fn save_half_then_put_the_folders_back(cx: &mut TestAppContext, refusal_first: bool) {
    let mut rig = newsfeed(cx, settings(false, &[5], "", &[]));
    open(&mut rig);
    click(&mut rig, "newsfeed-settings-folder-7");
    click(&mut rig, "newsfeed-settings-translate");
    click(&mut rig, "newsfeed-settings-save");
    let refusal = json!({"@type": "error", "code": 400, "message": "LANG_INVALID"});
    if refusal_first {
        rig.answer("setRecommendedNewsfeedTranslationSettings", refusal);
        assert!(
            matches!(stage(&rig), Some(SaveStage::Saving { .. })),
            "the folders are not answered yet"
        );
        rig.take(settings(false, &[5, 7], "", &[]));
        rig.answer("setNewsfeedSources", json!({"@type": "ok"}));
    } else {
        rig.take(settings(false, &[5, 7], "", &[]));
        rig.answer("setNewsfeedSources", json!({"@type": "ok"}));
        rig.answer("setRecommendedNewsfeedTranslationSettings", refusal);
    }
    assert!(shown(&mut rig, "newsfeed-settings-refused"));

    click(&mut rig, "newsfeed-settings-folder-7");
    click(&mut rig, "newsfeed-settings-save");
    let sources = rig.sent("setNewsfeedSources");
    assert_eq!(sources.len(), 2, "the folders differ from what was saved");
    assert_eq!(sources[1]["chat_folder_ids"], json!([5]));
    assert_eq!(
        rig.sent("setRecommendedNewsfeedTranslationSettings").len(),
        2,
        "the refused half is tried again"
    );
}

#[gpui_kit::test]
fn a_half_saved_before_the_refusal_can_be_put_back(cx: &mut TestAppContext) {
    save_half_then_put_the_folders_back(cx, false);
}

#[gpui_kit::test]
fn a_half_saved_after_the_refusal_can_be_put_back(cx: &mut TestAppContext) {
    save_half_then_put_the_folders_back(cx, true);
}

#[gpui_kit::test]
fn cancel_sends_nothing_and_an_edit_from_another_device_stays(cx: &mut TestAppContext) {
    let mut rig = newsfeed(cx, settings(false, &[5], "", &[]));
    open(&mut rig);
    click(&mut rig, "newsfeed-settings-folder-7");
    click(&mut rig, "newsfeed-settings-cancel");
    assert!(!is_open(&rig));
    assert!(rig.sent("setNewsfeedSources").is_empty());

    open(&mut rig);
    rig.take(settings(true, &[3], "", &[]));
    click(&mut rig, "newsfeed-settings-translate");
    click(&mut rig, "newsfeed-settings-save");
    assert!(
        rig.sent("setNewsfeedSources").is_empty(),
        "the sources were not edited here"
    );
    assert_eq!(
        rig.sent("setRecommendedNewsfeedTranslationSettings").len(),
        1
    );
    // Closed while saving: the refusal comes as a note.
    rig.app
        .act(&mut rig.vcx, |app, cx| app.close_newsfeed_settings(cx));
    rig.answer(
        "setRecommendedNewsfeedTranslationSettings",
        json!({"@type": "error", "code": 400, "message": "LANG_INVALID"}),
    );
    rig.app.peek(&rig.vcx, |app, _| {
        let session = app.main_session().expect("signed in");
        assert!(!session.newsfeed.translation_rules().is_on(), "rolled back");
    });
}

#[gpui_kit::test]
fn posts_translate_to_the_language_picked_and_show_the_original_on_ask(cx: &mut TestAppContext) {
    let mut rig = newsfeed(cx, settings(false, &[], "", &["he"]));
    assert!(rig.sent("translateNewsfeedMessages").is_empty(), "off");
    open(&mut rig);
    assert!(!shown(&mut rig, "newsfeed-settings-languages"));
    click(&mut rig, "newsfeed-settings-translate");
    click(&mut rig, "newsfeed-settings-translate-to");
    assert!(shown(&mut rig, "newsfeed-settings-languages"));
    pick_language(&mut rig, "German", "newsfeed-settings-lang-de");
    click(&mut rig, "newsfeed-settings-left-alone");
    pick_language(&mut rig, "French", "newsfeed-settings-lang-fr");
    click(&mut rig, "newsfeed-settings-back");
    click(&mut rig, "newsfeed-settings-save");
    let saved = rig.sent("setRecommendedNewsfeedTranslationSettings");
    assert_eq!(saved[0]["language_code"], "de");
    assert_eq!(
        saved[0]["do_not_translate_language_codes"],
        json!(["he", "fr"])
    );
    rig.take(settings(false, &[], "de", &["he", "fr"]));
    rig.answer(
        "setRecommendedNewsfeedTranslationSettings",
        json!({"@type": "ok"}),
    );
    assert!(!is_open(&rig));

    let asked = rig.sent("translateNewsfeedMessages");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["to_language_code"], "de");
    assert_eq!(asked[0]["message_full_ids"][0]["message_id"], 501);
    let body = |rig: &Live| {
        rig.app.peek(&rig.vcx, |app, _| {
            let lists = app
                .main_session()
                .and_then(|s| s.newsfeed.recommended.data());
            let item = &lists.expect("a list")[0].items[0];
            let rec = quill::telegram::envelope::NewsfeedRecommendation {
                recommendation_id: 1,
                rank: 1,
            };
            app.newsfeed_post_body(item.messages(), Some(rec)).text
        })
    };
    assert_eq!(body(&rig), RU);
    assert!(
        shown(&mut rig, "newsfeed-translation--1000018-501"),
        "Translating..."
    );
    rig.answer(
        "translateNewsfeedMessages",
        json!({"@type": "formattedTexts", "texts": [
            {"@type": "formattedText", "text": "Hallo", "entities": []}]}),
    );
    assert_eq!(body(&rig), "Hallo");
    click(&mut rig, "newsfeed-translation-toggle--1000018-501");
    assert_eq!(body(&rig), RU);
    click(&mut rig, "newsfeed-translation-toggle--1000018-501");
    assert_eq!(body(&rig), "Hallo");
    assert_eq!(rig.sent("translateNewsfeedMessages").len(), 1, "asked once");
}

#[gpui_kit::test]
fn a_refused_translation_shows_the_post_and_is_not_sent_again(cx: &mut TestAppContext) {
    let mut rig = newsfeed(cx, settings(false, &[], "en", &[]));
    rig.answer(
        "translateNewsfeedMessages",
        json!({"@type": "error", "code": 500, "message": "INTERNAL"}),
    );
    frames(&mut rig.vcx);
    assert!(!shown(&mut rig, "newsfeed-translation--1000018-501"));
    assert_eq!(rig.sent("translateNewsfeedMessages").len(), 1);
}

fn page(ids: &[i64], total: i32, next: &str) -> Value {
    let chats: Vec<Value> = ids
        .iter()
        .map(|id| json!({"@type": "newsfeedHiddenChat", "chat_id": id, "hide_date": 1}))
        .collect();
    json!({"@type": "newsfeedHiddenChats", "total_count": total, "chats": chats,
        "next_offset": next})
}

#[gpui_kit::test]
fn hidden_channels_load_fail_retry_page_and_unhide(cx: &mut TestAppContext) {
    let mut rig = newsfeed(cx, settings(false, &[], "", &[]));
    open(&mut rig);
    click(&mut rig, "newsfeed-settings-hidden");
    assert!(shown(&mut rig, "newsfeed-hidden-loading"));
    rig.answer(
        "getNewsfeedHiddenChats",
        json!({"@type": "error", "code": 500, "message": "INTERNAL"}),
    );
    assert!(shown(&mut rig, "newsfeed-hidden-error"));
    click(&mut rig, "newsfeed-hidden-retry");
    rig.answer("getNewsfeedHiddenChats", page(&[CHANNEL], 2, "next"));
    assert!(shown(&mut rig, "newsfeed-hidden--1000018"));
    click(&mut rig, "newsfeed-hidden-more");
    let more = rig.sent("getNewsfeedHiddenChats").pop().expect("a page");
    assert_eq!(more["offset"], "next");
    rig.answer("getNewsfeedHiddenChats", page(&[-1_000_017], 2, ""));
    assert!(shown(&mut rig, "newsfeed-hidden--1000017"));

    click(&mut rig, "newsfeed-unhide--1000018");
    let shows = rig.sent("setNewsfeedChatIsHidden");
    assert_eq!(shows[0]["is_hidden"], false);
    rig.answer(
        "setNewsfeedChatIsHidden",
        json!({"@type": "error", "code": 500, "message": "INTERNAL"}),
    );
    assert!(shown(&mut rig, "newsfeed-hidden-refused"));
    assert!(shown(&mut rig, "newsfeed-hidden--1000018"));
    for id in ["newsfeed-unhide--1000018", "newsfeed-unhide--1000017"] {
        click(&mut rig, id);
        rig.answer("setNewsfeedChatIsHidden", json!({"@type": "ok"}));
    }
    assert!(shown(&mut rig, "newsfeed-hidden-empty"));
}

#[gpui_kit::test]
fn the_search_of_hidden_channels_waits_for_a_pause(cx: &mut TestAppContext) {
    let mut rig = newsfeed(cx, settings(false, &[], "", &[]));
    open(&mut rig);
    click(&mut rig, "newsfeed-settings-hidden");
    rig.answer("getNewsfeedHiddenChats", page(&[CHANNEL], 1, ""));
    let before = rig.sent("getNewsfeedHiddenChats").len();
    rig.vcx.simulate_input("ne");
    rig.vcx.run_until_parked();
    assert_eq!(rig.sent("getNewsfeedHiddenChats").len(), before);
    rig.vcx.executor().advance_clock(SEARCH_DELAY);
    rig.vcx.run_until_parked();
    let asked = rig.sent("getNewsfeedHiddenChats");
    assert_eq!(asked.len(), before + 1);
    assert_eq!(asked[before]["query"], "ne");

    // Leaving the page drops a search still waiting.
    rig.vcx.simulate_input("w");
    click(&mut rig, "newsfeed-settings-back");
    rig.vcx.executor().advance_clock(SEARCH_DELAY);
    rig.vcx.run_until_parked();
    assert_eq!(rig.sent("getNewsfeedHiddenChats").len(), before + 1);
}

#[gpui_kit::test]
fn the_box_goes_with_the_newsfeed(cx: &mut TestAppContext) {
    let mut rig = newsfeed(cx, settings(false, &[], "", &[]));
    open(&mut rig);
    click(&mut rig, "newsfeed-settings-archive");
    click(&mut rig, "newsfeed-settings-save");
    let request = match stage(&rig) {
        Some(SaveStage::Saving { requests, .. }) => requests[0].0,
        other => panic!("expected Saving, got {other:?}"),
    };
    rig.app.act(&mut rig.vcx, |app, cx| {
        app.close_newsfeed_view(cx);
        assert!(app.newsfeed.settings.is_none());
        let session = app.main_session().expect("signed in");
        assert!(!session.acks.is_waited(request), "nobody waits for it");
    });
}

#[test]
fn a_draft_saves_only_what_was_edited() {
    use super::Draft;
    use quill::telegram::envelope::NewsfeedSources;
    let sources = NewsfeedSources {
        exclude_archived_chats: false,
        chat_folder_ids: vec![5, 9],
    };
    let rules = NewsfeedTranslationRules {
        language_code: String::new(),
        do_not_translate: vec!["iw".into(), "xx".into()],
    };
    let was = Draft::new(&sources, &rules, "en");
    let mut draft = was.clone();
    // Folder 9 was deleted: alone that is no edit, and it goes with one.
    assert_eq!(draft.edited_sources(&was, &[3, 5]), None);
    draft.toggle_folder(3);
    let edited = draft.edited_sources(&was, &[3, 5]).expect("edited");
    assert_eq!(edited.chat_folder_ids, [3, 5]);

    assert_eq!(draft.edited_rules(&was), None);
    // On and off again is no edit.
    draft.translate = true;
    assert_eq!(draft.rules().language_code, "en");
    draft.translate = false;
    assert_eq!(draft.edited_rules(&was), None);
    // Another app's spelling of Hebrew goes; a code Quill does not know stays.
    assert!(draft.leaves_alone("he"));
    draft.toggle_left_alone("he");
    assert_eq!(draft.left_alone, ["xx"]);
    assert!(draft.edited_rules(&was).is_some());
}

/// The search of a page inside the box has room for its focus ring: the
/// region that clips reaches past it.
#[gpui_kit::test]
fn a_page_s_search_has_room_for_its_ring(cx: &mut TestAppContext) {
    let mut rig = newsfeed(cx, settings(false, &[], "", &[]));
    open(&mut rig);
    for (page, selector) in [
        (
            super::SettingsPage::LeftAlone,
            "newsfeed-settings-languages",
        ),
        (super::SettingsPage::Hidden, "newsfeed-settings-hidden-page"),
    ] {
        rig.app.act_in(&mut rig.vcx, |app, window, cx| {
            app.show_newsfeed_settings_page(page, window, cx);
        });
        frames(&mut rig.vcx);
        // The search is the first of the page and as wide.
        let field = rig.vcx.debug_bounds(selector).expect("the page");
        let clip = rig
            .vcx
            .update(|window, _| window.find("dialog-body-scroll").bounds());
        let ring = gpui_kit::px(3.);
        assert_eq!(field.left() - clip.left(), ring, "{selector}");
        assert_eq!(clip.right() - field.right(), ring, "{selector}");
        assert_eq!(field.top() - clip.top(), ring, "{selector}");
    }
}
