//! The sidebar header row: main menu, optional lock and proxy buttons, and
//! the Chats / Contacts / Calls tabs, fitted to any sidebar width.
//!
//! The side buttons never shrink. The tabs take the rest of the row and drop
//! to icon-only (with tooltips) when the labelled strip would not fit. The
//! decision is a pure function of the sidebar width and the visible buttons,
//! so it is recomputed on every render.
//!
//! A style can keep icons alone or hide the tabs (`sidebar_tabs.mode`). Without
//! them the buttons stand beside the search field, and Contacts and Calls,
//! reached from the main menu, get a header that leads back to the chats.

use super::*;
use crate::ui::chat_list_state::SidebarTab;
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use quill::style::{Shape, SidebarTabsMode};

/// Gap between header children (`gap_1`).
const HEADER_GAP: f32 = 4.;
/// Estimated width of one label character in the tab strip (`text_sm`, at
/// either density: Small tabs keep it).
const TAB_CHAR_WIDTH: f32 = 7.;
/// Minimum comfortable width for the search field when sharing a row with
/// the main menu and side buttons (`sidebar_tabs.mode: hidden`). Below this,
/// the buttons lift to the header row above the search field (still with no
/// tabs) so the search field is never squeezed at narrow widths.
const MIN_SEARCH_WITH_MENU_WIDTH: f32 = 120.;
/// Trailing spacing (`ml_2`) before the compact story stack or add-story
/// button inside `sidebar_search_field`.
const SEARCH_TRAILING_GAP: f32 = 8.;
/// Horizontal padding (`2 * COMPACT_PAD`) around the compact story stack.
const STORY_COMPACT_PAD_TOTAL: f32 = 6.;
/// Width of the small add-story icon button beside the search field.
const ADD_STORY_BUTTON_WIDTH: f32 = 24.;
/// Width reserved for the search close button (`8 + 24`, matching `CLOSE_SLOT`).
const SEARCH_CLOSE_SLOT: f32 = 32.;

/// Width the labelled tab strip needs for these (translated) labels. Tabs grow
/// from their natural width, so the estimate is the sum over all of them; language
/// packs with longer words push the icon-only breakpoint up.
pub(super) fn labelled_tabs_width(labels: &[&str], m: &Shape) -> f32 {
    labels
        .iter()
        .map(|label| label.chars().count() as f32 * TAB_CHAR_WIDTH + m.controls.tab_padding())
        .sum()
}

/// Whether the tab strip must show icons instead of labels. The sidebar's
/// insets and the header's icon buttons come from the density.
fn tabs_icon_only(sidebar_width: f32, side_buttons: usize, labelled_width: f32, m: &Shape) -> bool {
    let side = side_buttons as f32 * (m.controls.icon_button() + HEADER_GAP);
    m.sidebar_tabs_mode == SidebarTabsMode::Icons
        || sidebar_width - 2. * m.sidebar_side_padding - side < labelled_width
}

/// Whether the search field still has comfortable room beside the header
/// buttons (`main-menu`, optional lock and proxy) and any trailing slot
/// (story stack, add-story button, or search close button).
fn menu_fits_in_search_row(
    sidebar_width: f32,
    side_buttons: usize,
    trailing_width: f32,
    m: &Shape,
) -> bool {
    let side = side_buttons as f32 * (m.controls.icon_button() + HEADER_GAP);
    sidebar_width - 2. * m.sidebar_side_padding - side - trailing_width
        >= MIN_SEARCH_WITH_MENU_WIDTH
}

impl QuillApp {
    /// The style hides the Chats / Contacts / Calls tabs, once signed in.
    pub(in crate::ui) fn sidebar_tabs_hidden(&self) -> bool {
        self.pane_mode() == PaneMode::Ready
            && self.shape().sidebar_tabs_mode == SidebarTabsMode::Hidden
    }

    /// Estimated horizontal space consumed by the trailing slot inside
    /// `sidebar_search_field` (search close button, compact story stack, or
    /// add-story button).
    fn search_row_trailing_width(&self) -> f32 {
        if self.search_is_open() {
            return SEARCH_CLOSE_SLOT;
        }
        if self.story_strip_available() {
            let opacity = self.story_stack_opacity();
            if opacity > 0.0 {
                let shown = quill::stories_strip::compact_count(self.stories.strip.tiles.len());
                let width = quill::stories_strip::compact_width(shown);
                return SEARCH_TRAILING_GAP + (width + STORY_COMPACT_PAD_TOTAL) * opacity;
            }
            return 0.;
        }
        let shows_add_story = self.session().and_then(|s| s.my_user_id).is_some()
            && self.chat_list.view.filter() != super::app::ChatListFilter::Archived
            && !self.chat_prefs.add_story_button_hidden;
        if shows_add_story {
            SEARCH_TRAILING_GAP + ADD_STORY_BUTTON_WIDTH
        } else {
            0.
        }
    }

    /// Whether the header's buttons stand in the search field's row, which
    /// takes the header's place. Only the plain chat list has that field,
    /// and only when the search field still has room beside the buttons.
    pub(super) fn menu_in_search_row(&self) -> bool {
        if !(self.sidebar_tabs_hidden()
            && self.chat_list.tab == SidebarTab::Chats
            && !self.newsfeed.is_open()
            && !self.list_is_pictures())
        {
            return false;
        }
        let lock = self.account.passcode.enabled;
        let proxy = self.session().is_some_and(|s| s.settings.proxy.shield());
        let side_buttons = 1 + usize::from(lock) + usize::from(proxy);
        let trailing = self.search_row_trailing_width();
        menu_fits_in_search_row(
            f32::from(self.list_width()),
            side_buttons,
            trailing,
            &self.shape(),
        )
    }

    /// What stands beside the search field for stories.
    pub(super) fn story_search_slot(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.search_is_open() {
            return None;
        }
        self.story_compact_stack(cx)
            .or_else(|| self.add_story_search_button(cx))
    }

    /// The main menu, the lock and the proxy shield around the search field.
    pub(super) fn search_row_with_menu(
        &self,
        search: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lock = self.account.passcode.enabled;
        div()
            .debug_selector(|| "sidebar-menu-search-row".into())
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .w_full()
            .min_w_0()
            .child(div().flex_none().child(self.main_navigation_menu(cx)))
            .when(lock, |this| {
                this.child(div().flex_none().child(self.lock_button(cx)))
            })
            .child(div().flex_1().min_w_0().child(search))
            .children(
                self.proxy_shield_button(cx)
                    .map(|button| div().flex_none().child(button)),
            )
            .into_any_element()
    }

    /// Contacts or Calls with the tabs hidden: a way back to the chats and
    /// the list's name.
    fn back_to_chats_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let title = match self.chat_list.tab {
            SidebarTab::Contacts => tr(keys::MENU_CONTACTS),
            SidebarTab::Calls => tr(keys::MENU_CALLS),
            SidebarTab::Chats => tr(keys::RECENT_CHATS),
        };
        let back = tr(keys::Q_STYLE_BACK_TO_CHATS);
        div()
            .debug_selector(|| "sidebar-back-header".into())
            .flex()
            .items_center()
            .gap_1()
            .w_full()
            .min_w_0()
            .child(
                Button::new("sidebar-back-to-chats")
                    .icon(IconName::ArrowLeft)
                    .ghost()
                    .with_size(self.control_size())
                    .tooltip(back)
                    .accessibility_label(back)
                    .debug_selector(|| "sidebar-back-to-chats".into())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.back_to_chats_tab(window, cx);
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_semibold()
                    .child(title),
            )
            .when(self.account.passcode.enabled, |this| {
                this.child(div().flex_none().child(self.lock_button(cx)))
            })
            .children(
                self.proxy_shield_button(cx)
                    .map(|button| div().flex_none().child(button)),
            )
            .into_any_element()
    }

    /// Back from Contacts or Calls to the chats, with the keys on the list.
    pub(in crate::ui) fn back_to_chats_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_chats_tab(cx);
        self.focus_chat_list(window, cx);
    }

    /// The header row above the chat list.
    pub(super) fn sidebar_header(&self, mode: PaneMode, cx: &mut Context<Self>) -> AnyElement {
        let hidden = self.sidebar_tabs_hidden();
        if hidden && self.chat_list.tab != SidebarTab::Chats {
            return self.back_to_chats_header(cx);
        }
        let ready = mode == PaneMode::Ready;
        let lock = ready && self.account.passcode.enabled;
        let proxy = self.proxy_shield_button(cx);
        let side_buttons = usize::from(ready) + usize::from(lock) + usize::from(proxy.is_some());
        let m = self.shape();
        let labelled_width = labelled_tabs_width(
            &[
                tr(keys::RECENT_CHATS),
                tr(keys::MENU_CONTACTS),
                tr(keys::MENU_CALLS),
            ],
            &m,
        );
        let icon_only = tabs_icon_only(
            f32::from(self.list_width()),
            side_buttons,
            labelled_width,
            &m,
        );
        div()
            .flex()
            .items_center()
            .gap_1()
            .w_full()
            .min_w_0()
            .when(ready, |this| {
                this.child(div().flex_none().child(self.main_navigation_menu(cx)))
            })
            .when(lock, |this| {
                this.child(div().flex_none().child(self.lock_button(cx)))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .truncate()
                    .when(!hidden, |this| {
                        this.debug_selector(|| "sidebar-tabs".into())
                            .child(self.list_tabs(icon_only, cx))
                    }),
            )
            .children(proxy.map(|button| div().flex_none().child(button)))
            .into_any_element()
    }

    /// The Chats / Contacts / Calls strip as a kit segmented `TabBar`. Other
    /// modes keep the plain "Chats" title.
    fn list_tabs(&self, icon_only: bool, cx: &mut Context<Self>) -> AnyElement {
        if self.pane_mode() != PaneMode::Ready {
            return div()
                .font_semibold()
                .child(tr(keys::RECENT_CHATS))
                .into_any_element();
        }
        let selected = match self.chat_list.tab {
            SidebarTab::Chats => 0,
            SidebarTab::Contacts => 1,
            SidebarTab::Calls => 2,
        };
        let weak = cx.weak_entity();
        let tab = |ix: usize, icon: IconName, label: &'static str| {
            if icon_only {
                // Spread the icons evenly across the segmented bar.
                Tab::new()
                    .flex_1()
                    .icon(icon)
                    .aria_label(label)
                    .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
            } else {
                // Each label keeps its natural width and the tabs share the
                // rest of the bar, so it never ends in empty space. The
                // selected label is heavier, so the selection reads by its
                // text as well as its capsule.
                Tab::new().flex_grow(1.).aria_label(label).child(
                    div()
                        .when(ix == selected, |this| this.font_semibold())
                        .child(label),
                )
            }
        };
        let bar = TabBar::new("list-tabs")
            .w_full()
            .segmented()
            .glass_selection()
            .selection_fill(crate::ui::glass::recipes::selection_fill(
                &cx.theme().colors,
            ));
        crate::ui::chrome::list_parts::segmented_tabs(bar, &self.shape(), cx.theme())
            .with_size(self.control_size())
            .selected_index(selected)
            .child(tab(0, IconName::MessageCircle, tr(keys::RECENT_CHATS)))
            .child(tab(1, IconName::Users, tr(keys::MENU_CONTACTS)))
            // Recent-calls tab (server-side `searchCallMessages` history +
            // call settings).
            .child(tab(2, IconName::Phone, tr(keys::MENU_CALLS)))
            .on_click(move |ix, _window, cx| {
                let _ = weak.update(cx, |this, cx| match ix {
                    0 => this.open_chats_tab(cx),
                    1 => this.open_contacts_tab(cx),
                    _ => this.open_calls_tab(cx),
                });
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{labelled_tabs_width, menu_fits_in_search_row, tabs_icon_only};
    use quill::density::Density;
    use quill::settings::{MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH};
    use quill::style::{Shape, classic};

    fn standard() -> &'static Shape {
        classic(Density::Standard)
    }

    fn compact() -> &'static Shape {
        classic(Density::Compact)
    }

    /// "Chats", "Contacts", "Calls".
    fn english(m: &Shape) -> f32 {
        labelled_tabs_width(&["Chats", "Contacts", "Calls"], m)
    }

    #[test]
    fn a_style_keeps_icons_at_any_width() {
        for base in [standard(), compact()] {
            let mut m = base.clone();
            m.sidebar_tabs_mode = quill::style::SidebarTabsMode::Icons;
            assert!(tabs_icon_only(MAX_SIDEBAR_WIDTH, 1, english(&m), &m));
        }
    }

    #[test]
    fn english_labels_need_228_or_216_in_small_tabs() {
        assert_eq!(english(standard()), 228.);
        assert_eq!(english(compact()), 216.);
    }

    #[test]
    fn minimum_width_with_every_side_button_uses_icons() {
        for m in [standard(), compact()] {
            assert!(tabs_icon_only(MIN_SIDEBAR_WIDTH, 3, english(m), m));
            assert!(tabs_icon_only(MIN_SIDEBAR_WIDTH, 1, english(m), m));
        }
    }

    #[test]
    fn wide_sidebar_keeps_labels_even_with_every_side_button() {
        for m in [standard(), compact()] {
            assert!(!tabs_icon_only(MAX_SIDEBAR_WIDTH, 3, english(m), m));
        }
    }

    #[test]
    fn one_button_breakpoint_is_pinned() {
        // 24 padding + 36 for the menu button + 228 of labels.
        assert!(tabs_icon_only(240., 1, english(standard()), standard()));
        assert!(tabs_icon_only(287., 1, english(standard()), standard()));
        assert!(!tabs_icon_only(288., 1, english(standard()), standard()));
        // 16 padding + 28 for the Small menu button + 216 of Small tabs.
        assert!(tabs_icon_only(259., 1, english(compact()), compact()));
        assert!(!tabs_icon_only(260., 1, english(compact()), compact()));
    }

    #[test]
    fn longer_translations_push_the_breakpoint_up() {
        let german = labelled_tabs_width(&["Unterhaltungen", "Kontakte", "Anrufliste"], standard());
        assert!(german > english(standard()));
        assert!(!tabs_icon_only(288., 1, english(standard()), standard()));
        assert!(tabs_icon_only(288., 1, german, standard()));
        assert!(!tabs_icon_only(
            288. + (german - english(standard())),
            1,
            german,
            standard()
        ));
    }

    #[test]
    fn more_side_buttons_never_make_labels_fit_again() {
        for m in [standard(), compact()] {
            let mut width = MIN_SIDEBAR_WIDTH;
            while width <= MAX_SIDEBAR_WIDTH {
                for buttons in 0..3 {
                    if tabs_icon_only(width, buttons, english(m), m) {
                        assert!(
                            tabs_icon_only(width, buttons + 1, english(m), m),
                            "{width} {buttons}"
                        );
                    }
                }
                width += 1.;
            }
        }
    }

    #[test]
    fn widening_never_hides_labels_again() {
        for m in [standard(), compact()] {
            let mut was_labelled = false;
            let mut width = MIN_SIDEBAR_WIDTH;
            while width <= MAX_SIDEBAR_WIDTH {
                let labelled = !tabs_icon_only(width, 3, english(m), m);
                assert!(labelled || !was_labelled, "{width}");
                was_labelled = labelled;
                width += 1.;
            }
        }
    }

    #[test]
    fn narrow_hidden_tabs_row_lifts_buttons_when_search_would_squeeze() {
        for m in [standard(), compact()] {
            // Single menu button with no trailing slot still fits on one row at minimum width.
            assert!(menu_fits_in_search_row(MIN_SIDEBAR_WIDTH, 1, 0., m));
            // Menu + lock + proxy + compact story stack (~74 px) would squeeze search below 120 px.
            assert!(!menu_fits_in_search_row(MIN_SIDEBAR_WIDTH, 3, 74., m));
            // Widening to max sidebar width fits everything cleanly on one row again.
            assert!(menu_fits_in_search_row(MAX_SIDEBAR_WIDTH, 3, 74., m));
        }
    }

    #[test]
    fn menu_in_search_row_fit_is_monotonic_with_width_and_buttons() {
        for m in [standard(), compact()] {
            let mut fit_seen = false;
            let mut width = MIN_SIDEBAR_WIDTH;
            while width <= MAX_SIDEBAR_WIDTH {
                let fits = menu_fits_in_search_row(width, 3, 74., m);
                assert!(fits || !fit_seen, "{width}");
                fit_seen = fits;
                for buttons in 1..3 {
                    if !menu_fits_in_search_row(width, buttons, 74., m) {
                        assert!(
                            !menu_fits_in_search_row(width, buttons + 1, 74., m),
                            "{width} {buttons}"
                        );
                    }
                }
                width += 1.;
            }
        }
    }
}
