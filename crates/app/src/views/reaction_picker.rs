use crate::i18n::tr;
use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::base::PopoverState;
use gpui_kit::component::{
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;

use super::customize_reactions::open_customize_reactions;
use super::skin_tone_choices::{tone_badge, tone_choices};
use super::widgets::icon;
use crate::app_state::{AppEvent, AppState};
use crate::emoji;
use crate::emoticons;
use crate::rows::{custom_emoji_image, reaction_glyph};
use crate::theme;
use crate::views::image_memory::bounded;

const PICKER_QUICK: [&str; 6] = [
    "\u{1F44D}",
    "\u{2764}",
    "\u{1F602}",
    "\u{1F62E}",
    "\u{1F622}",
    "\u{1F64F}",
];
const FALLBACK_RECENT: [&str; 16] = [
    "\u{1F389}",
    "\u{1F525}",
    "\u{1F440}",
    "\u{2705}",
    "\u{1F4AF}",
    "\u{1F680}",
    "\u{1F605}",
    "\u{1F914}",
    "\u{1F44F}",
    "\u{1F64C}",
    "\u{1F60A}",
    "\u{1F4A1}",
    "\u{1F4CC}",
    "\u{1F41E}",
    "\u{1F9EA}",
    "\u{2615}",
];
const PICKER_WIDTH: f32 = 304.;
const CELL_SIZE: f32 = 32.;
const CELL_GAP: f32 = 2.;
const ROW_HEIGHT: f32 = CELL_SIZE + CELL_GAP;
const LIST_HEIGHT: f32 = 248.;
const GRID_COLUMNS: usize = 8;
const RECENT_LIMIT: usize = 16;
const SEARCH_LIMIT: usize = 240;

enum PickerRow {
    Header(String),
    Cells(Vec<String>),
}

fn is_supported_reaction(glyph: &str) -> bool {
    chatsvc::custom_emoji(glyph).is_some() || chatsvc::reaction_key(glyph).is_some()
}

fn search_reactions(query: &str, recent: &[String], custom: &[String]) -> Vec<String> {
    emoji::suggestions(
        query.trim_matches(':'),
        recent,
        custom,
        SEARCH_LIMIT,
        GRID_COLUMNS,
    )
    .into_iter()
    .filter_map(|found| match found {
        emoji::Suggestion::BuiltIn(found) if is_supported_reaction(found.glyph) => {
            Some(found.glyph.to_owned())
        }
        emoji::Suggestion::BuiltIn(_) => None,
        emoji::Suggestion::Custom { key, .. } => Some(key),
    })
    .collect()
}

fn picker_rows(query: &str, recent: &[String], custom: &[String], custom_tab: bool) -> Vec<PickerRow> {
    let chunked = |glyphs: Vec<String>| -> Vec<PickerRow> {
        glyphs
            .chunks(GRID_COLUMNS)
            .map(|chunk| PickerRow::Cells(chunk.to_vec()))
            .collect()
    };
    if !query.is_empty() {
        let found = search_reactions(query, recent, custom);
        if found.is_empty() {
            return Vec::new();
        }
        let mut rows = Vec::with_capacity(1 + found.len().div_ceil(GRID_COLUMNS));
        rows.push(PickerRow::Header(tr("fun_picker.results")));
        rows.extend(chunked(found));
        return rows;
    }
    if custom_tab {
        return chunked(custom.to_vec());
    }
    let mut recent_items: Vec<String> = recent
        .iter()
        .filter(|glyph| is_supported_reaction(glyph))
        .take(RECENT_LIMIT)
        .cloned()
        .collect();
    for fallback in FALLBACK_RECENT {
        if recent_items.len() >= RECENT_LIMIT {
            break;
        }
        if is_supported_reaction(fallback) && !recent_items.iter().any(|glyph| glyph == fallback) {
            recent_items.push(fallback.to_owned());
        }
    }
    let all_items: Vec<String> = emoji::glyphs()
        .filter(|glyph| is_supported_reaction(glyph))
        .map(str::to_owned)
        .collect();
    let mut rows = Vec::new();
    if !recent_items.is_empty() {
        rows.push(PickerRow::Header(tr("fun_picker.recent")));
        rows.extend(chunked(recent_items));
    }
    rows.push(PickerRow::Header("All reactions".to_owned()));
    rows.extend(chunked(all_items));
    rows
}

pub type PickHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type DoneHandler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
struct PickTarget {
    on_pick: PickHandler,
    on_done: DoneHandler,
    popover: WeakEntity<PopoverState>,
}

pub struct ReactionPicker {
    app: Entity<AppState>,
    input: Entity<InputState>,
    query: String,
    custom_tab: bool,
    recent: Entity<emoji::Recent>,
    rows: Vec<PickerRow>,
    scroll: UniformListScrollHandle,
    selected: HashSet<String>,
    target: Option<PickTarget>,
    skin_tone: u8,
    tone_menu: Option<(String, Point<Pixels>)>,
    customizing: bool,
    _subscriptions: [Subscription; 2],
}

impl ReactionPicker {
    pub fn new(
        app: Entity<AppState>,
        recent: Entity<emoji::Recent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(&input, window, Self::on_input_event);
        let images = cx.subscribe(&app, |this, _, event: &AppEvent, cx| {
            if this.target.is_some() && !this.customizing {
                match event {
                    AppEvent::CustomEmoji => {
                        this.custom_tab &= !this.custom(cx).is_empty();
                        this.refresh_rows(cx);
                        cx.notify();
                    }
                    AppEvent::Images(_) if !this.custom(cx).is_empty() => cx.notify(),
                    _ => {}
                }
            }
        });
        let custom = app.read(cx).custom_emoji.clone();
        let rows = picker_rows("", &recent.read(cx).reaction_glyphs(&custom), &custom, false);
        ReactionPicker {
            app,
            input,
            query: String::new(),
            custom_tab: false,
            recent,
            rows,
            scroll: UniformListScrollHandle::new(),
            selected: HashSet::new(),
            target: None,
            skin_tone: 0,
            tone_menu: None,
            customizing: false,
            _subscriptions: [subscription, images],
        }
    }

    pub fn for_customizing(mut self) -> Self {
        self.customizing = true;
        self
    }

    pub fn set_target(
        &mut self,
        on_pick: PickHandler,
        on_done: DoneHandler,
        popover: WeakEntity<PopoverState>,
        selected: HashSet<String>,
    ) {
        self.target = Some(PickTarget {
            on_pick,
            on_done,
            popover,
        });
        self.selected = selected
            .iter()
            .map(|glyph| emoticons::without_tone(glyph))
            .collect();
    }

    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.app.read(cx).store.clone();
        self.skin_tone = teams_core::skin_tone(&store);
        self.tone_menu = None;
        self.recent.update(cx, |recent, cx| {
            recent.reload(&store);
            cx.notify();
        });
        self.query.clear();
        self.custom_tab = false;
        if !self.customizing {
            self.app.update(cx, AppState::load_custom_emoji);
        }
        self.refresh_rows(cx);
        self.input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.set_placeholder(tr("fun_picker.search_emoji"), window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    fn custom<'a>(&self, cx: &'a App) -> &'a [String] {
        if self.customizing {
            &[]
        } else {
            &self.app.read(cx).custom_emoji
        }
    }

    fn refresh_rows(&mut self, cx: &App) {
        let custom = self.custom(cx);
        let recent = self.recent.read(cx).reaction_glyphs(custom);
        self.rows = picker_rows(&self.query, &recent, custom, self.custom_tab);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn first_result(&self) -> Option<String> {
        self.rows.iter().find_map(|row| match row {
            PickerRow::Cells(glyphs) => glyphs.first().cloned(),
            PickerRow::Header(_) => None,
        })
    }

    fn on_input_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let query = input.read(cx).value().trim().to_owned();
                if query != self.query {
                    self.query = query;
                    self.refresh_rows(cx);
                    cx.notify();
                }
            }
            InputEvent::PressEnter { .. } => {
                if let Some(first) = self.first_result() {
                    self.pick(&first, false, window, cx);
                }
            }
            _ => {}
        }
    }
    fn pick(&mut self, glyph: &str, keep_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let target = if keep_open {
            self.target.clone()
        } else {
            self.target.take()
        };
        let Some(target) = target else {
            return;
        };
        self.tone_menu = None;
        let normalized = emoticons::without_tone(&reaction_glyph(glyph));
        if !self.selected.remove(&normalized) {
            self.selected.insert(normalized);
        }
        (target.on_pick)(glyph, window, cx);
        if keep_open {
            cx.notify();
            return;
        }
        target
            .popover
            .update(cx, |state, cx| state.dismiss(window, cx))
            .ok();
        (target.on_done)(window, cx);
    }

    fn pick_tone(&mut self, glyph: &str, tone: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.skin_tone = tone;
        if !self.customizing {
            self.app
                .update(cx, |state, cx| state.set_skin_tone(tone, cx));
        }
        self.pick(&emoticons::with_tone(glyph, tone), false, window, cx);
    }

    fn open_customize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.target.take() {
            target
                .popover
                .update(cx, |state, cx| state.dismiss(window, cx))
                .ok();
            (target.on_done)(window, cx);
        }
        open_customize_reactions(self.app.clone(), window, cx);
    }

    fn customize_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (!self.customizing).then(|| {
            div()
                .id("customize-reactions-trigger")
                .size(px(CELL_SIZE))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|button| button.bg(theme::popup_hover()))
                .child(icon(IconName::Settings, 16., theme::text_soft()))
                .tooltip(|window, cx| {
                    Tooltip::new(tr("reactions.customize_tooltip")).build(window, cx)
                })
                .on_click(cx.listener(|this, _, window, cx| this.open_customize(window, cx)))
                .into_any_element()
        })
    }

    fn tone_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (base, position) = self.tone_menu.clone()?;
        let (pick_view, dismiss_view) = (cx.entity().downgrade(), cx.entity().downgrade());
        let glyph = base.clone();
        Some(tone_choices(
            "reaction-picker-tones",
            position,
            &glyph,
            self.skin_tone,
            Rc::new(move |tone, window, cx| {
                pick_view
                    .update(cx, |this, cx| this.pick_tone(&base, tone, window, cx))
                    .ok();
            }),
            Rc::new(move |_, cx| {
                dismiss_view
                    .update(cx, |this, cx| {
                        this.tone_menu = None;
                        cx.notify();
                    })
                    .ok();
            }),
        ))
    }

    fn cell(
        &self,
        glyph: String,
        index: usize,
        toned: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let toneable = toned && emoticons::is_toneable(&glyph);
        let shown = if toneable {
            emoticons::with_tone(&glyph, self.skin_tone)
        } else {
            glyph.clone()
        };
        let picked = shown.clone();
        let selected = self
            .selected
            .contains(&emoticons::without_tone(&reaction_glyph(&glyph)));
        div()
            .id(("reaction-picker-cell", index))
            .relative()
            .size(px(CELL_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .text_size(px(20.))
            .font_family(theme::EMOJI_FONT_FAMILY)
            .cursor_pointer()
            .when(selected, |cell| cell.bg(theme::reaction_on_own()))
            .hover(|cell| cell.bg(theme::popup_hover()))
            .map(|cell| {
                let Some(emoji) = chatsvc::custom_emoji(&shown) else {
                    return cell.child(emoticons::emoji_presentation(&shown));
                };
                let label = format!(":{}:", emoji.name);
                let cell =
                    cell.tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx));
                match self.app.read(cx).directory.image(&emoji.image_url()) {
                    Some(image) => cell.child(
                        img(bounded(image.path.clone()))
                            .size(px(22.))
                            .object_fit(ObjectFit::Contain),
                    ),
                    None => cell.child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .child(emoji.name.to_owned()),
                    ),
                }
            })
            .when(toneable, |cell| {
                let base = glyph.clone();
                cell.child(tone_badge()).on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.tone_menu = Some((base.clone(), event.position));
                        cx.notify();
                    }),
                )
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.pick(&picked, event.modifiers().shift, window, cx)
            }))
    }
    fn grid_rows(&self, range: std::ops::Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut images = Vec::new();
        let rows = range
            .map(|row_index| match &self.rows[row_index] {
                PickerRow::Header(title) => div()
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_end()
                    .pb(px(4.))
                    .text_size(px(11.))
                    .text_color(theme::text_muted())
                    .child(title.clone())
                    .into_any_element(),
                PickerRow::Cells(glyphs) => {
                    let cells = glyphs.iter().enumerate().map(|(col_index, glyph)| {
                        if let Some(image) = custom_emoji_image(glyph)
                            && self.app.read(cx).directory.image(&image.url).is_none()
                        {
                            images.push(image);
                        }
                        self.cell(
                            glyph.clone(),
                            row_index * GRID_COLUMNS + col_index,
                            true,
                            cx,
                        )
                    });
                    h_flex()
                        .h(px(ROW_HEIGHT))
                        .gap(px(CELL_GAP))
                        .children(cells)
                        .into_any_element()
                }
            })
            .collect();
        if !images.is_empty() {
            let app = self.app.clone();
            cx.defer(move |cx| app.update(cx, |state, cx| state.request_images(images, cx)));
        }
        rows
    }

    fn category(&self, custom: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(if custom {
                "custom-reactions"
            } else {
                "recent-reactions"
            })
            .cursor_pointer()
            .when(self.custom_tab == custom, |tab| {
                tab.text_color(theme::accent_text())
            })
            .hover(|tab| tab.text_color(theme::text()))
            .child(tr(if custom {
                "fun_picker.custom"
            } else {
                "fun_picker.recent"
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.custom_tab = custom;
                this.refresh_rows(cx);
                cx.notify();
            }))
    }
}

impl Render for ReactionPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = (self.query.is_empty() && !self.custom(cx).is_empty()).then(|| {
            h_flex()
                .gap(px(12.))
                .text_size(px(11.))
                .text_color(theme::text_muted())
                .child(self.category(false, cx))
                .child(self.category(true, cx))
        });
        let quick = PICKER_QUICK
            .iter()
            .enumerate()
            .map(|(index, glyph)| self.cell((*glyph).to_owned(), 100_000 + index, false, cx))
            .collect::<Vec<_>>();
        let body = if self.rows.is_empty() {
            let message = if !self.query.is_empty()
                && !self.customizing
                && self.app.read(cx).custom_emoji_loading()
            {
                tr("new_chat.searching")
            } else {
                tr("fun_picker.no_emoji_found")
            };
            div()
                .h(px(LIST_HEIGHT))
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(theme::text_muted())
                .child(message)
                .into_any_element()
        } else {
            div()
                .h(px(LIST_HEIGHT))
                .w_full()
                .child(
                    uniform_list(
                        "reaction-picker-list",
                        self.rows.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            this.grid_rows(range, cx)
                        }),
                    )
                    .track_scroll(&self.scroll)
                    .size_full(),
                )
                .into_any_element()
        };
        v_flex()
            .w(px(PICKER_WIDTH))
            .gap(px(8.))
            .p(px(8.))
            .child(h_flex().gap(px(CELL_GAP)).children(quick))
            .child(
                h_flex()
                    .gap(px(4.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .h(px(32.))
                            .px(px(8.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .bg(theme::popup_hover())
                            .child(Input::new(&self.input).appearance(false).bordered(false)),
                    )
                    .children(self.customize_button(cx)),
            )
            .children(tabs)
            .child(body)
            .children(self.tone_menu(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{GRID_COLUMNS, PickerRow, is_supported_reaction, picker_rows, search_reactions};

    #[test]
    fn empty_query_shows_recently_used_and_full_supported_catalog() {
        let rows = picker_rows("", &["\u{1F44D}".to_owned()], &[], false);
        assert!(matches!(rows.first(), Some(PickerRow::Header(_))));
        let all_header = rows
            .iter()
            .position(|row| matches!(row, PickerRow::Header(title) if title == "All reactions"))
            .expect("All reactions header");
        let all_glyphs: Vec<&str> = rows[all_header + 1..]
            .iter()
            .filter_map(|row| match row {
                PickerRow::Cells(cells) => Some(cells.iter().map(String::as_str)),
                PickerRow::Header(_) => None,
            })
            .flatten()
            .collect();
        assert!(
            all_glyphs.len() > 1500,
            "expected >1500 reactions, got {}",
            all_glyphs.len()
        );
        assert!(all_glyphs.iter().all(|glyph| is_supported_reaction(glyph)));
    }

    #[test]
    fn search_returns_only_supported_reactions() {
        let rows = picker_rows("fire", &[], &[], false);
        assert!(matches!(rows.first(), Some(PickerRow::Header(_))));
        let glyphs: Vec<&str> = rows[1..]
            .iter()
            .filter_map(|row| match row {
                PickerRow::Cells(cells) => Some(cells.iter().map(String::as_str)),
                PickerRow::Header(_) => None,
            })
            .flatten()
            .collect();
        assert!(glyphs.contains(&"\u{1F525}"));
        assert!(glyphs.iter().all(|glyph| is_supported_reaction(glyph)));
        assert!(picker_rows("zzzznonexistentemoji", &[], &[], false).is_empty());
    }

    #[test]
    fn search_by_name_returns_the_full_key_for_enter_and_never_matches_the_object_id() {
        let custom = ["party;0-demo-abc", "party-hat;0-demo-xyz"].map(str::to_owned);
        let hits = search_reactions(":PARTY:", &[], &custom);
        assert_eq!(hits[0], custom[0]);
        assert!(hits.contains(&custom[1]));
        assert!(hits.iter().any(|hit| chatsvc::custom_emoji(hit).is_none()));
        assert!(search_reactions("0-demo", &[], &custom).is_empty());
        assert!(search_reactions(":", &[], &custom).is_empty());
    }

    #[test]
    fn custom_matches_are_reachable_with_a_full_grid_of_builtin_hits() {
        let custom: Vec<_> = (0..50).map(|i| format!("team-{i};0-demo-{i}")).collect();
        let hits = search_reactions("a", &[], &custom);
        assert!(hits[..=GRID_COLUMNS].contains(&custom[0]));
        assert!(hits.contains(&custom[49]));
    }
}
