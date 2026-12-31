//! The Restrict / Ban box's durations: a row of tabs where the five labels
//! fit the width the box really gives them, else choices that wrap. Which it
//! is depends on the language and the font, not on the window's width.
#![deny(clippy::indexing_slicing)]

use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::*;
use quill::moderation::RestrictUntil;
use std::rc::Rc;

type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The gap between wrapped choices, as the kit's `RadioGroup` spaces them.
const GAP: Rems = rems(0.75);

fn choices() -> impl Iterator<Item = RestrictUntil> {
    RestrictUntil::PRESETS
        .into_iter()
        .chain([RestrictUntil::Custom(0)])
}

/// The five durations, `selected` one marked.
#[derive(Clone)]
pub(super) struct Durations {
    pub(super) selected: usize,
    pub(super) disabled: bool,
    pub(super) on_pick: OnPick,
}

impl Durations {
    fn tabs(&self, id: &'static str) -> TabBar {
        let on_pick = self.on_pick.clone();
        let mut bar = TabBar::new(id).segmented();
        for choice in choices() {
            bar = bar.child(Tab::new().label(choice.label()).disabled(self.disabled));
        }
        bar.selected_index(self.selected)
            .on_click(move |index, window, cx| on_pick(*index, window, cx))
    }

    fn wrapped(&self) -> RadioGroup {
        let on_pick = self.on_pick.clone();
        let mut group = RadioGroup::horizontal("g1-restrict-until-wrapped")
            .selected_index(Some(self.selected))
            .disabled(self.disabled)
            .on_click(move |index: &usize, window, cx| on_pick(*index, window, cx));
        for (index, choice) in choices().enumerate() {
            group =
                group.child(Radio::new(("g1-restrict-until-choice", index)).label(choice.label()));
        }
        group
    }

    /// The row's own width, and each wrapped choice's size.
    fn measure(&self, window: &mut Window, cx: &mut App) -> (Size<Pixels>, Vec<Size<Pixels>>) {
        let natural = size(AvailableSpace::MaxContent, AvailableSpace::MinContent);
        let tabs = self
            .tabs("g1-restrict-until-measure")
            .into_any_element()
            .layout_as_root(natural, window, cx);
        let radios = choices()
            .enumerate()
            .map(|(index, choice)| {
                Radio::new(("g1-restrict-until-measure-choice", index))
                    .label(choice.label())
                    .into_any_element()
                    .layout_as_root(natural, window, cx)
            })
            .collect();
        (tabs, radios)
    }
}

/// The height of `items` wrapped into rows `width` wide, `gap` apart.
fn wrapped_height(items: &[Size<Pixels>], width: Pixels, gap: Pixels) -> Pixels {
    let (mut height, mut row_width, mut row_height) = (px(0.), px(0.), px(0.));
    for item in items {
        if row_width > px(0.) && row_width + gap + item.width > width {
            height += row_height + gap;
            (row_width, row_height) = (px(0.), px(0.));
        }
        if row_width > px(0.) {
            row_width += gap;
        }
        row_width += item.width;
        row_height = row_height.max(item.height);
    }
    height + row_height
}

fn fits(row: Size<Pixels>, width: Pixels) -> bool {
    row.width <= width + px(0.5)
}

impl Element for Durations {
    /// The tabs' own size.
    type RequestLayoutState = Size<Pixels>;
    type PrepaintState = AnyElement;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Size<Pixels>) {
        let (tabs, radios) = self.measure(window, cx);
        let gap = GAP.to_pixels(window.rem_size());
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let layout = window.request_measured_layout(style, move |known, available, _, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                AvailableSpace::MinContent => radios
                    .iter()
                    .fold(px(0.), |widest, radio| widest.max(radio.width)),
                AvailableSpace::MaxContent => tabs.width,
            });
            let height = if fits(tabs, width) {
                tabs.height
            } else {
                wrapped_height(&radios, width, gap)
            };
            size(width, height)
        });
        (layout, tabs)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        tabs: &mut Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let width = bounds.size.width;
        // In a column, so either choice stretches across it.
        let column = div().w(width).flex().flex_col();
        let mut shown = if fits(*tabs, width) {
            column.child(self.tabs("g1-restrict-until"))
        } else {
            column.child(self.wrapped())
        }
        .into_any_element();
        let space = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
        shown.layout_as_root(space, window, cx);
        shown.prepaint_at(bounds.origin, window, cx);
        shown
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Size<Pixels>,
        shown: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        shown.paint(window, cx);
    }
}
