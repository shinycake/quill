//! Screenshot demos of voice messages turned into text here: being heard
//! and in line, done, and without a text. No model and no thread.
#![deny(clippy::indexing_slicing)]

use crate::ui::app::QuillApp;
use crate::ui::demo::demo_media_allowlist;
use crate::ui::screenshot_demo::{DemoSpec, register_demos};
use gpui_kit::{Context, Window};
use quill::dictation::transcript::{AskId, NoText, Transcript};
use quill::ids::{ChatId, ChatMessage, FileId, MessageId};
use quill::telegram::client::copy_and_parse;
use serde_json::json;
use std::sync::Arc;

const CHAT: ChatId = ChatId(11);

/// Voice messages by id, each with what this device made of it.
fn show(app: &mut QuillApp, notes: &[(i64, bool, Option<Transcript>)]) {
    app.seed_dictation();
    let sink: Arc<dyn quill::diagnostics::DiagnosticSink> = app.demo_ui.sink.clone();
    let path = demo_media_allowlist().join("demo-voice.ogg");
    let wave = quill::voice::waveform_base64(&[4, 16, 28, 12, 8, 20, 6, 18, 10, 24, 8, 14]);
    let gone = json!({"@type": "updateDeleteMessages", "chat_id": CHAT.0,
        "message_ids": [101, 102, 103], "is_permanent": true, "from_cache": false});
    let notes_json = notes.iter().map(|(id, own, _)| {
        json!({"@type": "updateNewMessage", "message": {"id": id, "chat_id": CHAT.0,
            "is_outgoing": own, "date": quill::local_time::now_unix(),
            "content": {"@type": "messageVoiceNote", "is_listened": true,
                "caption": {"@type": "formattedText", "text": "", "entities": []},
                "voice_note": {"@type": "voiceNote", "duration": 12, "waveform": wave,
                    "mime_type": "audio/ogg", "speech_recognition_result": null,
                    "voice": {"@type": "file", "id": id, "size": 48_213, "expected_size": 48_213,
                        "local": {"@type": "localFile", "path": path,
                            "can_be_downloaded": true, "is_downloading_completed": true},
                        "remote": {"@type": "remoteFile", "id": "x", "unique_id": "u"}}}}}})
    });
    // Past the session's last update, or they count as applied already.
    let last = app.main_session().map_or(0, |session| session.last_seq);
    let seq = &app.demo_ui.seq;
    seq.fetch_max(last, std::sync::atomic::Ordering::Relaxed);
    let updates: Vec<_> = std::iter::once(gone)
        .chain(notes_json)
        .filter_map(|update| copy_and_parse(&update.to_string(), seq, &sink))
        .collect();
    let Some(session) = app.main_demo_mut() else {
        return;
    };
    for update in updates {
        session.apply(update);
    }
    for (id, _, transcript) in notes {
        if let (Some(transcript), Ok(file)) = (transcript, i32::try_from(*id)) {
            let at = ChatMessage::new(CHAT, MessageId(*id));
            let transcripts = &mut session.media.transcripts;
            transcripts.set(at, FileId(file), transcript.clone());
        }
    }
}

fn hearing(app: &mut QuillApp, _: &mut Window, _: &mut Context<QuillApp>) {
    let now = Transcript::Hearing {
        ask: AskId(1),
        text: "Hey! Running ten minutes late, see you at the".into(),
        language: "en".into(),
    };
    let next = Transcript::InLine { ask: AskId(2) };
    show(
        app,
        &[
            (190, false, Some(now)),
            (191, true, Some(next)),
            (192, false, None),
        ],
    );
}

fn heard(app: &mut QuillApp, _: &mut Window, _: &mut Context<QuillApp>) {
    let text = |text: &str, language: &str, missing: Option<&str>| Transcript::Heard {
        text: text.into(),
        language: language.into(),
        missing: missing.map(str::to_owned),
    };
    let received = text(
        "Hey! Running ten minutes late, see you at the café near the station.",
        "en",
        None,
    );
    let own = text(
        "אני מגיע בעוד עשר דקות, תזמין לי espresso בבקשה.",
        "he",
        None,
    );
    let missed = text("Nose vay moss man yana", "en", Some("es"));
    show(
        app,
        &[
            (190, false, Some(received)),
            (191, true, Some(own)),
            (192, false, Some(missed)),
        ],
    );
}

fn failed(app: &mut QuillApp, _: &mut Window, _: &mut Context<QuillApp>) {
    let failed = |why, language: Option<&str>| {
        Some(Transcript::Failed {
            why,
            language: language.map(str::to_owned),
        })
    };
    show(
        app,
        &[
            (190, false, failed(NoText::NoWords, Some("en"))),
            (191, true, failed(NoText::Broken, None)),
            (192, false, failed(NoText::TooLong, None)),
            (193, false, failed(NoText::NoFile, None)),
        ],
    );
}

register_demos! {
    DemoSpec::chats(
        "ready-voice-hearing",
        "screenshot demo — a voice message being turned into text here",
    )
    .setup(hearing),
    DemoSpec::chats(
        "ready-voice-heard",
        "screenshot demo — voice messages turned into text here",
    )
    .setup(heard),
    DemoSpec::chats(
        "ready-voice-unheard",
        "screenshot demo — voice messages that gave no text",
    )
    .setup(failed),
}
