//! Settings › Appearance: the Layout row (Classic and Floating) and, at the
//! bottom, Custom Style: its switch and, while on, the imported styles' tiles,
//! what there is to say about the chosen one, what can be done with styles and
//! the prompt that has an agent make one.

use super::layout_row::{LayoutChoice, LayoutTile, OPTIONS, PREVIEW, layout_name};
use super::style_file::{Said, StyleFile, StyleSource};
use super::style_store::{Listed, StyleWork};
use super::*;
use crate::ui::scroll_bar::ScrollBarred as _;
use crate::ui::status_note::StatusNote;
use gpui_kit::component::switch::Switch;
use quill::density::Density;
use quill::lang::{tr_with, trn};
use quill::layout_style::LayoutStyle;
use quill::style::start::StartWith;
use quill::style::{NOTES_SHOWN, Note, shown_file_name, store::StoredStyle};

/// The most room the notes take; more of them scroll.
const NOTES_HEIGHT: Pixels = px(132.);

impl LayoutTile {
    fn stored(style: &StoredStyle) -> Self {
        let (about, shape) = match &style.read {
            Ok(loaded) => (
                based_on(loaded.style.base()),
                Some(loaded.style.at_full_width(Density::Standard).clone()),
            ),
            Err(_) => (tr(keys::Q_STYLE_UNUSABLE).into(), None),
        };
        Self {
            choice: LayoutChoice::Style(style.name.clone()),
            selector: format!("style-option-{}", style.name).into(),
            name: style.name.clone().into(),
            about,
            shape,
        }
    }
}

fn based_on(layout: LayoutStyle) -> SharedString {
    tr_with(keys::Q_STYLE_BASED_ON, &[("layout", layout_name(layout))]).into()
}

impl QuillApp {
    /// What is chosen in the picker. Under `QUILL_STYLE_FILE` that is the
    /// stored choice, which waits; started with Classic, it is Classic.
    fn chosen_layout(&self) -> LayoutChoice {
        let style = self
            .appearance
            .style_name
            .as_ref()
            .filter(|_| self.appearance.custom_style_on());
        match (style, self.appearance.start_with) {
            (_, StartWith::Classic) => LayoutChoice::Layout(LayoutStyle::Classic),
            (Some(name), StartWith::Stored) => LayoutChoice::Style(name.clone()),
            (None, StartWith::Stored) => LayoutChoice::Layout(quill::layout_style::choice(
                self.appearance.layout,
                LayoutStyle::demo_override(),
            )),
        }
    }

    /// The chosen style's tile while its file is not in the folder: gone, or
    /// not read yet.
    fn absent_tile(&self, name: &str, listed: &Listed) -> LayoutTile {
        let shape = self.appearance.style.as_ref();
        let about = match (listed, shape) {
            (Listed::Read(_), None) => tr(keys::Q_STYLE_UNUSABLE).into(),
            _ => based_on(self.appearance.layout),
        };
        LayoutTile {
            choice: LayoutChoice::Style(name.to_string()),
            selector: format!("style-option-{name}").into(),
            name: name.to_string().into(),
            about,
            shape: shape.map(|style| style.at_full_width(Density::Standard).clone()),
        }
    }

    /// The Settings card's Layout row.
    pub(in crate::ui) fn appearance_layout_section(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tiles = OPTIONS.map(LayoutTile::built_in).into();
        let chosen = self.chosen_layout();
        let picker = self.layout_tiles("appearance-layout", PREVIEW, tiles, &chosen, cx);
        let section = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_semibold()
                    .text_sm()
                    .child(tr(keys::Q_PREFS_LAYOUT)),
            )
            .children(self.started_with_classic(cx))
            .child(picker)
            .children(self.layout_wallpaper_offer(false, cx));
        self.setting_spot(&["appearance.layout"], section, cx)
    }

    /// Whether the styles' controls are shown: the switch is on, or
    /// `QUILL_STYLE_FILE` names a file that is in use either way.
    fn custom_style_shown(&self) -> bool {
        self.appearance.custom_style_on() || self.preferences.styles.named.is_some()
    }

    /// The last card of Appearance: the Custom Style switch and what it
    /// opens.
    pub(in crate::ui) fn appearance_custom_style_section(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = self.custom_style_shown();
        let switch = Switch::new("appearance-custom-style")
            .checked(shown)
            .disabled(self.preferences.styles.named.is_some())
            .accessibility_label(tr(keys::Q_STYLE_CUSTOM))
            .on_click(cx.listener(|this, &on, _, cx| this.set_custom_style(on, cx)));
        let header = self.appearance_toggle_section(
            cx,
            tr(keys::Q_STYLE_CUSTOM),
            tr(keys::Q_STYLE_EXPERIMENTAL),
            switch.into_any_element(),
        );
        let header = self.setting_spot(&["appearance.styles"], header, cx);
        let body = shown.then(|| self.custom_style_body(cx));
        div()
            .debug_selector(|| "custom-style-section".into())
            .flex()
            .flex_col()
            .gap_3()
            .child(header)
            .children(body)
            .into_any_element()
    }

    /// Everything about styles from files.
    fn custom_style_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let listed = self.stored_styles(cx);
        let mut tiles: Vec<LayoutTile> = match &listed {
            Listed::Read(styles) => styles.iter().map(LayoutTile::stored).collect(),
            Listed::NotYet => Vec::new(),
        };
        if let Some(name) = &self.appearance.style_name
            && !tiles
                .iter()
                .any(|tile| tile.choice == LayoutChoice::Style(name.clone()))
        {
            tiles.push(self.absent_tile(name, &listed));
        }
        let chosen = self.chosen_layout();
        let picker = (!tiles.is_empty())
            .then(|| self.layout_tiles("appearance-custom-styles", PREVIEW, tiles, &chosen, cx));
        div()
            .flex()
            .flex_col()
            .gap_2()
            // Before the tiles: with many of them the end is far down.
            .children(self.named_by_variable(cx))
            .children(picker)
            .children(self.style_said_rows(cx))
            .child(self.style_actions(&chosen, cx))
            .child(self.style_prompt_row(cx))
            .into_any_element()
    }

    /// The button that copies the prompt for an AI agent.
    fn style_prompt_row(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(
                Button::new("style-copy-prompt")
                    .outline()
                    .label(tr(keys::Q_STYLE_COPY_PROMPT))
                    .debug_selector(|| "style-copy-prompt".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        let prompt = quill::agent::cli::style_setup_prompt();
                        cx.write_to_clipboard(ClipboardItem::new_string(prompt));
                        this.set_note(StatusNote::info(tr(keys::Q_STYLE_PROMPT_COPIED)));
                        cx.notify();
                    })),
            )
            .child(sentence(
                "style-prompt-hint",
                tr(keys::Q_STYLE_PROMPT_HINT).to_string(),
                cx.theme().muted_foreground,
            ))
            .into_any_element()
    }

    /// Started with Classic: what waits, and the two ways on.
    fn started_with_classic(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.appearance.start_with != StartWith::Classic {
            return None;
        }
        let named = self.preferences.styles.named.as_deref();
        let style = self
            .appearance
            .style_name
            .as_ref()
            .filter(|_| self.appearance.custom_style_on());
        let waiting = match (named, style) {
            (Some(path), _) => shown_file_name(path),
            (None, Some(name)) => name.clone(),
            (None, None) => match self.appearance.layout {
                // Nothing waits: Classic is what is stored.
                LayoutStyle::Classic => return None,
                layout => layout_name(layout).to_string(),
            },
        };
        let tags = [("style", waiting.as_str())];
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new("style-use-again")
                    .outline()
                    .small()
                    .label(tr_with(keys::Q_STYLE_USE_AGAIN, &tags))
                    .on_click(cx.listener(|this, _, _, cx| this.use_stored_layout(cx))),
            )
            // The variable stays set whatever is chosen here.
            .when(named.is_none(), |row| {
                row.child(
                    Button::new("style-stay-classic")
                        .outline()
                        .small()
                        .label(tr(keys::Q_STYLE_STAY_CLASSIC))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.choose_layout(LayoutStyle::Classic, cx);
                        })),
                )
            });
        Some(
            div()
                .debug_selector(|| "style-started-with-classic".into())
                .flex()
                .flex_col()
                .gap_2()
                .child(sentence(
                    "style-started",
                    tr_with(keys::Q_STYLE_STARTED_WITH_CLASSIC, &tags),
                    cx.theme().foreground,
                ))
                .child(buttons)
                .into_any_element(),
        )
    }

    /// The variable names a file: the choice below waits.
    fn named_by_variable(&self, cx: &App) -> Option<AnyElement> {
        let Some(StyleSource::Variable(path)) = self.preferences.styles.file.source() else {
            return None;
        };
        Some(sentence(
            "style-variable",
            tr_with(
                keys::Q_STYLE_FROM_VARIABLE,
                &[("file", &shown_file_name(path))],
            ),
            cx.theme().foreground,
        ))
    }

    /// What there is to say about the file in use: why it is not used, or its
    /// notes.
    fn style_said_rows(&self, cx: &App) -> Option<AnyElement> {
        let StyleFile::Following { source, said, .. } = &self.preferences.styles.file else {
            return None;
        };
        let name = match source {
            StyleSource::Variable(path) => shown_file_name(path),
            StyleSource::Stored { name, .. } => name.clone(),
        };
        match said {
            Said::Nothing => None,
            Said::Notes(notes) => notes_box(notes, cx),
            Said::Refused(why) => {
                let why = why.sentence();
                let text = match &self.appearance.style {
                    Some(_) => tr_with(keys::Q_STYLE_LAST_GOOD, &[("why", &why)]),
                    None => tr_with(
                        keys::Q_STYLE_NOT_IN_USE,
                        &[
                            ("style", &name),
                            ("why", &why),
                            ("layout", layout_name(self.layout_choice())),
                        ],
                    ),
                };
                Some(sentence("style-refused", text, cx.theme().danger))
            }
        }
    }

    /// Import, a new style from either layout, and for the chosen one its
    /// file and its removal.
    fn style_actions(&self, chosen: &LayoutChoice, cx: &mut Context<Self>) -> AnyElement {
        let work = &self.preferences.styles.work;
        let writing = matches!(work, StyleWork::Writing { .. });
        let mut actions = div().flex().flex_wrap().gap_2().child(
            Button::new("style-import")
                .label(tr(keys::Q_STYLE_IMPORT))
                .outline()
                .disabled(writing)
                .on_click(cx.listener(|this, _, _, cx| this.import_style(cx))),
        );
        for (id, base) in [
            ("style-new-classic", LayoutStyle::Classic),
            ("style-new-floating", LayoutStyle::Floating),
        ] {
            actions = actions.child(
                Button::new(id)
                    .label(tr_with(
                        keys::Q_STYLE_NEW_FROM,
                        &[("layout", layout_name(base))],
                    ))
                    .outline()
                    .disabled(writing)
                    .on_click(cx.listener(move |this, _, _, cx| this.begin_style(base, cx))),
            );
        }
        let style = match chosen {
            LayoutChoice::Style(name) => Some(name.clone()),
            LayoutChoice::Layout(_) => None,
        };
        let of_chosen = style.map(|name| {
            let (shown, removed) = (name.clone(), name);
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("style-show-file")
                                .label(tr(keys::Q_STYLE_SHOW_FILE))
                                .ghost()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.show_style_file(&shown, cx);
                                })),
                        )
                        .child(
                            Button::new("style-remove")
                                .label(tr(keys::Q_STYLE_REMOVE))
                                .ghost()
                                .danger()
                                .disabled(writing)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.ask_remove_style(removed.clone(), cx);
                                })),
                        ),
                )
                .child(sentence(
                    "style-edit-hint",
                    tr(keys::Q_STYLE_EDIT_HINT).to_string(),
                    cx.theme().muted_foreground,
                ))
        });
        let failed = match work {
            StyleWork::Failed(why) => {
                Some(sentence("style-failed", why.to_string(), cx.theme().danger))
            }
            StyleWork::Idle | StyleWork::Choosing { .. } | StyleWork::Writing { .. } => None,
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(of_chosen)
            .child(actions)
            .children(failed)
            .into_any_element()
    }
}

/// A line of text a screen reader finds.
fn sentence(id: &'static str, text: String, color: Hsla) -> AnyElement {
    div()
        .id(id)
        .debug_selector(|| id.into())
        .role(gpui_kit::Role::Status)
        .aria_label(text.clone())
        .text_xs()
        .text_color(color)
        .child(text)
        .into_any_element()
}

/// The notes, each with its line, in a box that scrolls when they are many.
fn notes_box(notes: &[Note], cx: &App) -> Option<AnyElement> {
    if notes.is_empty() {
        return None;
    }
    let muted = cx.theme().muted_foreground;
    let line = |ix: usize, text: String| {
        div()
            .id(("style-note", ix))
            .role(gpui_kit::Role::ListItem)
            .aria_label(text.clone())
            .child(text)
    };
    let rows = notes
        .iter()
        .take(NOTES_SHOWN)
        .enumerate()
        .map(|(ix, note)| {
            let text = note.sentence();
            let text = match note.line {
                Some(number) => tr_with(
                    keys::Q_STYLE_LINE,
                    &[("line", &number.to_string()), ("note", &text)],
                ),
                None => text,
            };
            line(ix, text)
        });
    let more = notes.len().saturating_sub(NOTES_SHOWN);
    let title = trn(keys::Q_STYLE_NOTES, notes.len());
    Some(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_xs().font_medium().child(title.clone()))
            .child(
                div()
                    .id("style-notes")
                    .debug_selector(|| "style-notes".into())
                    .role(gpui_kit::Role::List)
                    .aria_label(title)
                    .max_h(NOTES_HEIGHT)
                    .overflow_y_scroll()
                    .with_scrollbar()
                    .p_2()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_xs()
                    .text_color(muted)
                    .children(rows)
                    .when(more > 0, |list| {
                        list.child(line(NOTES_SHOWN, trn(keys::Q_STYLE_NOTES_MORE, more)))
                    }),
            )
            .into_any_element(),
    )
}
