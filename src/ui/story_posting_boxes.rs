//! The story posting boxes (`story_posting.rs` holds their state): the
//! drafts box (tdesktop `StoryDraftsBox`), its delete question, the
//! composer's close prompt (`DiscardPrompt`) and Stop uploading.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::confirm_boxes::{Ask, confirm_box};
use super::shell::{DialogKind, QuillShell};
use super::story_posting::{DraftsFor, PostingBox};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::lang::{keys, tr};
use quill::local_time::civil_local;
use quill::message_menu_origin::original_date_text;
use quill::story_drafts::{DraftMedia, StoryDraft};
use std::cell::Cell;
use std::rc::Rc;

/// `st::boxWideWidth`.
const WIDE_WIDTH: f32 = 364.;
/// `st::storyRowIconSize`.
const THUMB: f32 = 40.;

/// `DraftSubtitle`: the channel's name, else the caption, else the channel
/// of a reposted post, else the kind.
fn draft_subtitle(draft: &StoryDraft, poster_name: Option<String>) -> String {
    if let Some(name) = poster_name {
        return name;
    }
    let caption = draft.caption.trim();
    if !caption.is_empty() {
        return caption.lines().next().unwrap_or(caption).to_string();
    }
    if let Some(channel) = draft.reposted_channel() {
        return channel;
    }
    match draft.kind {
        DraftMedia::Photo => tr(keys::STORY_DRAFT_PHOTO).to_string(),
        DraftMedia::Video => tr(keys::STORY_DRAFT_VIDEO).to_string(),
    }
}

impl QuillApp {
    /// One row of the drafts box: thumbnail, date, subtitle and ✕.
    fn story_draft_row(
        &self,
        draft: &StoryDraft,
        now: &quill::local_time::CivilTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = draft.id;
        let poster_name = draft.poster.and_then(|chat| {
            self.window_session()
                .and_then(|s| s.chats.get(&chat))
                .map(|chat| chat.title.clone())
        });
        let media = self.stories.posting.draft_media_path(draft);
        let muted = cx.theme().muted_foreground;
        let thumb = div()
            .flex_none()
            .size(px(THUMB))
            .rounded_md()
            .overflow_hidden()
            .bg(cx.theme().muted)
            .flex()
            .items_center()
            .justify_center()
            .map(|this| match (draft.kind, media) {
                _ if draft.reposted_channel().is_some() => {
                    this.child(Icon::new(IconName::Forward).text_color(muted))
                }
                (DraftMedia::Photo, Some(path)) => this.child(
                    img(path)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(move || {
                            Icon::new(IconName::Image)
                                .text_color(muted)
                                .into_any_element()
                        }),
                ),
                (DraftMedia::Photo, None) => {
                    this.child(Icon::new(IconName::Image).text_color(muted))
                }
                (DraftMedia::Video, _) => this.child(Icon::new(IconName::Film).text_color(muted)),
            });
        let date = original_date_text(&civil_local(draft.date), now);
        div()
            .id(("story-draft-row", id))
            .role(gpui_kit::Role::Button)
            .aria_label(date.clone())
            .tab_index(0)
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().accent))
            .child(thumb)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_sm().font_medium().truncate().child(date))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .truncate()
                            .child(draft_subtitle(draft, poster_name)),
                    ),
            )
            .child(
                Button::new(("story-draft-remove", id))
                    .icon(IconName::X)
                    .ghost()
                    .small()
                    .tooltip(tr(keys::STORY_DELETE_DRAFT))
                    .accessibility_label(tr(keys::STORY_DELETE_DRAFT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.ask_delete_story_draft(id, cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_story_draft(id, window, cx);
            }))
            .into_any_element()
    }

    fn build_story_drafts_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        let on_close =
            QuillShell::on_close_kind(app, shell, DialogKind::StoryDrafts, |this, _, cx| {
                this.close_posting_box(cx);
            });
        app.update(cx, |this, cx| {
            let PostingBox::Drafts(list) = this.stories.posting.boxed else {
                return dialog.on_close(on_close);
            };
            let choosing = matches!(list, DraftsFor::Choose { .. });
            let now = civil_local(super::format_helpers::now_unix_secs());
            let drafts = this.stories.posting.listed(list);
            let mut body = div().flex().flex_col().gap_1();
            if choosing {
                body = body.child(
                    div()
                        .px_2()
                        .pb_1()
                        .text_sm()
                        .font_semibold()
                        .text_color(cx.theme().primary)
                        .child(tr(keys::STORY_DRAFTS_TITLE)),
                );
            }
            if drafts.is_empty() {
                body = body.child(
                    div()
                        .px_2()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(tr(keys::STORY_DRAFTS_EMPTY)),
                );
            }
            for draft in &drafts {
                body = body.child(this.story_draft_row(draft, &now, cx));
            }
            let footer = if choosing {
                Button::new("story-drafts-choose")
                    .label(tr(keys::STORY_CHOOSE_MEDIA))
                    .primary()
                    .on_click(
                        cx.listener(|this, _, window, cx| this.choose_fresh_story(window, cx)),
                    )
            } else {
                Button::new("story-drafts-close")
                    .label(tr(keys::CLOSE))
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| this.close_posting_box(cx)))
            };
            let title = if choosing {
                tr(keys::STORY_POST_TITLE)
            } else {
                tr(keys::STORY_DRAFTS_TITLE)
            };
            let body = Rc::new(Cell::new(Some(body.into_any_element())));
            dialog
                .overlay(true)
                .w(px(WIDE_WIDTH))
                .title(crate::ui::shell::dialog_title(title))
                .content(crate::ui::shell::scrollable_dialog_content(
                    move |content, _, _| {
                        let body = body.take().unwrap_or_else(|| div().into_any_element());
                        content.child(body)
                    },
                ))
                .footer(div().flex().justify_end().child(footer))
                .on_close(on_close)
        })
    }

    fn build_story_draft_delete_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        confirm_box(
            app,
            shell,
            dialog,
            DialogKind::StoryDraftDelete,
            Ask {
                title: tr(keys::STORY_DELETE_DRAFT).into(),
                text: tr(keys::STORY_DELETE_DRAFT_SURE).into(),
                confirm: tr(keys::STORY_DELETE_DRAFT).into(),
            },
            (
                |this, cx| this.answer_delete_story_draft(false, cx),
                |this, cx| this.answer_delete_story_draft(true, cx),
            ),
            cx,
        )
    }

    /// The composer's close prompt: Save Draft (Keep Draft for a draft),
    /// Cancel, and Discard (Delete Draft).
    fn build_story_discard_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        let on_close =
            QuillShell::on_close_kind(app, shell, DialogKind::StoryDiscard, |this, _, cx| {
                this.close_posting_box(cx);
            });
        app.update(cx, |this, cx| {
            let from_draft = this
                .stories
                .posting
                .opened_draft(this.stories.composer.id)
                .is_some();
            let can_save = this.story_composer_can_save_draft();
            let footer = div()
                .flex()
                .justify_end()
                .gap_2()
                .when(can_save, |this_row| {
                    this_row.child(
                        Button::new("story-discard-save")
                            .label(if from_draft {
                                tr(keys::STORY_KEEP_DRAFT)
                            } else {
                                tr(keys::STORY_SAVE_DRAFT)
                            })
                            .primary()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_story_draft_and_close(cx);
                            })),
                    )
                })
                .child(
                    Button::new("story-discard-cancel")
                        .label(tr(keys::CANCEL))
                        .ghost()
                        .on_click(cx.listener(|this, _, _, cx| this.close_posting_box(cx))),
                )
                .child(
                    Button::new("story-discard-confirm")
                        .label(if from_draft {
                            tr(keys::STORY_DELETE_DRAFT)
                        } else {
                            tr(keys::STORY_DISCARD_BUTTON)
                        })
                        .danger()
                        .on_click(cx.listener(|this, _, _, cx| this.discard_story_composer(cx))),
                );
            dialog
                .overlay(true)
                .w(px(WIDE_WIDTH))
                .title(crate::ui::shell::dialog_title(tr(
                    keys::STORY_DISCARD_TITLE,
                )))
                .content(|content, _, _| {
                    content.child(div().text_sm().child(tr(keys::STORY_DISCARD_TEXT)))
                })
                .footer(footer)
                .on_close(on_close)
        })
    }

    fn build_story_stop_upload_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        confirm_box(
            app,
            shell,
            dialog,
            DialogKind::StoryStopUpload,
            Ask {
                title: tr(keys::STORY_SURE_STOP_TITLE).into(),
                text: tr(keys::STORY_SURE_STOP).into(),
                confirm: tr(keys::STORY_STOP_BUTTON).into(),
            },
            (
                |this, cx| this.close_posting_box(cx),
                |this, cx| this.confirm_stop_story_upload(cx),
            ),
            cx,
        )
    }
}

crate::ui::shell::register_dialogs! {
    /// The story drafts: the chooser before a new story, or the list.
    StoryDrafts => DialogSpec::new(
        3970,
        |app| matches!(app.stories.posting.boxed, PostingBox::Drafts(_)),
        QuillApp::build_story_drafts_dialog,
    )
    .close(|app, _, cx| app.close_posting_box(cx)),
    StoryDraftDelete => DialogSpec::new(
        3971,
        |app| matches!(app.stories.posting.boxed, PostingBox::DeleteDraft { .. }),
        QuillApp::build_story_draft_delete_dialog,
    )
    .close(|app, _, cx| app.answer_delete_story_draft(false, cx)),
    /// The story composer's close prompt.
    StoryDiscard => DialogSpec::new(
        3972,
        |app| matches!(
            app.stories.posting.boxed,
            PostingBox::Discard { composer } if composer == app.stories.composer.id
        ),
        QuillApp::build_story_discard_dialog,
    )
    .close(|app, _, cx| app.close_posting_box(cx)),
    StoryStopUpload => DialogSpec::new(
        3973,
        |app| matches!(app.stories.posting.boxed, PostingBox::StopUpload(_)),
        QuillApp::build_story_stop_upload_dialog,
    )
    .close(|app, _, cx| app.close_posting_box(cx)),
}
