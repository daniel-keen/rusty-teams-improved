use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::shortcuts::keys_for_label;
use super::sidebar::{SidebarTab, SidebarView};
use super::widgets::{RAIL_BADGE, badge_pill, filled_icon, icon};
use crate::activity::ActivityCenter;
use crate::agents::{AgentRuns, runs_handle};
use crate::app_state::{AppEvent, AppState};
use crate::i18n::tr;
use crate::sidebar_model::{any_unread_channel, unread_chat_count};
use crate::theme::{self, ElevatedSurface as _};
use app_ui_kit::layout::{RAIL_ITEM_WIDTH, RAIL_WIDTH};

const ITEM_HEIGHT: f32 = 52.;
const ICON_SIZE: f32 = 20.;
const LABEL_INSET: f32 = 2.;
const LABEL_HEIGHT: f32 = 12.;
const RAIL_ORDER_META_KEY: &str = "ui.rail_order";
const DEFAULT_RAIL_ORDER: [SidebarTab; 6] = [
    SidebarTab::Activity,
    SidebarTab::Chats,
    SidebarTab::Channels,
    SidebarTab::Calendar,
    SidebarTab::Calls,
    SidebarTab::Agents,
];

#[derive(Clone)]
struct DraggedRailItem {
    tab: SidebarTab,
    label: String,
    icon: IconName,
}

struct RailDragGhost {
    label: String,
    icon: IconName,
}

impl Render for RailDragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px(px(10.))
            .py(px(6.))
            .gap(px(6.))
            .items_center()
            .rounded(px(8.))
            .dialog_surface()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::text())
            .child(icon(self.icon, 16., theme::accent_text()))
            .child(self.label.clone())
    }
}

fn tab_key(tab: SidebarTab) -> &'static str {
    match tab {
        SidebarTab::Activity => "activity",
        SidebarTab::Chats => "chats",
        SidebarTab::Channels => "channels",
        SidebarTab::Calendar => "calendar",
        SidebarTab::Calls => "calls",
        SidebarTab::Agents => "agents",
    }
}

fn tab_from_key(key: &str) -> Option<SidebarTab> {
    match key.trim() {
        "activity" => Some(SidebarTab::Activity),
        "chats" => Some(SidebarTab::Chats),
        "channels" => Some(SidebarTab::Channels),
        "calendar" => Some(SidebarTab::Calendar),
        "calls" => Some(SidebarTab::Calls),
        "agents" => Some(SidebarTab::Agents),
        _ => None,
    }
}

fn parse_rail_order(stored: Option<&str>) -> Vec<SidebarTab> {
    let mut order = Vec::with_capacity(DEFAULT_RAIL_ORDER.len());
    if let Some(raw) = stored {
        for part in raw.split(',') {
            if let Some(tab) = tab_from_key(part)
                && !order.contains(&tab)
            {
                order.push(tab);
            }
        }
    }
    for tab in DEFAULT_RAIL_ORDER {
        if !order.contains(&tab) {
            order.push(tab);
        }
    }
    order
}

fn serialize_rail_order(order: &[SidebarTab]) -> String {
    order
        .iter()
        .map(|tab| tab_key(*tab))
        .collect::<Vec<_>>()
        .join(",")
}

fn reorder_tabs(order: &mut Vec<SidebarTab>, dragged: SidebarTab, target: SidebarTab) -> bool {
    if dragged == target {
        return false;
    }
    let Some(from) = order.iter().position(|tab| *tab == dragged) else {
        return false;
    };
    let Some(to) = order.iter().position(|tab| *tab == target) else {
        return false;
    };
    let item = order.remove(from);
    order.insert(to, item);
    true
}

fn apply_rail_order(mut items: Vec<RailItem>, order: &[SidebarTab]) -> Vec<RailItem> {
    items.sort_by_key(|item| {
        order
            .iter()
            .position(|tab| *tab == item.tab)
            .unwrap_or(usize::MAX)
    });
    items
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RailBadge {
    None,
    Count(u32),
    Dot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RailItem {
    tab: SidebarTab,
    label: String,
    shortcut_label: &'static str,
    icon: IconName,
    badge: RailBadge,
}

fn count_badge_for(count: usize) -> RailBadge {
    match count {
        0 => RailBadge::None,
        count => RailBadge::Count(count.min(u32::MAX as usize) as u32),
    }
}

fn rail_items(
    activity_unread: usize,
    unread_chats: usize,
    channel_dot: bool,
    calendar: bool,
    show_channels: bool,
    calls: bool,
    agents_running: Option<usize>,
) -> Vec<RailItem> {
    let mut items = vec![
        RailItem {
            tab: SidebarTab::Activity,
            label: tr("rail.activity"),
            shortcut_label: "Open Activity",
            icon: IconName::Bell,
            badge: count_badge_for(activity_unread),
        },
        RailItem {
            tab: SidebarTab::Chats,
            label: tr("rail.chat"),
            shortcut_label: "Show Chats",
            icon: IconName::MessageSquare,
            badge: count_badge_for(unread_chats),
        },
        RailItem {
            tab: SidebarTab::Channels,
            label: tr("rail.teams"),
            shortcut_label: "Show Channels",
            icon: IconName::Users,
            badge: if channel_dot {
                RailBadge::Dot
            } else {
                RailBadge::None
            },
        },
        RailItem {
            tab: SidebarTab::Calendar,
            label: tr("rail.calendar"),
            shortcut_label: "Open Calendar",
            icon: IconName::Calendar,
            badge: RailBadge::None,
        },
        RailItem {
            tab: SidebarTab::Calls,
            label: tr("rail.calls"),
            shortcut_label: "Show Calls",
            icon: IconName::Phone,
            badge: RailBadge::None,
        },
    ];
    if !show_channels {
        items.retain(|item| item.tab != SidebarTab::Channels);
    }
    if !calendar {
        items.retain(|item| item.tab != SidebarTab::Calendar);
    }
    if !calls {
        items.retain(|item| item.tab != SidebarTab::Calls);
    }
    if let Some(running) = agents_running {
        items.push(RailItem {
            tab: SidebarTab::Agents,
            label: tr("rail.agents"),
            shortcut_label: "Open Agents",
            icon: IconName::Bot,
            badge: count_badge_for(running),
        });
    }
    items
}

fn display_label(item: &RailItem) -> String {
    match item.tab {
        SidebarTab::Chats => tr("rail.chat_short"),
        SidebarTab::Calendar => tr("rail.calendar_short"),
        _ => item.label.clone(),
    }
}

fn tooltip_text(item: &RailItem) -> SharedString {
    match keys_for_label(item.shortcut_label) {
        Some(keys) => format!("{} ({keys})", item.label).into(),
        None => item.label.clone().into(),
    }
}

pub struct RailView {
    state: Entity<AppState>,
    activity: Entity<ActivityCenter>,
    sidebar: Entity<SidebarView>,
    runs: Option<Entity<AgentRuns>>,
    order: Vec<SidebarTab>,
    _observations: Vec<Subscription>,
}

fn item_element(item: &RailItem, active: bool) -> Stateful<Div> {
    let tooltip = tooltip_text(item);
    let color = if active {
        theme::accent_text()
    } else {
        theme::text_muted()
    };
    div()
        .id(SharedString::from(format!("rail-{}", item.label)))
        .relative()
        .w(px(RAIL_ITEM_WIDTH))
        .h(px(ITEM_HEIGHT))
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .justify_center()
        .pt(px(2.))
        .gap(px(4.))
        .rounded(px(10.))
        .cursor_pointer()
        .when(active, |button| button.bg(theme::surface_raised()))
        .when(!active, |button| {
            button.hover(|button| button.bg(theme::row_hover()))
        })
        .child(if active {
            filled_icon(item.icon, ICON_SIZE, color)
        } else {
            icon(item.icon, ICON_SIZE, color)
        })
        .child(
            div()
                .max_w(px(RAIL_ITEM_WIDTH - 2. * LABEL_INSET))
                .truncate()
                .h(px(LABEL_HEIGHT))
                .text_size(px(9.))
                .line_height(px(LABEL_HEIGHT))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(display_label(item)),
        )
        .children(badge(item.badge))
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
}

impl RailView {
    pub fn new(
        state: Entity<AppState>,
        activity: Entity<ActivityCenter>,
        sidebar: Entity<SidebarView>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut observations = vec![
            cx.subscribe(&state, |_, _, event: &AppEvent, cx| {
                if rail_event(event) {
                    cx.notify();
                }
            }),
            cx.observe(&activity, |_, _, cx| cx.notify()),
            cx.observe(&sidebar, |_, _, cx| cx.notify()),
        ];
        let runs = runs_handle(cx);
        if let Some(runs) = &runs {
            observations.push(cx.observe(runs, |_, _, cx| cx.notify()));
        }
        let stored_order = state
            .read(cx)
            .store
            .meta(RAIL_ORDER_META_KEY)
            .ok()
            .flatten();
        let order = parse_rail_order(stored_order.as_deref());
        RailView {
            state,
            activity,
            sidebar,
            runs,
            order,
            _observations: observations,
        }
    }

    fn move_item(&mut self, dragged: SidebarTab, target: SidebarTab, cx: &mut Context<Self>) {
        if !reorder_tabs(&mut self.order, dragged, target) {
            return;
        }
        let serialized = serialize_rail_order(&self.order);
        let _ = self
            .state
            .read(cx)
            .store
            .set_meta(RAIL_ORDER_META_KEY, &serialized);
        cx.notify();
    }

    fn item(&self, item: &RailItem, active: bool, cx: &mut Context<Self>) -> AnyElement {
        let tab = item.tab;
        let sidebar = self.sidebar.clone();
        let dragged = DraggedRailItem {
            tab,
            label: item.label.clone(),
            icon: item.icon,
        };
        item_element(item, active)
            .on_drag(dragged, |dragged, _, _, cx| {
                let label = dragged.label.clone();
                let icon = dragged.icon;
                cx.new(|_| RailDragGhost { label, icon })
            })
            .drag_over::<DraggedRailItem>(|style, _, _, _| style.bg(theme::drop_background()))
            .on_drop(cx.listener(move |this, dragged: &DraggedRailItem, _, cx| {
                this.move_item(dragged.tab, tab, cx);
            }))
            .on_click(move |_, _, cx| {
                sidebar.update(cx, |sidebar, cx| sidebar.open_tab(tab, cx));
            })
            .into_any_element()
    }

    fn agents_running(&self, cx: &App) -> Option<usize> {
        let runs = self.runs.as_ref()?;
        crate::agents::agents_enabled(cx).then(|| runs.read(cx).running_count())
    }
}

fn rail_event(event: &AppEvent) -> bool {
    matches!(
        event,
        AppEvent::Sidebar
            | AppEvent::Directory
            | AppEvent::Status
            | AppEvent::CallHistory
            | AppEvent::Activity
            | AppEvent::Selection
            | AppEvent::Refresh
    )
}

fn badge(badge: RailBadge) -> Option<Div> {
    Some(match badge {
        RailBadge::None => return None,
        RailBadge::Dot => div()
            .absolute()
            .top(px(8.))
            .left(px(31.))
            .size(px(7.))
            .rounded_full()
            .bg(theme::accent()),
        RailBadge::Count(count) => {
            badge_pill(count, RAIL_BADGE, theme::accent(), theme::on_accent())
                .absolute()
                .top(px(5.))
                .left(px(28.))
        }
    })
}

impl Render for RailView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.sidebar.read(cx).tab();
        let activity_unread = self.activity.read(cx).feed().bell_count()
            + crate::agent_api::unseen_proposal_count(cx);
        let (unread_chats, channel_dot, calendar, show_channels, calls, show_agents) = {
            let state = self.state.read(cx);
            let caps = state.mode.capabilities();
            (
                unread_chat_count(&state.sidebar.chats),
                any_unread_channel(&state.sidebar),
                state.calendar_available(),
                caps.teams_and_channels,
                caps.calls(),
                caps.mcp_agents,
            )
        };
        let agents = if show_agents {
            self.agents_running(cx)
        } else {
            None
        };
        let items = apply_rail_order(
            rail_items(
                activity_unread,
                unread_chats as usize,
                channel_dot,
                calendar,
                show_channels,
                calls,
                agents,
            ),
            &self.order,
        );
        v_flex()
            .debug_selector(|| "shell/islands/rail".into())
            .w(px(RAIL_WIDTH))
            .h_full()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .pt(px(0.))
            .children(
                items
                    .iter()
                    .map(|item| self.item(item, item.tab == active, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use app_base::ui_locale::apply_locale;

    use super::{
        RailBadge, apply_rail_order, count_badge_for, display_label, parse_rail_order, rail_items,
        reorder_tabs, serialize_rail_order, tooltip_text,
    };
    use crate::i18n::tr;
    use crate::views::sidebar::SidebarTab;

    #[test]
    fn items_follow_the_spec_order() {
        let _guard = crate::i18n::locale_test_lock();
        apply_locale("en");
        let tabs: Vec<SidebarTab> = rail_items(0, 0, false, true, true, true, None)
            .iter()
            .map(|item| item.tab)
            .collect();
        assert_eq!(
            tabs,
            [
                SidebarTab::Activity,
                SidebarTab::Chats,
                SidebarTab::Channels,
                SidebarTab::Calendar,
                SidebarTab::Calls
            ]
        );
    }

    #[test]
    fn french_rail_uses_short_labels_and_preserves_full_tooltips() {
        let _guard = crate::i18n::locale_test_lock();
        apply_locale("fr");
        let items = rail_items(0, 0, false, true, true, true, None);
        let chat = items
            .iter()
            .find(|item| item.tab == SidebarTab::Chats)
            .unwrap();
        let calendar = items
            .iter()
            .find(|item| item.tab == SidebarTab::Calendar)
            .unwrap();
        assert_eq!(display_label(chat), "Tchat");
        assert_eq!(display_label(calendar), "Agenda");
        assert_eq!(chat.label, "Conversation");
        assert_eq!(calendar.label, "Calendrier");
        assert!(tooltip_text(chat).starts_with("Conversation"));
        assert!(tooltip_text(calendar).starts_with("Calendrier"));
    }

    #[test]
    fn personal_context_shows_only_activity_and_chats() {
        apply_locale("en");
        let tabs: Vec<SidebarTab> = rail_items(0, 0, false, false, false, false, None)
            .iter()
            .map(|item| item.tab)
            .collect();
        assert_eq!(tabs, [SidebarTab::Activity, SidebarTab::Chats]);
    }

    #[test]
    fn calendar_is_left_out_when_unavailable() {
        let _guard = crate::i18n::locale_test_lock();
        apply_locale("en");
        let tabs: Vec<SidebarTab> = rail_items(0, 0, false, false, true, true, None)
            .iter()
            .map(|item| item.tab)
            .collect();
        assert!(!tabs.contains(&SidebarTab::Calendar));
        assert_eq!(tabs.len(), 4);
    }

    #[test]
    fn agents_comes_last_and_only_when_actions_exist() {
        let _guard = crate::i18n::locale_test_lock();
        apply_locale("en");
        assert_eq!(rail_items(0, 0, false, true, true, true, None).len(), 5);
        let with_agents = rail_items(0, 0, false, true, true, true, Some(2));
        assert_eq!(with_agents.len(), 6);
        assert_eq!(with_agents[5].tab, SidebarTab::Agents);
        assert_eq!(with_agents[5].label, tr("rail.agents"));
        assert_eq!(with_agents[5].badge, RailBadge::Count(2));
        assert_eq!(
            rail_items(0, 0, false, true, true, true, Some(0))[5].badge,
            RailBadge::None
        );
    }

    #[test]
    fn badges_follow_the_unread_inputs() {
        let _guard = crate::i18n::locale_test_lock();
        apply_locale("en");
        let items = rail_items(3, 5, true, true, true, true, None);
        assert_eq!(items[0].badge, RailBadge::Count(3));
        assert_eq!(items[1].badge, RailBadge::Count(5));
        assert_eq!(items[2].badge, RailBadge::Dot);
        assert_eq!(items[3].badge, RailBadge::None);
        assert_eq!(items[4].badge, RailBadge::None);
        let quiet = rail_items(0, 0, false, true, true, true, None);
        assert!(quiet.iter().all(|item| item.badge == RailBadge::None));
        assert_eq!(count_badge_for(usize::MAX), RailBadge::Count(u32::MAX));
    }

    #[cfg_attr(target_os = "macos", ignore = "needs Ctrl bindings")]
    #[test]
    fn every_item_shows_its_shortcut_in_the_tooltip() {
        let _guard = crate::i18n::locale_test_lock();
        apply_locale("en");
        let items = rail_items(0, 0, false, true, true, true, None);
        assert_eq!(tooltip_text(&items[0]), "Activity (Ctrl+1)");
        assert!(items.iter().all(|item| tooltip_text(item).ends_with(')')));
    }

    #[test]
    fn custom_order_reorders_round_trips_and_appends_missing_tabs() {
        let _guard = crate::i18n::locale_test_lock();
        apply_locale("en");
        let mut order = parse_rail_order(Some("chats,calendar,unknown,chats"));
        assert_eq!(
            order,
            [
                SidebarTab::Chats,
                SidebarTab::Calendar,
                SidebarTab::Activity,
                SidebarTab::Channels,
                SidebarTab::Calls,
                SidebarTab::Agents,
            ]
        );
        assert!(reorder_tabs(&mut order, SidebarTab::Calls, SidebarTab::Chats));
        assert_eq!(order[0], SidebarTab::Calls);
        assert_eq!(order[1], SidebarTab::Chats);
        assert!(!reorder_tabs(&mut order, SidebarTab::Calls, SidebarTab::Calls));
        let serialized = serialize_rail_order(&order);
        assert_eq!(parse_rail_order(Some(&serialized)), order);

        let rendered: Vec<SidebarTab> =
            apply_rail_order(rail_items(0, 0, false, true, true, true, Some(0)), &order)
                .into_iter()
                .map(|item| item.tab)
                .collect();
        assert_eq!(rendered, order);
    }
}
