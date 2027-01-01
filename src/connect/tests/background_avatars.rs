//! A background account downloads the pictures a view claimed on it (the
//! main menu's account row), and none claimed while it was on screen.
use super::super::DriverMode;
use super::driver_scale_pacing::Harness;
use super::*;
use crate::clock::Instant;
use crate::connect::TickScope;
use serde_json::{Value, json};

fn user_with_picture(id: i64, file: i32) -> Value {
    json!({"@type": "updateUser", "user": {"id": id, "first_name": "U",
        "type": {"@type": "userTypeRegular"}, "profile_photo": {"@type": "profilePhoto",
        "small": {"@type": "file", "id": file, "local": {"@type": "localFile", "path": "",
        "can_be_downloaded": true, "is_downloading_completed": false}}, "big": null}}})
}

fn background_tick(h: &mut Harness) {
    h.driver
        .poll_ticks(TickScope::Background, Instant::now(), ONLINE);
}

fn downloads(h: &Harness) -> Vec<i64> {
    h.sent("downloadFile")
        .iter()
        .filter_map(|ask| ask["file_id"].as_i64())
        .collect()
}

#[test]
fn a_background_account_downloads_the_picture_a_view_claimed() {
    let mut h = Harness::new();
    h.ready();
    h.driver.set_driver_mode(DriverMode::Background);
    h.ingest(&user_with_picture(42, 92));
    h.ingest(&user_with_picture(43, 93));
    assert_eq!(h.driver.session.user_photo_path(42), None);
    background_tick(&mut h);
    background_tick(&mut h);
    assert_eq!(downloads(&h), [92], "the claimed one, once");
}

#[test]
fn a_claim_left_from_the_screen_is_not_sent_in_the_background() {
    let mut h = Harness::new();
    h.ready();
    h.ingest(&user_with_picture(42, 92));
    h.ingest(&user_with_picture(43, 93));
    assert_eq!(h.driver.session.user_photo_path(42), None);
    h.driver.set_driver_mode(DriverMode::Background);
    background_tick(&mut h);
    assert_eq!(downloads(&h), [] as [i64; 0]);
    // What a view asks for now is sent.
    assert_eq!(h.driver.session.user_photo_path(43), None);
    background_tick(&mut h);
    assert_eq!(downloads(&h), [93]);
}
