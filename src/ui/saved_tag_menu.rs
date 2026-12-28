//! The menus of a Saved Messages tag (tdesktop `ShowTagMenu`).
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::*;
use quill::ids::{ChatId, MessageId};
use quill::lang::{keys, tr};
use quill::telegram::envelope::ReactionType;

/// What a tag chip on a message needs for its menu.
pub(super) struct TagChipMenu {
    pub(super) owner: WeakEntity<QuillApp>,
    pub(super) tag: ReactionType,
    pub(super) choice: Option<quill::state::ReactionChoice>,
    pub(super) chat_id: ChatId,
    pub(super) message_id: MessageId,
    pub(super) named: bool,
    pub(super) premium: bool,
    /// The messages are filtered by this tag now.
    pub(super) filtering: bool,
}

/// A tag menu's first entry: filter by `tag`, keeping `message` in its
/// place, or go back to all messages when `filtering` by it already.
pub(super) fn tag_filter_item(
    owner: WeakEntity<QuillApp>,
    tag: ReactionType,
    message: Option<MessageId>,
    filtering: bool,
) -> PopupMenuItem {
    let label = if filtering {
        tr(keys::Q_PEOPLE_TAG_SHOW_ALL)
    } else {
        tr(keys::Q_PEOPLE_FILTER_BY_TAG)
    };
    PopupMenuItem::new(label)
        .icon(IconName::Tag)
        .on_click(move |_, _, cx| {
            let _ = owner.update(cx, |this, cx| {
                if filtering {
                    this.filter_saved_tag_ui(None, cx);
                } else {
                    this.filter_saved_tag_from(tag.clone(), message, cx);
                }
            });
        })
}

/// Right-click a tag on a message: filter by it, Add or Edit Name, and
/// Remove Tag.
pub(super) fn tag_chip_menu(chip: Stateful<Div>, menu: TagChipMenu) -> AnyElement {
    chip.context_menu(move |popup, _, _| {
        let name_owner = menu.owner.clone();
        let remove_owner = menu.owner.clone();
        let name_tag = menu.tag.clone();
        let choice = menu.choice.clone();
        let (chat_id, message_id) = (menu.chat_id, menu.message_id);
        popup
            .item(tag_filter_item(
                menu.owner.clone(),
                menu.tag.clone(),
                Some(message_id),
                menu.filtering,
            ))
            .item(
                PopupMenuItem::new(if menu.named {
                    tr(keys::Q_PEOPLE_EDIT_NAME)
                } else {
                    tr(keys::Q_PEOPLE_ADD_NAME)
                })
                .icon(IconName::Pencil)
                .disabled(!menu.premium)
                .on_click(move |_, window, cx| {
                    let _ = name_owner.update(cx, |this, cx| {
                        this.open_saved_tag_name(name_tag.clone(), window, cx);
                    });
                }),
            )
            .item(
                PopupMenuItem::new(tr(keys::Q_PEOPLE_REMOVE_TAG))
                    .icon(IconName::TagX)
                    .disabled(choice.is_none())
                    .on_click(move |_, _, cx| {
                        let Some(choice) = choice.clone() else {
                            return;
                        };
                        let _ = remove_owner.update(cx, |this, cx| {
                            this.toggle_reaction(chat_id, message_id, choice, cx);
                        });
                    }),
            )
    })
    .occlude(true)
    .into_any_element()
}
