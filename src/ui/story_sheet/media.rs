//! The sheet's media: the 9:16 preview with Edit and Replace under it, or
//! the place to drop a photo or video. Side by side it fills the leading
//! pane; stacked it is a small row over the choices.
#![deny(clippy::indexing_slicing)]

use super::{MEDIA_INSET, QuillApp};
use gpui_kit::Size;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::lang::{keys, tr};
use quill::story_composer::StoryMediaKind;

/// The stacked sheet's preview.
const ROW_PREVIEW: Size<Pixels> = Size {
    width: px(90.),
    height: px(160.),
};

impl QuillApp {
    /// The leading pane: the preview at `frame`, its buttons under it.
    pub(super) fn story_sheet_media_pane(
        &self,
        frame: Size<Pixels>,
        sheet_radius: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inner =
            gpui_kit::component::popover_shape::concentric_radius(sheet_radius, px(MEDIA_INSET));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .gap_3()
            .p(px(MEDIA_INSET))
            .h_full()
            // The sheet does not clip its children: the pane's own leading
            // corners follow the sheet's.
            .rounded_l(sheet_radius)
            .bg(cx.theme().muted)
            .border_r_1()
            .border_color(cx.theme().border)
            .child(self.story_sheet_preview(frame, inner.max(cx.theme().radius), cx))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap_2()
                    .children(self.story_sheet_media_actions(cx)),
            )
            .into_any_element()
    }

    /// The stacked sheet's media: a small preview, its buttons beside it.
    pub(super) fn story_sheet_media_row(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap_4()
            .child(self.story_sheet_preview(ROW_PREVIEW, cx.theme().radius, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .children(self.story_sheet_media_actions(cx)),
            )
            .into_any_element()
    }

    /// The preview: the photo, a video's name, or where to drop one. A
    /// click opens the file dialog; a file dropped on it replaces the media.
    fn story_sheet_preview(
        &self,
        frame: Size<Pixels>,
        radius: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let composer = &self.stories.composer;
        let theme = cx.theme();
        let (muted, accent, border) = (theme.muted_foreground, theme.primary, theme.border);
        let empty = composer.media.is_none();
        let note = move |icon: IconName, text: String| {
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .p_4()
                .child(Icon::new(icon).size(px(28.)).text_color(muted))
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .text_sm()
                        .text_color(muted)
                        .child(text),
                )
                .into_any_element()
        };
        let body = match &composer.media {
            Some(media) if media.kind == StoryMediaKind::Photo => {
                img(std::path::Path::new(&media.path))
                    .size_full()
                    // A rounded parent does not clip an image: it rounds itself.
                    .rounded(radius)
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(move || {
                        note(IconName::Image, tr(keys::Q_MEDIA_COULD_NOT_RENDER).into())
                    })
                    .into_any_element()
            }
            Some(media) => {
                let name = std::path::Path::new(&media.path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                note(IconName::Film, name)
            }
            None if composer.is_edit() => note(
                IconName::Image,
                tr(keys::Q_MEDIA_STORY_KEEPS_CURRENT_MEDIA).into(),
            ),
            None => note(
                IconName::Image,
                tr(keys::Q_MEDIA_DROP_OR_CLICK_STORY_MEDIA).into(),
            ),
        };
        div()
            .id("story-composer-preview")
            .debug_selector(|| "story-composer-preview".to_string())
            .role(gpui_kit::Role::Button)
            .aria_label(tr(keys::ATTACH_PHOTO_OR_VIDEO))
            .tab_index(0)
            .cursor_pointer()
            .flex_none()
            .w(frame.width)
            .h(frame.height)
            .rounded(radius)
            .overflow_hidden()
            .border_1()
            .border_color(if empty { border } else { transparent_black() })
            .when(empty, |this| this.border_dashed())
            .bg(cx.theme().background)
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.border_color(accent))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.take_story_media(paths.paths(), cx);
            }))
            .on_click(cx.listener(|this, _, _, cx| this.choose_story_media(cx)))
            .child(body)
            .into_any_element()
    }

    /// Edit (back to the story editor that drew the media), Replace or
    /// Choose, and in an edit Keep Current once new media is picked.
    fn story_sheet_media_actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let composer = &self.stories.composer;
        let busy = composer.stage.busy();
        let has_media = composer.media.is_some();
        let mut actions = Vec::new();
        if self.stories.editor.is_some() {
            actions.push(
                Button::new("story-sheet-edit")
                    .small()
                    .icon(IconName::Pencil)
                    .label(tr(keys::Q_MEDIA_EDIT))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.story_editor_back(cx)))
                    .into_any_element(),
            );
        } else {
            actions.push(
                Button::new("story-composer-choose-media")
                    .small()
                    .icon(IconName::Image)
                    .label(if has_media || composer.is_edit() {
                        tr(keys::Q_MEDIA_REPLACE)
                    } else {
                        tr(keys::STORY_CHOOSE_MEDIA)
                    })
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_story_media(cx)))
                    .into_any_element(),
            );
        }
        if composer.is_edit() && has_media {
            actions.push(
                Button::new("story-composer-keep-media")
                    .small()
                    .ghost()
                    .label(tr(keys::Q_MEDIA_KEEP_CURRENT_MEDIA))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stories.composer.media = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        actions
    }
}
