//! Request link-preview images after layout has resolved the actual device size.
use super::*;

pub(in crate::ui) struct PreviewRequest {
    owner: WeakEntity<QuillApp>,
    screen: crate::ui::on_screen::ScreenEpoch,
    chat: ChatId,
    message: MessageId,
}

impl PreviewRequest {
    pub(in crate::ui) fn new(
        key: (i64, u64),
        screen: crate::ui::on_screen::ScreenEpoch,
        cx: &Context<QuillApp>,
    ) -> Option<Self> {
        Some(Self {
            owner: cx.entity().downgrade(),
            screen,
            chat: ChatId(key.0),
            message: MessageId(i64::try_from(key.1).ok()?),
        })
    }
}

fn device_edge(logical: Pixels, scale: f32) -> u32 {
    let value = f32::from(logical) * scale;
    if value.is_finite() {
        value.ceil().clamp(1., 4096.) as u32
    } else {
        1
    }
}

/// Observe the image's own frame, including its window's scale and zoom.
/// Defer updates until the current render has released the app entity.
pub(in crate::ui) fn observe<E: ElementExt>(frame: E, request: Option<PreviewRequest>) -> E {
    match request {
        None => frame,
        Some(request) => frame.on_prepaint(move |bounds, window, cx| {
            if !window.content_mask().bounds.intersects(&bounds) {
                return;
            }
            let scale = window.scale_factor();
            let width = device_edge(bounds.size.width, scale);
            let height = device_edge(bounds.size.height, scale);
            cx.defer(move |cx| {
                let _ = request.owner.update(cx, |app, cx| {
                    app.in_screen_scope(request.screen, cx, |app, _| {
                        app.sync_link_preview_resolution(
                            request.chat,
                            request.message,
                            width,
                            height,
                        );
                    });
                });
            });
        }),
    }
}

impl QuillApp {
    fn sync_link_preview_resolution(
        &mut self,
        chat: ChatId,
        message: MessageId,
        width: u32,
        height: u32,
    ) {
        if self.lock_waits() {
            return;
        }
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let session = &live.driver.session;
        if !session.chat_drawn(chat) {
            return;
        }
        let Some(row) = session.loaded_message(chat, message) else {
            return;
        };
        let MessageContent::Text(text) = &row.content else {
            return;
        };
        let Some(photo) = text
            .link_preview
            .as_ref()
            .and_then(|preview| preview.photo.as_ref())
        else {
            return;
        };
        let plan = session.link_preview_downloads(chat, photo, width, height);
        if let Some(id) = plan.thumbnail {
            let _ = live
                .driver
                .download_file(id, quill::connect::THUMB_DOWNLOAD_PRIORITY);
        }
        if let Some(id) = plan.quality {
            let _ = live
                .driver
                .download_file(id, quill::connect::AUTO_MEDIA_DOWNLOAD_PRIORITY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::device_edge;
    use gpui_kit::px;
    #[test]
    fn device_pixels_include_scale_and_round_up() {
        assert_eq!(device_edge(px(180.25), 2.), 361);
        assert_eq!(device_edge(px(180.), 1.), 180);
        assert_eq!(device_edge(px(180.), f32::NAN), 1);
    }
}
