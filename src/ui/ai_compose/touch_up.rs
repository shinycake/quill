//! AI on the text in the message field, where it stands: the menu of the AI
//! button and of a dictation's "Enhance", and the one engine behind both.
//!
//! What is rewritten is the selection if there is one, else the dictated
//! part if words were dictated, else the whole field. The answer replaces
//! exactly that as one undo step, and "Restore Original" brings it back.
//! Another style starts from the original again. The field stays usable
//! meanwhile: a change elsewhere in it moves the piece along, a change of
//! the piece itself, another chat or a send drops the answer.
#![deny(clippy::indexing_slicing)]

use crate::ui::app::QuillApp;
use crate::ui::composer_field::{doc_content, field_doc};
use crate::ui::dictation::words::Then;
use crate::ui::status_note::{NoteClick, StatusNote};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::*;
use gpui_kit::*;
use quill::ai_compose::{AiBoxError, AiComposeMode, TouchUp, default_translate_to, prefs};
use quill::composer_doc::ComposerDoc;
use quill::dictation::field::follow;
use quill::ids::RequestId;
use quill::lang::{keys, tr, tr_with};
use std::ops::Range;
use std::time::Duration;

/// tdesktop `kStyleTimeout`.
const TIMEOUT: Duration = Duration::from_secs(25);

/// AI on a piece of the message field. It belongs to the chat's view
/// (`ChatUi`), as the field's text does.
pub(in crate::ui) struct TouchedUp {
    /// The field as last seen, to tell what the person changed.
    field: String,
    /// Where the piece is.
    at: Range<usize>,
    extent: Extent,
    /// The piece as the person had it.
    original: ComposerDoc,
    /// Who wrote what `field` holds.
    author: Author,
    stage: TouchStage,
}

/// Who changed the field last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Author {
    Ai,
    /// The person, or dictation.
    Hand,
}

/// How much of the field the piece is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Extent {
    /// All of it: whatever is typed changes the piece.
    Whole,
    /// The selection or the dictated part.
    Part,
}

enum TouchStage {
    /// The request is out; only its answer changes the piece.
    Asked {
        request: RequestId,
        /// The piece holds an earlier rewrite, which an error leaves there.
        over: Holds,
        _give_up: Task<()>,
    },
    /// The rewrite stands in the field.
    Done,
}

/// What the piece holds while another rewrite is on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    Original,
    Rewrite,
}

/// What the row over the field shows of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum TouchShown {
    Rewriting,
    Restorable,
}

impl QuillApp {
    /// Whether AI tools may be used on the field in place.
    pub(in crate::ui) fn ai_tools_here(&self) -> bool {
        prefs::tools_on()
            && self.open_chat_id().is_some()
            && !self.open_chat_is_secret()
            && !self.chat_ui.rich.editor_open()
    }

    pub(in crate::ui) fn touch_shown(&self) -> Option<TouchShown> {
        let touched = self.chat_ui.touched.as_ref()?;
        Some(match &touched.stage {
            TouchStage::Asked { .. } => TouchShown::Rewriting,
            TouchStage::Done => TouchShown::Restorable,
        })
    }

    /// An entry of the menu.
    pub(in crate::ui) fn touch_up(
        &mut self,
        touch: TouchUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if quill::agent::ui_driver::guard::refuse_if_injecting("rewrite the message with AI") {
            return;
        }
        prefs::update(|prefs| prefs.tooltip_hidden = true);
        if !self.ai_tools_here() {
            return;
        }
        // Dictation ends first, with its last words.
        if self.finish_dictation(Then::TouchUp(touch.clone()), cx) {
            return;
        }
        let (doc, text, selected) = {
            let input = self.composer.read(cx);
            (
                field_doc(input),
                input.value().to_string(),
                input.selected_range(),
            )
        };
        self.follow_touched(&text, selected.end);
        let (at, extent) = if !selected.is_empty() {
            (selected, Extent::Part)
        } else if let Some(region) = self.words_region() {
            (region, Extent::Part)
        } else {
            (0..text.len(), Extent::Whole)
        };
        // The same piece again starts from what it was.
        let (at, original, over) = match self.chat_ui.touched.take() {
            Some(before) if before.at == at => {
                let over = match &before.stage {
                    TouchStage::Asked { over, .. } => *over,
                    TouchStage::Done => Holds::Rewrite,
                };
                (before.at, before.original, over)
            }
            _ => (at.clone(), doc.slice(at), Holds::Original),
        };
        let markup = original.to_markup();
        let Some(chat_id) = self.open_chat_id().filter(|_| !markup.trim().is_empty()) else {
            return;
        };
        let asked = match self.window_client_mut() {
            Some(live) => live.driver.ai_touch_up(chat_id, &markup, &touch).ok(),
            // A screenshot demo answers through its session.
            None => self
                .window_demo_mut()
                .map(|session| session.request(quill::state::RequestPurpose::Other, Some(chat_id))),
        };
        let stage = match asked {
            Some(request) => {
                let timer = cx.background_executor().timer(TIMEOUT);
                let give_up = self.spawn_scoped_in(window, cx, async move |this, cx| {
                    timer.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.settle_touch_up(
                            request,
                            Err(AiBoxError::Other(String::new())),
                            window,
                            cx,
                        );
                    });
                });
                TouchStage::Asked {
                    request,
                    over,
                    _give_up: give_up,
                }
            }
            None => {
                self.ai_compose_error_toast(&AiBoxError::Other(String::new()), window, cx);
                if over == Holds::Original {
                    cx.notify();
                    return;
                }
                TouchStage::Done
            }
        };
        self.chat_ui.touched = Some(Box::new(TouchedUp {
            field: text,
            at,
            extent,
            original,
            author: Author::Hand,
            stage,
        }));
        cx.notify();
    }

    /// The person, or dictation, changed the field.
    pub(in crate::ui) fn follow_touched(&mut self, text: &str, caret: usize) {
        let Some(touched) = self.chat_ui.touched.as_deref_mut() else {
            return;
        };
        if touched.field == text {
            return;
        }
        let followed = follow(touched.at.clone(), &touched.field, text, caret);
        touched.field = text.to_owned();
        touched.author = Author::Hand;
        touched.at = followed.at;
        let here = text.get(touched.at.clone()).unwrap_or_default();
        let over = match &touched.stage {
            // The answer would be to other text.
            TouchStage::Asked { .. } => followed.touched || touched.extent == Extent::Whole,
            // Undone, or nothing is left to restore into.
            TouchStage::Done => here == touched.original.text || here.is_empty(),
        };
        if over {
            self.chat_ui.touched = None;
        }
    }

    /// Once per frame of the window: the answer, and what a silent change of
    /// the field (a send, another draft) left over.
    pub(in crate::ui) fn touch_up_upkeep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat_ui.touched.is_none() {
            return;
        }
        let (text, caret) = {
            let input = self.composer.read(cx);
            (input.value(), input.selected_range().end)
        };
        self.follow_touched(&text, caret);
        let Some(TouchStage::Asked { request, .. }) =
            self.chat_ui.touched.as_ref().map(|touched| &touched.stage)
        else {
            return;
        };
        let request = *request;
        let answer = super::session_mut(self)
            .and_then(|session| session.messages.ai_compose.touch_answers.take(request));
        if let Some(answer) = answer {
            self.settle_touch_up(request, answer, window, cx);
        }
    }

    fn settle_touch_up(
        &mut self,
        request: RequestId,
        answer: Result<(String, Vec<quill::text::TextEntity>), AiBoxError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(touched) = self.chat_ui.touched.as_deref_mut() else {
            return;
        };
        let TouchStage::Asked {
            request: asked,
            over,
            ..
        } = &touched.stage
        else {
            return;
        };
        if *asked != request {
            return;
        }
        let over = *over;
        let (text, entities) = match answer {
            Ok((text, entities)) if !text.trim().is_empty() => (text, entities),
            other => {
                match over {
                    Holds::Rewrite => touched.stage = TouchStage::Done,
                    Holds::Original => self.chat_ui.touched = None,
                }
                let error = other.err().unwrap_or(AiBoxError::Other(String::new()));
                self.ai_compose_error_toast(&error, window, cx);
                cx.notify();
                return;
            }
        };
        touched.stage = TouchStage::Done;
        let piece = ComposerDoc::from_entities(&text, &entities);
        self.write_piece(&piece, window, cx);
    }

    /// A screenshot demo's answer.
    pub(in crate::ui) fn demo_touch_answer(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(TouchStage::Asked { request, .. }) =
            self.chat_ui.touched.as_ref().map(|touched| &touched.stage)
        {
            let request = *request;
            self.settle_touch_up(request, Ok((text.to_owned(), Vec::new())), window, cx);
        }
    }

    /// Put `piece` where the touched piece is, as one undo step.
    fn write_piece(&mut self, piece: &ComposerDoc, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.chat_ui.touched.as_ref().map(|one| one.at.clone()) else {
            return;
        };
        self.replace_composer_content(at.clone(), doc_content(piece), window, cx);
        let text = self.composer.read(cx).value().to_string();
        let end = at.start + piece.text.len();
        if let Some(touched) = self.chat_ui.touched.as_deref_mut() {
            touched.field = text.clone();
            touched.author = Author::Ai;
            touched.at = at.start..end;
        }
        self.composer.update(cx, |input, cx| {
            input.set_selected_range(end..end, cx);
        });
        self.words_rewritten(at, piece.text.len(), &text);
        cx.notify();
    }

    /// "Restore Original": a step of its own, like the rewrite.
    pub(in crate::ui) fn restore_touched(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(original) = self
            .chat_ui
            .touched
            .as_ref()
            .filter(|touched| matches!(touched.stage, TouchStage::Done))
            .map(|touched| touched.original.clone())
        else {
            return;
        };
        self.write_piece(&original, window, cx);
        self.chat_ui.touched = None;
        cx.notify();
    }

    /// The field holds what AI wrote: nobody typed it.
    pub(in crate::ui) fn touch_wrote(&self, text: &str) -> bool {
        self.chat_ui
            .touched
            .as_ref()
            .is_some_and(|one| one.author == Author::Ai && one.field == text)
    }

    /// The entries of the AI button's menu. `dictated` text is enhanced
    /// (misheard words, fillers); typed text is fixed.
    pub(in crate::ui) fn ai_menu(
        &self,
        dictated: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu) -> PopupMenu + 'static {
        let app = self.scoped_app(cx);
        let styles: Vec<(String, String)> = self
            .window_session()
            .map(|session| {
                let styles = session.messages.ai_compose.styles.styles();
                styles
                    .iter()
                    .filter(|style| !style.title.is_empty())
                    .map(|style| (style.name.clone(), style.title.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let text = self.composer.read(cx).value();
        let language = default_translate_to(
            quill::translate::detect_language(&text),
            &self.translate_ui_language(),
        );
        move |menu| {
            let entry = |label: SharedString, touch: TouchUp| {
                let app = app.clone();
                PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    let touch = touch.clone();
                    let _ = app.update(cx, |this, cx| this.touch_up(touch, window, cx));
                })
            };
            let first = if dictated {
                entry(tr(keys::DICTATION_ENHANCE).into(), TouchUp::Enhance)
            } else {
                entry(tr(keys::AI_COMPOSE_TAB_FIX).into(), TouchUp::Fix)
            };
            let name = quill::translate::language_name(&language);
            let menu = menu
                .scrollable(true)
                .max_h(px(360.))
                .item(first.icon(IconName::Sparkles))
                .item(
                    entry(
                        tr_with(keys::Q_AI_COMPOSE_MENU_TRANSLATE, &[("language", &name)]).into(),
                        TouchUp::Translate(language.clone()),
                    )
                    .icon(IconName::Languages),
                )
                .item(
                    PopupMenuItem::new(tr(keys::Q_AI_COMPOSE_MENU_OTHER_LANGUAGE)).on_click({
                        let app = app.clone();
                        move |_, window, cx| {
                            let _ = app.update(cx, |this, cx| {
                                this.open_ai_languages(window, cx);
                            });
                        }
                    }),
                )
                .separator();
            let menu = styles.iter().fold(menu, |menu, (name, title)| {
                menu.item(entry(title.clone().into(), TouchUp::Style(name.clone())))
            });
            let menu = if styles.is_empty() {
                menu
            } else {
                menu.separator()
            };
            let (all, hide) = (app.clone(), app.clone());
            menu.item(
                PopupMenuItem::new(tr(keys::Q_AI_COMPOSE_MENU_ALL)).on_click(
                    move |_, window, cx| {
                        let _ = all.update(cx, |this, cx| this.open_ai_compose(window, cx));
                    },
                ),
            )
            .separator()
            .item(
                PopupMenuItem::new(tr(keys::Q_AI_TOOLS_HIDE)).on_click(move |_, _, cx| {
                    let _ = hide.update(cx, |this, cx| this.hide_ai_tools(cx));
                }),
            )
        }
    }

    /// The full window on its Translate tab, with the languages open.
    fn open_ai_languages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_ai_compose(window, cx);
        self.ai_compose_update(window, cx, |ai| ai.set_mode(AiComposeMode::Translate));
        self.set_ai_compose_view(crate::ui::ai_compose_state::AiComposeView::Languages, cx);
    }

    /// "Restore Original", or that a rewrite is on its way.
    pub(in crate::ui) fn touch_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match self.touch_shown()? {
            TouchShown::Rewriting => Button::new("ai-touch-working")
                .label(tr(keys::DICTATION_ENHANCING))
                .ghost()
                .xsmall()
                .loading(true)
                .accessibility_label(tr(keys::DICTATION_ENHANCING))
                .into_any_element(),
            TouchShown::Restorable => Button::new("ai-touch-restore")
                .label(tr(keys::DICTATION_ORIGINAL))
                .icon(IconName::Undo2)
                .ghost()
                .xsmall()
                .accessibility_label(tr(keys::DICTATION_ORIGINAL))
                .on_click(cx.listener(|this, _, window, cx| this.restore_touched(window, cx)))
                .into_any_element(),
        })
    }

    /// "Hide AI tools": at once, without a question, and the way back is in
    /// the note.
    pub(in crate::ui) fn hide_ai_tools(&mut self, cx: &mut Context<Self>) {
        self.switch_ai_tools(false, cx);
        self.set_note(StatusNote::info(tr(keys::Q_AI_TOOLS_HIDDEN)).with_click(
            NoteClick::AiToolsOn {
                action_label: tr(keys::EMOJI_STATUS_UNDO),
                style: None,
            },
        ));
        cx.notify();
    }

    /// The switch in Settings, the menu entry and the note's link. Off, what
    /// was asked is not waited for, in any window.
    pub(in crate::ui) fn switch_ai_tools(&mut self, on: bool, cx: &mut Context<Self>) {
        prefs::set_tools(on);
        if !on {
            self.ai_compose.open = None;
            self.ai_compose.preview = None;
            self.ai_compose.apply_in_place = None;
            self.drop_live_polish();
        }
        self.in_every_window(cx, |app, cx| {
            if !on {
                app.chat_ui.ai_ask = Default::default();
                let asked = app
                    .chat_ui
                    .touched
                    .take_if(|touched| matches!(touched.stage, TouchStage::Asked { .. }));
                // A rewrite that stands in the field is the person's text.
                if let Some(TouchStage::Asked {
                    over: Holds::Rewrite,
                    ..
                }) = asked.as_deref().map(|touched| &touched.stage)
                    && let Some(mut touched) = asked
                {
                    touched.stage = TouchStage::Done;
                    app.chat_ui.touched = Some(touched);
                }
            }
            if let Some(session) = super::session_mut(app) {
                if on {
                    session.messages.summaries.revision += 1;
                } else {
                    session.forget_asked_summaries();
                }
                session.messages.ai_compose.forget_asked_transcript_fixes();
            }
            cx.notify();
        });
        cx.notify();
    }

    /// Settings, Chats: "AI tools".
    pub(in crate::ui) fn ai_tools_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .p_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().child(tr(keys::Q_AI_TOOLS_SHOW)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(tr(keys::Q_AI_TOOLS_ABOUT)),
                    ),
            )
            .child(
                switch::Switch::new("chats-ai-tools")
                    .checked(prefs::tools_on())
                    .accessibility_label(tr(keys::Q_AI_TOOLS_SHOW))
                    .on_click(cx.listener(|this, on: &bool, _, cx| this.switch_ai_tools(*on, cx))),
            );
        self.setting_spot(&["chats.ai_tools"], row, cx)
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "touch_up_tests.rs"]
mod tests;
