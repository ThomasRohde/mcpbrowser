//! GPUI controls drags within chrome. OLE supplies cross-HWND transfers. Both
//! paths use the actual painted geometry, the same classification and the
//! same commit step. A hover never edits, navigates or persists anything.
use super::*;
use crate::omnibox::transfer::Transfer;
use std::{cell::RefCell, rc::Rc};
use windows::Win32::Foundation::HWND;

type Pos = Point<Pixels>;
type Rect = Bounds<Pixels>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::browser) enum Zone {
    Address,
    Bar,
    Strip,
}

pub(super) enum External {
    Over(Pos, Zone),
    Commit(Pos, Zone, Transfer),
    Leave,
}

#[derive(Clone, PartialEq)]
pub(in crate::browser) enum Payload {
    Tab(TabId),
    Identity(TabId),
    Favorite(String),
}

pub(in crate::browser) struct Ghost;
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // A separate stationary marker gives precise feedback. Don't
        // obscure the destination with a second copy of the title.
        div().size(px(0.))
    }
}
pub(in crate::browser) fn ghost(
    _: &Payload,
    _: Pos,
    _: &mut Window,
    cx: &mut App,
) -> Entity<Ghost> {
    cx.new(|_| Ghost)
}

#[derive(Default)]
pub(super) struct Layout {
    scale: f32,
    address: Option<Rect>,
    bar: Option<Rect>,
    strip: ScrollHandle,
    tab_area: Option<Rect>,
    reserved: Vec<reqwest::Url>,
    blocked: bool,
}
impl Layout {
    pub fn logical(&self, x: i32, y: i32) -> Pos {
        let scale = self.scale.max(0.5);
        point(px(x as f32 / scale), px(y as f32 / scale))
    }
    fn zone(&self, pos: Pos) -> Option<Zone> {
        if self.blocked {
            return None;
        }
        if self.address.is_some_and(|b| b.contains(&pos)) {
            return Some(Zone::Address);
        }
        if self.bar.is_some_and(|b| b.contains(&pos)) {
            return Some(Zone::Bar);
        }
        self.tab_area
            .is_some_and(|b| b.contains(&pos))
            .then_some(Zone::Strip)
    }
    fn permits(&self, data: &Transfer) -> bool {
        match data {
            Transfer::Web(url) => reqwest::Url::parse(url).is_ok_and(|candidate| {
                !self
                    .reserved
                    .iter()
                    .any(|base| base.origin() == candidate.origin())
            }),
            _ => true,
        }
    }
    pub fn target(&self, pos: Pos, data: &Transfer) -> Option<Zone> {
        let zone = self.zone(pos)?;
        (self.permits(data) && (zone == Zone::Address || matches!(data, Transfer::Web(_))))
            .then_some(zone)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Marker {
    zone: Zone,
    slot: usize,
    bounds: Rect,
}

pub(in crate::browser) struct DragState {
    hwnd: Option<HWND>,
    layout: Rc<RefCell<Layout>>,
    marker: Option<Marker>,
    internal: Option<Payload>,
    edge: Option<Task<()>>,
    _activation: Subscription,
}
impl DragState {
    pub(super) fn new(window: &mut Window, cx: &mut Context<BrowserApp>) -> Self {
        let layout = Rc::new(RefCell::new(Layout::default()));
        let hwnd = HasWindowHandle::window_handle(window)
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(raw) => Some(HWND(raw.hwnd.get() as _)),
                _ => None,
            });
        if let Some(hwnd) = hwnd {
            let (tx, mut rx) = mpsc::unbounded_channel();
            match ole::register(hwnd, layout.clone(), tx) {
                Ok(()) => cx
                    .spawn_in(window, async move |this, cx| {
                        while let Some(event) = rx.recv().await {
                            if matches!(event, External::Commit(..)) {
                                // Activating a different HWND synchronously dispatches
                                // GPUI input. Do this before borrowing the application.
                                ole::activate(hwnd);
                            }
                            if this
                                .update_in(cx, |app, window, cx| {
                                    app.external_drag(event, window, cx)
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach(),
                Err(error) => {
                    tracing::warn!(%error,"Could not register Windows link and text drop target")
                }
            }
        }
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_chrome_drag(window, cx);
                this.clear_hint(cx);
            }
        });
        Self {
            hwnd,
            layout,
            marker: None,
            internal: None,
            edge: None,
            _activation: activation,
        }
    }
    pub(super) fn dragging(&self) -> bool {
        self.marker.is_some() || self.internal.is_some()
    }

    pub(in crate::browser) fn measure(&self, zone: Zone) -> impl IntoElement + use<> {
        let layout = self.layout.clone();
        gpui_kit::canvas(
            move |bounds, window, _| {
                let mut l = layout.borrow_mut();
                l.scale = window.scale_factor();
                match zone {
                    Zone::Bar => l.bar = Some(bounds),
                    Zone::Address => l.address = Some(bounds),
                    Zone::Strip => l.tab_area = Some(bounds),
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

// A slot is a boundary in the list *before* removal. Clamp pinned drags to
// the pinned region, and ordinary drags to the ordinary region.
pub(super) fn destination(from: usize, slot: usize, pins: usize, len: usize) -> usize {
    let slot = if from < pins {
        slot.min(pins)
    } else {
        slot.clamp(pins, len)
    };
    slot - usize::from(slot > from)
}

// Reorder only the projection on the bar. Off-bar entries keep their exact
// positions, and folder paths, IDs and timestamps travel with their entry.
fn move_favorite(items: &mut [Bookmark], id: &str, slot: usize) -> bool {
    let Some(i) = items.iter().position(|f| f.id == id) else {
        return false;
    };
    let added = !items[i].on_bar;
    items[i].on_bar = true;
    let bar: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, b)| b.on_bar)
        .map(|(i, _)| i)
        .collect();
    let from = bar.partition_point(|&v| v < i);
    let to = if added {
        slot.min(bar.len() - 1)
    } else {
        destination(from, slot, 0, bar.len())
    };
    if from < to {
        for j in from..to {
            items.swap(bar[j], bar[j + 1]);
        }
    } else {
        for j in (to..from).rev() {
            items.swap(bar[j], bar[j + 1]);
        }
    }
    added || from != to
}

impl BrowserApp {
    pub(super) fn permitted_transfer(&self, data: &Transfer) -> bool {
        self.chrome.drag.layout.borrow().permits(data)
    }
    pub(in crate::browser) fn prepare_drop_targets(&self, window: &Window) {
        let mut layout = self.chrome.drag.layout.borrow_mut();
        if layout.reserved.is_empty() {
            layout.reserved = [&self.favorites_base_url, &self.playground_url]
                .into_iter()
                .filter_map(|s| reqwest::Url::parse(s).ok())
                .collect();
        }
        layout.scale = window.scale_factor();
        layout.strip = self.tab_strip_scroll.clone();
        layout.blocked = self.command_palette_open || self.settings_sheet_open;
        if !self.settings.show_bookmarks_bar {
            layout.bar = None;
        }
    }
    fn link_for(&self, payload: &Payload) -> Option<(Transfer, String)> {
        let (url, title) = match payload {
            Payload::Tab(id) | Payload::Identity(id) => {
                let tab = self.tabs.iter().find(|t| t.id == *id)?;
                if tab.is_inprivate || tab.is_new_tab() {
                    return None;
                }
                (&tab.url, &tab.title)
            }
            Payload::Favorite(id) => {
                let item = self.settings.bookmarks.iter().find(|b| b.id == *id)?;
                (&item.url, &item.title)
            }
        };
        let data = Transfer::from_text(url)?;
        if !matches!(data, Transfer::Web(_)) || !self.chrome.drag.layout.borrow().permits(&data) {
            return None;
        }
        Some((data, line(title)))
    }

    fn marker_for(&self, pos: Pos, zone: Zone, payload: Option<&Payload>) -> Option<Marker> {
        let layout = self.chrome.drag.layout.borrow();
        if layout.zone(pos) != Some(zone) {
            return None;
        }
        let (slot, bounds) = match zone {
            Zone::Address => (0, layout.address?),
            Zone::Bar => {
                let bar = layout.bar?;
                let (slot, x) = self.chrome.bar.insertion(f32::from(pos.x - bar.left()));
                (
                    slot,
                    Bounds::new(
                        point(bar.left() + px(x - 2.), bar.top() + px(4.)),
                        size(px(3.), bar.size.height - px(8.)),
                    ),
                )
            }
            Zone::Strip => {
                let strip = &layout.strip;
                let b = strip.bounds();
                let dx = strip.offset().x;
                let count = self.tabs.len();
                let pins = self.tabs.iter().take_while(|t| t.pinned).count();
                let pinned = if let Some(Payload::Tab(id)) = payload {
                    self.tabs.iter().find(|t| t.id == *id)?.pinned
                } else {
                    false
                };
                let fixed = self.chrome.strip.fixed();
                let (slot, x) = if pinned && fixed > 0 {
                    self.chrome.strip.pin_slot(strip, pos.x)
                } else {
                    let moving = count.checked_sub(fixed)?;
                    let first = if pos.x < b.left() {
                        fixed
                    } else {
                        fixed
                            + (0..moving)
                                .find(|&i| {
                                    strip
                                        .bounds_for_item(i)
                                        .is_some_and(|r| r.center().x + dx > pos.x)
                                })
                                .unwrap_or(moving)
                    };
                    let slot = if pinned {
                        first.min(pins)
                    } else if pos.x >= b.right() + px(20.) {
                        count
                    } else {
                        first.max(pins)
                    };
                    let x = if slot < count {
                        strip.bounds_for_item(slot.checked_sub(fixed)?)?.left() + dx
                    } else {
                        strip.bounds_for_item(moving.checked_sub(1)?)?.right() + dx
                    };
                    (slot, x.max(b.left()).min(b.right() - px(2.)))
                };
                (
                    slot,
                    Bounds::new(
                        point(x, b.top() + px(2.)),
                        size(px(3.), b.size.height - px(4.)),
                    ),
                )
            }
        };
        Some(Marker { zone, slot, bounds })
    }

    fn show_marker(&mut self, marker: Option<Marker>, cx: &mut Context<Self>) {
        if self.chrome.drag.marker != marker {
            self.chrome.drag.marker = marker;
            self.clear_hint(cx);
            cx.notify();
        }
    }
    pub(in crate::browser) fn drag_indicator(&self, cx: &App) -> Option<AnyElement> {
        let marker = self.chrome.drag.marker?;
        let r = marker.bounds;
        let color = if self.settings.dark_mode {
            rgb(0x88c4ff)
        } else {
            rgb(0x1363ba)
        };
        let d = div()
            .absolute()
            .left(r.left())
            .top(r.top())
            .size_full()
            .w(r.size.width)
            .h(r.size.height);
        Some(
            if marker.zone == Zone::Address {
                d.flex()
                    .items_center()
                    .justify_end()
                    .pr(px(6.))
                    .rounded(px(7.))
                    .border_2()
                    .border_color(color)
                    .child(
                        div()
                            .rounded(px(5.))
                            .px_2()
                            .py(px(2.))
                            .bg(cx.theme().popover)
                            .text_color(color)
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Drop to edit   ·   Enter to go"),
                    )
            } else {
                d.bg(color).rounded_full()
            }
            .into_any_element(),
        )
    }

    pub(in crate::browser) fn cancel_chrome_drag(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let internal = self.chrome.drag.internal.take().is_some();
        if internal {
            cx.stop_active_drag(window);
            self.align_dragged_strip(cx);
        }
        self.chrome.drag.edge = None;
        self.show_marker(None, cx);
        internal
    }

    fn external_drag(&mut self, event: External, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            External::Over(pos, zone) => {
                let marker = self.marker_for(pos, zone, None);
                self.show_marker(marker, cx);
            }
            External::Leave => self.show_marker(None, cx),
            External::Commit(pos, zone, data) => {
                self.show_marker(None, cx);
                if self.chrome.drag.layout.borrow().target(pos, &data) != Some(zone) {
                    return;
                }
                if let Some(marker) = self.marker_for(pos, zone, None) {
                    self.drop_link(marker, data, String::new(), window, cx);
                }
            }
        }
    }

    fn internal_marker(&self, pos: Pos, payload: &Payload) -> Option<Marker> {
        let zone = self.chrome.drag.layout.borrow().zone(pos)?;
        if !matches!(
            (payload, zone),
            (Payload::Tab(_), Zone::Strip) | (Payload::Favorite(_), Zone::Bar)
        ) {
            self.link_for(payload)?;
        }
        self.marker_for(pos, zone, Some(payload))
    }
    pub(in crate::browser) fn chrome_drag_move(
        &mut self,
        ev: &DragMoveEvent<Payload>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = ev.event.position;
        let payload = ev.drag(cx).clone();
        self.chrome.drag.internal = Some(payload.clone());
        if !ev.bounds.contains(&pos) && !matches!(payload, Payload::Tab(_)) {
            if let (Some((Transfer::Web(url), _)), Some(hwnd)) =
                (self.link_for(&payload), self.chrome.drag.hwnd)
            {
                self.cancel_chrome_drag(window, cx);
                cx.spawn_in(window, async move |_, _| {
                    if let Err(error) = ole::offer(hwnd, &url) {
                        tracing::warn!(%error,"Windows link drag failed");
                    }
                })
                .detach();
                return;
            }
        }
        let marker = self.internal_marker(pos, &payload);
        self.show_marker(marker, cx);
        let fixed_pin = matches!(&payload,Payload::Tab(id)
            if self.tabs.iter().take(self.chrome.strip.fixed()).any(|t|t.id==*id));
        if !fixed_pin && self.scroll_direction(pos) != 0. {
            if self.chrome.drag.edge.is_none() {
                self.chrome.drag.edge = Some(cx.spawn_in(window, async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(32))
                            .await;
                        let keep = this
                            .update_in(cx, |this, window, cx| {
                                let Some(payload) = this.chrome.drag.internal.as_ref() else {
                                    return false;
                                };
                                let pos = window.mouse_position();
                                let dx = this.scroll_direction(pos);
                                let scroll = &this.tab_strip_scroll;
                                let mut offset = scroll.offset();
                                let x = (offset.x + px(dx)).max(-scroll.max_offset().x).min(px(0.));
                                if x == offset.x {
                                    return true;
                                }
                                offset.x = x;
                                scroll.set_offset(offset);
                                let marker = this.internal_marker(pos, payload);
                                this.show_marker(marker, cx);
                                cx.notify();
                                true
                            })
                            .unwrap_or(false);
                        if !keep {
                            break;
                        }
                    }
                }));
            }
        } else {
            self.chrome.drag.edge = None;
        }
    }
    fn scroll_direction(&self, pos: Pos) -> f32 {
        let b = self.tab_strip_scroll.bounds();
        if !b.contains(&pos) {
            return 0.;
        }
        if pos.x - b.left() < px(28.) {
            16.
        } else if b.right() - pos.x < px(28.) {
            -16.
        } else {
            0.
        }
    }
    // GPUI's occluding caption and scroll areas can mask the root hitbox.
    // Handle release in capture phase on both sides of that boundary.
    pub(in crate::browser) fn chrome_drag_end(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        let Some(payload) = self.chrome.drag.internal.take() else {
            return;
        };
        self.chrome.drag.edge = None;
        self.show_marker(None, cx);
        if !cx.has_active_drag() {
            return;
        }
        let marker = self.internal_marker(event.position, &payload);
        // Keep the slot that was under the pointer before settling the scroll.
        self.align_dragged_strip(cx);
        let Some(marker) = marker else {
            return;
        };
        match (&payload, marker.zone) {
            (Payload::Tab(id), Zone::Strip) => self.move_tab(*id, marker.slot, cx),
            (Payload::Favorite(id), Zone::Bar) => {
                self.dismiss_panel(window, cx);
                self.place_favorite(Some(id), None, marker.slot, window, cx);
            }
            _ => {
                if let Some((data, title)) = self.link_for(&payload) {
                    self.drop_link(marker, data, title, window, cx);
                }
            }
        }
    }

    pub(super) fn move_tab(&mut self, id: TabId, slot: usize, cx: &mut Context<Self>) {
        let Some(from) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let pins = self.tabs.iter().take_while(|t| t.pinned).count();
        let to = destination(from, slot, pins, self.tabs.len());
        if from != to {
            let tab = self.tabs.remove(from);
            self.tabs.insert(to, tab);
            self.save_session();
            self.sync_mcp_hub();
            cx.notify();
        }
    }
    fn drop_link(
        &mut self,
        marker: Marker,
        data: Transfer,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_panel(window, cx);
        match (marker.zone, data) {
            (Zone::Address, data) => {
                self.close_omnibox_dropdown(cx);
                if let Some(host) = &self.webview_host {
                    host.focus_host_window();
                }
                let text = data.value().to_owned();
                self.omnibox = OmniboxDropdown {
                    editing: true,
                    typed: text.clone(),
                    ..Default::default()
                };
                self.url_input.update(cx, |state, cx| {
                    state.set_value(text, window, cx);
                    state.focus(window, cx);
                    state.select_all(window, cx);
                });
                cx.notify();
            }
            (Zone::Strip, Transfer::Web(url)) => {
                let private = self.active_tab().is_some_and(|t| t.is_inprivate);
                self.open_tab(url, private, window, cx);
                self.move_tab(self.active_tab_id, marker.slot, cx);
            }
            (Zone::Bar, Transfer::Web(url)) => {
                self.place_favorite(None, Some((url, title)), marker.slot, window, cx)
            }
            _ => {}
        }
    }

    fn place_favorite(
        &mut self,
        id: Option<&str>,
        link: Option<(String, String)>,
        slot: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let existing = link
            .as_ref()
            .and_then(|(url, _)| self.favorite_at(url))
            .map(str::to_owned);
        let before = self.settings.bookmarks.clone();
        let items = &mut self.settings.bookmarks;
        let mut created = false;
        let id = if let Some(id) = id {
            id.to_owned()
        } else if let Some((url, title)) = link {
            if let Some(id) = existing {
                id
            } else {
                let id = Uuid::new_v4().to_string();
                let title = if title.trim().is_empty() {
                    favorites::host_of(&url)
                } else {
                    title
                };
                items.push(Bookmark {
                    id: id.clone(),
                    title,
                    url,
                    folder: None,
                    on_bar: false,
                    added_at: Some(chrono::Utc::now()),
                });
                created = true;
                id
            }
        } else {
            return;
        };
        if !move_favorite(items, &id, slot) {
            return;
        }
        if let Err(e) = self.commit_favorites(before, cx) {
            self.set_status_toast(e, true, cx);
        } else {
            let message = if created {
                self.favorite_location(&id, window)
            } else {
                "Moved on the favorites bar"
            };
            self.set_status_toast(message, false, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bookmark, destination, move_favorite};
    #[test]
    fn tab_moves_cannot_cross_the_pin_boundary_or_lose_the_last_slot() {
        assert_eq!(destination(1, 0, 3, 7), 0);
        assert_eq!(destination(0, 7, 3, 7), 2);
        assert_eq!(destination(6, 0, 3, 7), 3);
        assert_eq!(destination(3, 7, 3, 7), 6);
        for n in 1..25 {
            for pins in 0..=n {
                for from in 0..n {
                    for slot in 0..=n {
                        let to = destination(from, slot, pins, n);
                        assert!(to < n);
                        assert_eq!(from < pins, to < pins);
                        if slot == from || slot == from + 1 {
                            assert_eq!(from, to);
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn reorder_resolves_ids_and_preserves_every_off_bar_slot() {
        let mut items: Vec<_> = (0..9)
            .map(|n| Bookmark {
                id: n.to_string(),
                title: "Same".into(),
                url: format!("https://example.com/#{n}"),
                folder: Some("One/Two".into()),
                on_bar: n % 2 == 0,
                added_at: None,
            })
            .collect();
        let before = items.clone();
        assert!(!move_favorite(&mut items, "missing", 4));
        assert!(move_favorite(&mut items, "0", 4));
        assert_eq!(
            items.iter().map(|b| b.id.as_str()).collect::<String>(),
            "214365078"
        );
        for i in [1, 3, 5, 7] {
            assert_eq!(items[i], before[i]);
        }
        assert!(move_favorite(&mut items, "0", 0));
        assert_eq!(items, before);
        assert!(move_favorite(&mut items, "5", 1));
        assert_eq!(
            items
                .iter()
                .filter(|b| b.on_bar)
                .map(|b| b.id.as_str())
                .collect::<String>(),
            "052468"
        );
        assert_eq!(items.len(), before.len());
    }
}
