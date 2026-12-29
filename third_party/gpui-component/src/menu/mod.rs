use gpui::App;

mod app_menu_bar;
mod context_menu;
mod dropdown_menu;
mod menu_item;
mod popup_menu;
mod submenu_aim;
mod window_menu;

pub use app_menu_bar::AppMenuBar;
pub use context_menu::{ContextMenu, ContextMenuExt, ContextMenuState, ShowContextMenu};
pub(crate) use context_menu::{KeyboardTrigger, open_at_position, open_from_keyboard};
pub use dropdown_menu::DropdownMenu;
pub(crate) use menu_item::MenuItemElement;
pub(crate) use popup_menu::TYPE_SELECT_TIMEOUT;
pub use popup_menu::{PopupMenu, PopupMenuItem};
pub use submenu_aim::{AimGeometry, AimPointer, SUBMENU_AIM_REST, SubmenuAim};
pub use window_menu::set_window_menu;

pub(crate) fn init(cx: &mut App) {
    app_menu_bar::init(cx);
    context_menu::init(cx);
    popup_menu::init(cx);
}
