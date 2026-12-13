//! Retained components which use the same layout, focus and actions as application widgets.
use super::{
    UiRect,
    controls::{select_one, show},
    tree::{Action, Widget, WidgetId, WidgetTree},
};
use crate::{InputEvent, InputOrigin, Key, KeyTransition, MouseButton};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    fn index(self) -> usize {
        usize::from(self == Self::Vertical)
    }
}

/// Scrolls an existing overflow container. The caller lays out the track as a sibling of the viewport.
pub struct Scrollbar {
    track: WidgetId,
    thumb: WidgetId,
    target: WidgetId,
    axis: Axis,
    grab: Option<f32>,
}

impl Scrollbar {
    pub fn attach(
        tree: &mut WidgetTree,
        parent: WidgetId,
        target: WidgetId,
        axis: Axis,
        track: Widget,
    ) -> Result<Self, &'static str> {
        if tree.widget(target).is_none() {
            return Err("missing scroll target");
        }
        let track = tree.add(parent, track.class("scrollbar"))?;
        let thumb = match tree.add(
            track,
            Widget::new("panel", "thumb")
                .class("scroll-thumb")
                .style("pointer-events", "none"),
        ) {
            Ok(thumb) => thumb,
            Err(error) => {
                tree.remove(track);
                return Err(error);
            }
        };
        Ok(Self {
            track,
            thumb,
            target,
            axis,
            grab: None,
        })
    }

    pub fn track(&self) -> WidgetId {
        self.track
    }

    fn metrics(&self, tree: &WidgetTree) -> Option<([f32; 4], f32, f32, f32)> {
        let track = tree.content_bounds(self.track)?.bounds();
        let viewport = tree.content_bounds(self.target)?.bounds();
        let i = self.axis.index();
        let span = track[i + 2];
        let limit = tree.scroll_limit(self.target)?[i];
        let offset = tree.scroll_offset(self.target)?[i];
        if span <= 0. || viewport[i + 2] <= 0. {
            return None;
        }
        let length =
            (span * viewport[i + 2] / (viewport[i + 2] + limit)).clamp(span.min(18.), span);
        let head = if limit > 0. {
            (span - length) * (offset / limit)
        } else {
            0.
        };
        Some((track, head, length, limit))
    }

    /// Update the thumb from the clamped target offset. Relayout if true.
    pub fn refresh(&self, tree: &mut WidgetTree) -> bool {
        let Some((track, head, length, _)) = self.metrics(tree) else {
            return false;
        };
        let i = self.axis.index();
        let mut rect = [0., 0., track[2], track[3]];
        rect[i] = head;
        rect[2 + i] = length;
        let next = UiRect::new(rect);
        if tree.widget(self.thumb).is_none_or(|w| w.absolute == next) {
            return false;
        }
        tree.edit(self.thumb, |w| w.absolute = next)
    }

    /// Consume track pointer actions, including captured motion outside the track.
    pub fn route(&mut self, tree: &mut WidgetTree, action: Action) -> bool {
        let (point, press) = match action {
            Action::Press(id, p) if id == self.track => (p, true),
            Action::Drag(id, p) if id == self.track => (p, false),
            Action::Activate(id) | Action::Release(id) | Action::Cancel(id) if id == self.track => {
                self.grab = None;
                return true;
            }
            _ => return false,
        };
        let Some((track, head, length, limit)) = self.metrics(tree) else {
            return true;
        };
        let i = self.axis.index();
        let at = point[i] - track[i];
        if press {
            self.grab = Some(if (head..head + length).contains(&at) {
                at - head
            } else {
                length / 2.
            });
        }
        let span = track[2 + i] - length;
        if span > 0.
            && let Some(grab) = self.grab
        {
            let next = (at - grab) / span * limit;
            let mut delta = [0.; 2];
            delta[i] = next - tree.scroll_offset(self.target).unwrap()[i];
            tree.scroll_by(self.target, delta);
        }
        true
    }

    pub fn keyboard(&self, tree: &mut WidgetTree, event: &InputEvent) -> bool {
        if tree.focus() != Some(self.track) {
            return false;
        }
        let InputEvent::Key {
            key, transition, ..
        } = event
        else {
            return false;
        };
        if *transition == KeyTransition::Released {
            return false;
        }
        let i = self.axis.index();
        let delta = match (key, self.axis) {
            (Key::ArrowLeft, Axis::Horizontal) | (Key::ArrowUp, Axis::Vertical) => -32.,
            (Key::ArrowRight, Axis::Horizontal) | (Key::ArrowDown, Axis::Vertical) => 32.,
            (Key::Home, _) => -tree.scroll_limit(self.target).map_or(0., |limit| limit[i]),
            (Key::End, _) => tree.scroll_limit(self.target).map_or(0., |limit| limit[i]),
            _ => return false,
        };
        let mut axes = [0.; 2];
        axes[i] = delta;
        tree.scroll_by(self.target, axes);
        true
    }
}

/// A tab strip owns stable header/panel pairs. Switching changes visibility in place.
pub struct Tabs {
    tabs: Vec<(WidgetId, WidgetId)>,
    selected: Option<WidgetId>,
}
impl Tabs {
    pub fn new(tabs: Vec<(WidgetId, WidgetId)>) -> Self {
        Self {
            tabs,
            selected: None,
        }
    }
    pub fn selected(&self) -> Option<WidgetId> {
        self.selected
    }
    pub fn select(&mut self, tree: &mut WidgetTree, id: WidgetId) -> bool {
        if !self
            .tabs
            .iter()
            .any(|&(header, panel)| header == id && tree.widget(panel).is_some())
            || tree.widget(id).is_none_or(|w| w.disabled)
        {
            return false;
        }
        for &(header, panel) in &self.tabs {
            tree.edit(header, |w| w.selected = header == id);
            show(tree, panel, header == id);
        }
        self.selected = Some(id);
        true
    }
    pub fn keyboard(&mut self, tree: &mut WidgetTree, event: &InputEvent) -> bool {
        let Some(focus) = tree.focus() else {
            return false;
        };
        let Some(start) = self.tabs.iter().position(|(header, _)| *header == focus) else {
            return false;
        };
        let InputEvent::Key {
            key,
            transition: KeyTransition::Pressed,
            ..
        } = event
        else {
            return false;
        };
        let step = match key {
            Key::ArrowLeft => self.tabs.len() - 1,
            Key::ArrowRight => 1,
            _ => return false,
        };
        for i in 1..=self.tabs.len() {
            let target = self.tabs[(start + i * step) % self.tabs.len()].0;
            if self.select(tree, target) {
                tree.set_focus(Some(target), true);
                break;
            }
        }
        true
    }
}

/// Selection menu with viewport clamping, modal input interception and focus restoration.
/// The caller supplies stable action widgets in insertion order and lays out the tree after changes.
pub struct Popup {
    owner: WidgetId,
    panel: WidgetId,
    items: Vec<WidgetId>,
}
impl Popup {
    pub fn new(owner: WidgetId, panel: WidgetId, items: Vec<WidgetId>) -> Self {
        Self {
            owner,
            panel,
            items,
        }
    }
    pub fn is_open(&self, tree: &WidgetTree) -> bool {
        tree.modal() == Some(self.panel)
    }
    pub fn open(
        &self,
        tree: &mut WidgetTree,
        origin: [f32; 2],
        extent: [f32; 2],
        window: [f32; 2],
    ) -> bool {
        if tree.widget(self.owner).is_none()
            || tree.widget(self.panel).is_none()
            || tree.modal().is_some()
            || origin
                .into_iter()
                .chain(extent)
                .chain(window)
                .any(|v| !v.is_finite())
            || extent.into_iter().chain(window).any(|v| v <= 0.)
        {
            return false;
        }
        let w = extent[0].min(window[0]);
        let h = extent[1].min(window[1]);
        let position = UiRect::new([
            origin[0].clamp(0., window[0] - w),
            origin[1].clamp(0., window[1] - h),
            w,
            h,
        ]);
        tree.edit(self.panel, |widget| widget.absolute = position);
        show(tree, self.panel, true);
        tree.set_modal(Some(self.panel));
        true
    }
    pub fn close(&self, tree: &mut WidgetTree) {
        if self.is_open(tree) {
            show(tree, self.panel, false);
            tree.set_modal(None);
        }
    }
    pub fn choose(&self, tree: &mut WidgetTree, choice: WidgetId) -> bool {
        if select_one(tree, &self.items, choice) {
            self.close(tree);
            true
        } else {
            false
        }
    }
    /// Route an event while open. A chosen item is returned once and the popup closes.
    pub fn input(
        &self,
        tree: &mut WidgetTree,
        event: &InputEvent,
        scale: f64,
        dpi: f64,
    ) -> Option<WidgetId> {
        if !self.is_open(tree) {
            return None;
        }
        let dismiss = tree.widget(self.owner).is_none()
            || matches!(
                event,
                InputEvent::FocusChanged(false)
                    | InputEvent::Key {
                        key: Key::Escape,
                        transition: KeyTransition::Pressed,
                        ..
                    }
            )
            || matches!(event,InputEvent::Button{pressed:true,origin:InputOrigin::Native,position:Some(p),button:MouseButton::Left | MouseButton::Right,..}
                if tree.hit(p.logical.0.map(|v|(v/scale) as f32)).is_none());
        if dismiss {
            self.close(tree);
            return None;
        }
        if let InputEvent::Key {
            key: Key::ArrowUp | Key::ArrowDown,
            transition: KeyTransition::Pressed,
            ..
        } = event
        {
            let before = tree
                .focus()
                .and_then(|id| self.items.iter().position(|i| *i == id));
            let reverse = matches!(
                event,
                InputEvent::Key {
                    key: Key::ArrowUp,
                    ..
                }
            );
            let len = self.items.len();
            for i in 0..len {
                let index = if reverse {
                    (before.unwrap_or(0) + len - 1 - i) % len
                } else {
                    (before.map_or(0, |j| j + 1) + i) % len
                };
                let id = self.items[index];
                tree.set_focus(Some(id), true);
                if tree.focus() == Some(id) {
                    tree.scroll_into_view(id);
                    break;
                }
            }
            return None;
        }
        if let Some(Action::Activate(id)) = tree.route_scaled(event, scale, dpi)
            && self.choose(tree, id)
        {
            return Some(id);
        }
        None
    }
}

use std::time::{Duration, Instant};

/// A mouse-hover tooltip backed by a noninteractive GCSS widget.
pub struct Tooltip {
    label: WidgetId,
    watched: Option<WidgetId>,
    since: Instant,
    visible: bool,
    delay: Duration,
}

impl Tooltip {
    pub fn new(label: WidgetId, delay: Duration) -> Self {
        Self {
            label,
            watched: None,
            since: Instant::now(),
            visible: false,
            delay,
        }
    }
    /// Update the target and anchor in root-local coordinates. Returns true when the layout changed.
    pub fn update(
        &mut self,
        tree: &mut WidgetTree,
        now: Instant,
        target: Option<(WidgetId, &str)>,
        window: [f32; 2],
    ) -> bool {
        let id = target
            .map(|(id, _)| id)
            .filter(|id| tree.widget(*id).is_some());
        let changed = id != self.watched;
        if changed {
            self.watched = id;
            self.since = now;
        }
        let below_delay = now.saturating_duration_since(self.since) < self.delay;
        if id.is_none() || below_delay {
            if self.visible {
                show(tree, self.label, false);
                self.visible = false;
                return true;
            }
            return false;
        }
        let Some((id, text)) = target else {
            return false;
        };
        let Some(bounds) = tree.bounds(id) else {
            return false;
        };
        let [x, y, _, h] = bounds.bounds();
        let width = 264.0f32.min(window[0]);
        let height = 49.0f32.min(window[1]);
        let left = x.clamp(0., (window[0] - width).max(0.));
        let top = if y + h + 6. + height <= window[1] {
            y + h + 6.
        } else {
            (y - height - 6.).max(0.)
        };
        let rect = UiRect::new([left, top, width, height]);
        let move_tip = tree.widget(self.label).is_some_and(|w| w.absolute != rect);
        if !self.visible || move_tip {
            tree.edit(self.label, |widget| widget.absolute = rect);
            tree.set_label(self.label, text);
            show(tree, self.label, true);
            self.visible = true;
            return true;
        }
        false
    }
}

/// Selection state for a recycled row view. The caller owns the model and supplies stable keys.
pub struct RowSelection<K> {
    selected: Option<K>,
    pressed: Option<K>,
}
impl<K> Default for RowSelection<K> {
    fn default() -> Self {
        Self {
            selected: None,
            pressed: None,
        }
    }
}
impl<K: Copy + Eq> RowSelection<K> {
    pub fn selected(&self) -> Option<K> {
        self.selected
    }
    pub fn press(&mut self, key: Option<K>) {
        self.pressed = key;
    }
    pub fn activate(&mut self, key: K, keyboard: bool) -> bool {
        if self.pressed.take() != Some(key) && !keyboard {
            return false;
        }
        self.selected = Some(key);
        true
    }
    pub fn retain(&mut self, mut valid: impl FnMut(K) -> bool) {
        self.selected = self.selected.filter(|key| valid(*key));
        self.pressed = self.pressed.filter(|key| valid(*key));
    }
}
