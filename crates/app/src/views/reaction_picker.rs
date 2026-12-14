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
use crate::app_state::AppState;
use crate::emoji;
use crate::emoticons;
use crate::rows::reaction_glyph;
use crate::theme;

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
    Header(&'static str),
    Cells(Vec<String>),
}

fn is_supported_reaction(glyph: &str) -> bool {
    chatsvc::reaction_key(glyph).is_some()
}

fn picker_rows(query: &str, recent: &[String]) -> Vec<PickerRow> {
    let chunked = |glyphs: Vec<String>| -> Vec<PickerRow> {
        glyphs
            .chunks(GRID_COLUMNS)
            .map(|chunk| PickerRow::Cells(chunk.to_vec()))
            .collect()
    };
    if !query.is_empty() {
        let found: Vec<String> = emoji::search(query, recent, SEARCH_LIMIT)
            .into_iter()
            .filter(|found| is_supported_reaction(found.glyph))
            .map(|found| found.glyph.to_owned())
            .collect();
        if found.is_empty() {
            return Vec::new();
        }
        let mut rows = Vec::with_capacity(1 + found.len().div_ceil(GRID_COLUMNS));
        rows.push(PickerRow::Header("Results"));
        rows.extend(chunked(found));
        return rows;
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
        rows.push(PickerRow::Header("Recently used"));
        rows.extend(chunked(recent_items));
    }
    rows.push(PickerRow::Header("All reactions"));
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
    recent: Entity<emoji::Recent>,
    rows: Vec<PickerRow>,
    scroll: UniformListScrollHandle,
    selected: HashSet<String>,
    target: Option<PickTarget>,
    skin_tone: u8,
    tone_menu: Option<(String, Point<Pixels>)>,
    customizing: bool,
    _subscription: Subscription,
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
        let rows = picker_rows("", &recent.read(cx).glyphs());
        ReactionPicker {
            app,
            input,
            query: String::new(),
            recent,
            rows,
            scroll: UniformListScrollHandle::new(),
            selected: HashSet::new(),
            target: None,
            skin_tone: 0,
            tone_menu: None,
            customizing: false,
            _subscription: subscription,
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
        self.refresh_rows(cx);
        self.input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.set_placeholder(tr("fun_picker.search_emoji"), window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    fn refresh_rows(&mut self, cx: &App) {
        let recent = self.recent.read(cx).glyphs();
        self.rows = picker_rows(&self.query, &recent);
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
            .child(emoticons::emoji_presentation(&shown))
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
    fn grid_row(&self, row_index: usize, cx: &mut Context<Self>) -> AnyElement {
        let glyphs = match &self.rows[row_index] {
            PickerRow::Header(title) => {
                return div()
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_end()
                    .pb(px(4.))
                    .text_size(px(11.))
                    .text_color(theme::text_muted())
                    .child(*title)
                    .into_any_element();
            }
            PickerRow::Cells(glyphs) => glyphs,
        };
        let cells = glyphs.iter().enumerate().map(|(col_index, glyph)| {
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
}

impl Render for ReactionPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let quick = PICKER_QUICK
            .iter()
            .enumerate()
            .map(|(index, glyph)| self.cell((*glyph).to_owned(), 100_000 + index, false, cx))
            .collect::<Vec<_>>();
        let body = if self.rows.is_empty() {
            div()
                .h(px(LIST_HEIGHT))
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(theme::text_muted())
                .child(tr("fun_picker.no_emoji_found"))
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
                            range
                                .map(|index| this.grid_row(index, cx))
                                .collect::<Vec<_>>()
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
            .child(body)
            .children(self.tone_menu(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{PickerRow, is_supported_reaction, picker_rows};

    #[test]
    fn empty_query_shows_recently_used_and_full_supported_catalog() {
        let rows = picker_rows("", &["\u{1F44D}".to_owned()]);
        assert!(matches!(rows.first(), Some(PickerRow::Header("Recently used"))));
        let all_header = rows
            .iter()
            .position(|row| matches!(row, PickerRow::Header("All reactions")))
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
        let rows = picker_rows("fire", &[]);
        assert!(matches!(rows.first(), Some(PickerRow::Header("Results"))));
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
        assert!(picker_rows("zzzznonexistentemoji", &[]).is_empty());
    }
}
