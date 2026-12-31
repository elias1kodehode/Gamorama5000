//! Retained layout, input targets and computed styles in client-logical units.
use super::UiRect;
use super::gcss::{Diagnostic, Style, Stylesheet};
use crate::viewport::LogicalPoint;
use crate::{
    CaptureChange, InputEvent, InputOrigin, Key, KeyTransition, MouseButton, WheelDelta,
    WheelPosition,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Hash, Debug)]
pub struct WidgetId(u64);
static NEXT: AtomicU64 = AtomicU64::new(1);
fn next_id() -> WidgetId {
    WidgetId(
        NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .expect("widget identity space exhausted"),
    )
}
/// Pointer and activation policy, separate from geometry, wheel routing and Tab.
/// A passive surface still shields underlying siblings and routes to its children.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interaction {
    pub hover: bool,
    /// Allow a pointer press to focus a focusable widget.
    pub pointer_focus: bool,
    /// Activate on matching release or keyboard confirmation.
    pub activate: bool,
    /// Deliver drags outside the original bounds until release or cancellation.
    pub capture: bool,
}

impl Interaction {
    pub const CONTROL: Self = Self {
        hover: true,
        pointer_focus: true,
        activate: true,
        capture: true,
    };
}

#[derive(Clone, Debug)]
pub struct Widget {
    pub interaction: Interaction,
    pub kind: String,
    pub name: String,
    pub classes: BTreeSet<String>,
    pub label: String,
    pub focusable: bool,
    pub disabled: bool,
    pub selected: bool,
    pub checked: bool,
    pub absolute: Option<UiRect>,
    pub overrides: BTreeMap<String, String>,
}
impl Widget {
    pub fn new(kind: &str, name: &str) -> Self {
        let focusable = matches!(
            kind,
            "button" | "field" | "slider" | "checkbox" | "radio" | "tab" | "viewport" | "list"
        );
        Self {
            kind: kind.into(),
            name: name.into(),
            classes: Default::default(),
            label: String::new(),
            focusable,
            interaction: if focusable {
                Interaction::CONTROL
            } else {
                Interaction::default()
            },
            disabled: false,
            selected: false,
            checked: false,
            absolute: None,
            overrides: Default::default(),
        }
    }
    pub fn label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }
    pub fn class(mut self, class: &str) -> Self {
        self.classes.insert(class.into());
        self
    }
    pub fn style(mut self, name: &str, value: &str) -> Self {
        self.overrides.insert(name.into(), value.into());
        self
    }
    pub fn property(mut self, property: super::gcss::Property) -> Result<Self, String> {
        let (key, value) = property.declaration()?;
        self.overrides.insert(key.into(), value);
        Ok(self)
    }
    pub fn at(mut self, rect: UiRect) -> Self {
        self.absolute = Some(rect);
        self
    }
}
struct Node {
    widget: Widget,
    parent: Option<WidgetId>,
    kids: Vec<WidgetId>,
    style: Style,
    rules: Vec<String>,
    rect: UiRect,
    clip: UiRect,
    scroll: [f32; 2],
    limit: [f32; 2],
    intrinsic: Option<[f32; 2]>,
    intrinsic_dirty: bool,
    usable: bool,
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> UiRect {
    UiRect::new([x, y, w.max(0.), h.max(0.)]).unwrap_or_else(empty)
}
fn empty() -> UiRect {
    UiRect::new([0.; 4]).unwrap()
}
fn intersect(a: UiRect, b: UiRect) -> UiRect {
    let [x, y, w, h] = a.bounds();
    let [l, t, r, d] = b.bounds();
    let (sx, sy) = (x.max(l), y.max(t));
    rect(sx, sy, (x + w).min(l + r) - sx, (y + h).min(t + d) - sy)
}
impl Node {
    fn needs_intrinsic(&self) -> bool {
        use super::gcss::Length::Auto;
        self.widget.absolute.is_none()
            && self.style.visible
            && !self.widget.label.is_empty()
            && (self.style.width == Auto || self.style.height == Auto)
    }

    fn set_style(&mut self, style: Style, rules: Vec<String>) {
        let old = &self.style;
        self.intrinsic_dirty |= old.font_size != style.font_size
            || old.line_height != style.line_height
            || old.padding != style.padding
            || old.border != style.border
            || old.width != style.width
            || old.height != style.height
            || old.visible != style.visible;
        self.style = style;
        self.rules = rules;
    }

    fn new(widget: Widget, parent: Option<WidgetId>) -> Self {
        Self {
            widget,
            parent,
            kids: vec![],
            style: Default::default(),
            rules: vec![],
            rect: empty(),
            clip: empty(),
            scroll: [0.; 2],
            limit: [0.; 2],
            intrinsic: None,
            intrinsic_dirty: true,
            usable: true,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Press(WidgetId, [f32; 2]),
    Drag(WidgetId, [f32; 2]),
    Release(WidgetId),
    Activate(WidgetId),
    Cancel(WidgetId),
    Scroll(WidgetId),
    Focus(Option<WidgetId>),
}
pub struct WidgetTree {
    nodes: BTreeMap<WidgetId, Node>,
    root: WidgetId,
    order: Vec<WidgetId>,
    visible: Vec<(WidgetId, UiRect)>,
    sheet: Stylesheet,
    focus: Option<WidgetId>,
    hover: Option<WidgetId>,
    pressed: Option<WidgetId>,
    capture: Option<WidgetId>,
    keyboard: bool,
    modal: Option<WidgetId>,
    restore: Option<WidgetId>,
    dirty: BTreeSet<WidgetId>,
    layout_dirty: bool,
    measured: bool,
    size: [f32; 2],
    pub resolved: usize,
    pub layout_nodes: usize,
}
impl Default for WidgetTree {
    fn default() -> Self {
        Self::new()
    }
}
impl WidgetTree {
    pub fn new() -> Self {
        let root = next_id();
        Self {
            nodes: BTreeMap::from([(root, Node::new(Widget::new("panel", "root"), None))]),
            root,
            order: vec![],
            visible: vec![],
            sheet: Stylesheet::default(),
            focus: None,
            hover: None,
            pressed: None,
            capture: None,
            keyboard: false,
            modal: None,
            restore: None,
            dirty: BTreeSet::from([root]),
            layout_dirty: true,
            measured: false,
            size: [0.; 2],
            resolved: 0,
            layout_nodes: 0,
        }
    }
    pub fn root(&self) -> WidgetId {
        self.root
    }
    pub fn parent(&self, id: WidgetId) -> Option<WidgetId> {
        self.nodes.get(&id)?.parent
    }
    pub fn widget(&self, id: WidgetId) -> Option<&Widget> {
        Some(&self.nodes.get(&id)?.widget)
    }
    pub fn computed(&self, id: WidgetId) -> Option<&Style> {
        Some(&self.nodes.get(&id)?.style)
    }
    pub fn matched(&self, id: WidgetId) -> Option<&[String]> {
        Some(&self.nodes.get(&id)?.rules)
    }
    /// Direct declarations for this property in cascade order, strongest last.
    pub fn cascade_trace(&self, id: WidgetId, key: &str) -> Vec<String> {
        if self.widget(id).is_none() {
            return vec![];
        }
        self.sheet.trace(self, id, key)
    }
    pub fn bounds(&self, id: WidgetId) -> Option<UiRect> {
        Some(self.nodes.get(&id)?.rect)
    }
    /// Content box after padding and border, before ancestor clipping.
    pub fn content_bounds(&self, id: WidgetId) -> Option<UiRect> {
        let n = self.nodes.get(&id)?;
        let [x, y, w, h] = n.rect.bounds();
        let [top, right, bottom, left] = n.style.padding;
        let border = n.style.border;
        Some(rect(
            x + left + border,
            y + top + border,
            w - left - right - 2. * border,
            h - top - bottom - 2. * border,
        ))
    }
    pub fn clipped(&self, id: WidgetId) -> Option<UiRect> {
        Some(self.nodes.get(&id)?.clip)
    }
    pub fn order(&self) -> &[WidgetId] {
        &self.order
    }
    pub fn focus(&self) -> Option<WidgetId> {
        self.focus
    }
    pub fn capture(&self) -> Option<WidgetId> {
        self.capture
    }
    pub fn hover(&self) -> Option<WidgetId> {
        self.hover
    }
    fn under(&self, mut id: WidgetId, parent: WidgetId) -> bool {
        loop {
            if id == parent {
                return true;
            }
            let Some(p) = self.parent(id) else {
                return false;
            };
            id = p;
        }
    }
    pub fn edit(&mut self, id: WidgetId, f: impl FnOnce(&mut Widget)) -> bool {
        let Some(n) = self.nodes.get_mut(&id) else {
            return false;
        };
        let absolute = n.widget.absolute;
        let flags = (n.widget.disabled, n.widget.focusable, n.widget.interaction);
        let measured = n.needs_intrinsic();
        f(&mut n.widget);
        if self.measured && (measured || n.needs_intrinsic()) {
            n.intrinsic_dirty = true;
            self.layout_dirty = true;
        }
        self.dirty.insert(id);
        self.layout_dirty |= absolute != n.widget.absolute
            || flags != (n.widget.disabled, n.widget.focusable, n.widget.interaction);
        true
    }
    pub fn set_label(&mut self, id: WidgetId, text: &str) {
        if let Some(n) = self.nodes.get_mut(&id)
            && n.widget.label != text
        {
            n.widget.label.clear();
            n.widget.label.push_str(text);
            n.intrinsic_dirty = true;
            self.layout_dirty |= self.measured
                && n.widget.absolute.is_none()
                && (n.style.width == super::gcss::Length::Auto
                    || n.style.height == super::gcss::Length::Auto);
        }
    }
    pub fn add(&mut self, parent: WidgetId, widget: Widget) -> Result<WidgetId, &'static str> {
        if self.nodes.len() >= 65536 {
            return Err("widget budget exceeded");
        }
        let p = self.nodes.get_mut(&parent).ok_or("missing parent")?;
        let id = next_id();
        p.kids.push(id);
        self.nodes.insert(id, Node::new(widget, Some(parent)));
        self.dirty.insert(id);
        self.layout_dirty = true;
        Ok(id)
    }
    pub fn reparent(&mut self, id: WidgetId, p: WidgetId) -> Result<(), &'static str> {
        let old = self.parent(id).ok_or("missing widget or immutable root")?;
        if !self.nodes.contains_key(&p) || self.under(p, id) {
            return Err("invalid parent or cycle");
        }
        self.nodes.get_mut(&old).unwrap().kids.retain(|x| *x != id);
        self.nodes.get_mut(&p).unwrap().kids.push(id);
        self.nodes.get_mut(&id).unwrap().parent = Some(p);
        self.dirty.insert(id);
        self.layout_dirty = true;
        Ok(())
    }
    pub fn remove(&mut self, id: WidgetId) -> bool {
        let Some(p) = self.parent(id) else {
            return false;
        };
        self.nodes.get_mut(&p).unwrap().kids.retain(|x| *x != id);
        let mut stack = vec![id];
        while let Some(k) = stack.pop() {
            stack.extend(self.nodes.remove(&k).unwrap().kids);
            self.dirty.remove(&k);
        }
        self.order.retain(|i| self.nodes.contains_key(i));
        self.visible.retain(|(i, _)| self.nodes.contains_key(i));
        self.focus = self.focus.filter(|i| self.nodes.contains_key(i));
        self.pressed = self.pressed.filter(|i| self.nodes.contains_key(i));
        self.capture = self.capture.filter(|i| self.nodes.contains_key(i));
        self.hover = self.hover.filter(|i| self.nodes.contains_key(i));
        if self.modal.is_some_and(|i| !self.nodes.contains_key(&i)) {
            self.set_modal(None);
        }
        self.layout_dirty = true;
        true
    }
    pub fn modal(&self) -> Option<WidgetId> {
        self.modal
    }
    pub fn set_modal(&mut self, id: Option<WidgetId>) {
        if self.modal == id || id.is_some_and(|i| !self.nodes.contains_key(&i)) {
            return;
        }
        if id.is_some() && self.modal.is_none() {
            self.restore = self.focus;
        }
        self.modal = id;
        self.dirty.extend(self.hover.take());
        self.cancel_capture();
        let focus = if id.is_none() {
            self.restore.take()
        } else {
            None
        };
        self.set_focus(focus, true);
    }
    fn interaction(&self, id: WidgetId) -> Interaction {
        self.nodes
            .get(&id)
            .filter(|n| {
                n.usable
                    && !n.widget.disabled
                    && n.style.pointer
                    && self.modal.is_none_or(|m| self.under(id, m))
            })
            .map(|n| n.widget.interaction)
            .unwrap_or_default()
    }
    fn eligible(&self, id: WidgetId) -> bool {
        self.nodes
            .get(&id)
            .is_some_and(|n| n.usable && !n.widget.disabled && n.widget.focusable)
            && self.modal.is_none_or(|m| self.under(id, m))
    }
    pub fn set_focus(&mut self, id: Option<WidgetId>, keyboard: bool) {
        let next = id.filter(|i| self.eligible(*i));
        if next != self.focus || keyboard != self.keyboard {
            self.dirty.extend(self.focus);
            self.dirty.extend(next);
            self.focus = next;
            self.keyboard = keyboard;
        }
    }
    pub fn cancel_capture(&mut self) -> Option<WidgetId> {
        self.capture = None;
        let old = self.pressed.take();
        self.dirty.extend(old);
        old
    }
    pub(crate) fn matches(&self, id: WidgetId, k: char, v: &str) -> bool {
        let n = &self.nodes[&id].widget;
        match k {
            '*' => true,
            '#' => n.name == v,
            '.' => n.classes.contains(v),
            't' => n.kind == v,
            ':' => match v {
                "root" => id == self.root,
                "hover" => self.hover == Some(id),
                "focus" => self.focus == Some(id),
                "focus-visible" => self.focus == Some(id) && self.keyboard,
                "active" => self.pressed == Some(id),
                "disabled" => n.disabled,
                "selected" => n.selected,
                "checked" => n.checked,
                _ => false,
            },
            _ => false,
        }
    }
    fn traversal(&self) -> Vec<WidgetId> {
        let mut stack = vec![self.root];
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(id) = stack.pop() {
            order.push(id);
            stack.extend(self.nodes[&id].kids.iter().rev());
        }
        order
    }
    pub fn stylesheet(&mut self, sheet: Stylesheet) -> Result<(), Diagnostic> {
        let order = self.traversal();
        let mut computed = BTreeMap::new();
        for id in order {
            let n = &self.nodes[&id];
            let parent = n.parent.and_then(|p| computed.get(&p)).map(|(s, _)| s);
            computed.insert(id, sheet.compute(self, id, parent, &n.widget.overrides)?);
        }
        for (id, (s, r)) in computed {
            let n = self.nodes.get_mut(&id).unwrap();
            n.set_style(s, r);
        }
        self.sheet = sheet;
        self.dirty.clear();
        self.layout_dirty = true;
        Ok(())
    }
    pub fn layout(&mut self, size: [f32; 2]) -> Result<(), Diagnostic> {
        self.layout_impl(size, None)
    }

    /// Use the configured font's measured dimensions for auto-sized labeled widgets.
    pub fn layout_measured(
        &mut self,
        size: [f32; 2],
        painter: &mut super::view::WidgetPainter,
    ) -> Result<(), Diagnostic> {
        self.layout_impl(size, Some(painter))
    }

    fn resolve_dirty(&mut self) -> Result<(), Diagnostic> {
        let mut stack: Vec<_> = self
            .dirty
            .iter()
            .copied()
            .filter(|id| {
                let mut p = self.parent(*id);
                while let Some(i) = p {
                    if self.dirty.contains(&i) {
                        return false;
                    }
                    p = self.parent(i);
                }
                true
            })
            .collect();
        let mut candidate: BTreeMap<WidgetId, (Style, Vec<String>)> = BTreeMap::new();
        while let Some(id) = stack.pop() {
            let parent = self.parent(id);
            let n = &self.nodes[&id];
            stack.extend(n.kids.iter().rev());
            let (style, rules) = self.sheet.compute(
                self,
                id,
                parent.map(|p| candidate.get(&p).map_or(&self.nodes[&p].style, |v| &v.0)),
                &n.widget.overrides,
            )?;
            candidate.insert(id, (style, rules));
        }
        for (id, (style, rules)) in candidate {
            let n = self.nodes.get_mut(&id).unwrap();
            self.layout_dirty |= !n.style.same_layout(&style);
            n.set_style(style, rules);
            self.resolved += 1;
        }
        self.dirty.clear();
        Ok(())
    }

    fn layout_impl(
        &mut self,
        size: [f32; 2],
        mut painter: Option<&mut super::view::WidgetPainter>,
    ) -> Result<(), Diagnostic> {
        let mut measurement_changed = self.measured != painter.is_some();
        let size = size.map(|x| if x.is_finite() { x.clamp(0., 1e6) } else { 0. });
        self.resolved = 0;
        self.layout_nodes = 0;
        for _ in 0..4 {
            if !self.layout_dirty
                && self.dirty.is_empty()
                && !measurement_changed
                && size == self.size
            {
                return Ok(());
            }
            self.resolve_dirty()?;
            if self.layout_dirty || measurement_changed || size != self.size {
                if self.layout_dirty {
                    self.order = self.traversal();
                }
                self.layout_dirty = false;
                self.size = size;
                self.measured = painter.is_some();
                if self.measured || measurement_changed {
                    for &id in &self.order {
                        let node = self.nodes.get_mut(&id).unwrap();
                        if node.intrinsic_dirty || measurement_changed {
                            node.intrinsic = painter
                                .as_deref_mut()
                                .filter(|_| node.needs_intrinsic())
                                .and_then(|painter| {
                                    painter.intrinsic_size(&node.widget.label, &node.style)
                                });
                            node.intrinsic_dirty = false;
                        }
                    }
                }
                measurement_changed = false;
                let r = rect(0., 0., size[0], size[1]);
                let root = self.nodes.get_mut(&self.root).unwrap();
                root.rect = r;
                root.clip = r;
                root.usable = !root.widget.disabled && root.style.visible;
                for i in 0..self.order.len() {
                    self.layout_children(self.order[i]);
                }
                self.layout_nodes = self.order.len();
                self.visible.clear();
                self.visible.extend(self.order.iter().filter_map(|id| {
                    let n = &self.nodes[id];
                    let [_, _, w, h] = n.clip.bounds();
                    (n.style.visible && n.style.pointer && w > 0. && h > 0.)
                        .then_some((*id, n.clip))
                }));
            }
            let mut cleared = false;
            if self.focus.is_some_and(|i| !self.eligible(i)) {
                self.set_focus(None, false);
                cleared = true;
            }
            if self.hover.is_some_and(|i| !self.interaction(i).hover) {
                self.dirty.extend(self.hover.take());
                cleared = true;
            }
            if self.pressed.is_some_and(|i| {
                let policy = self.interaction(i);
                !(policy.activate || policy.capture) || (self.capture.is_some() && !policy.capture)
            }) {
                self.cancel_capture();
                cleared = true;
            }
            if !cleared {
                return Ok(());
            }
        }
        Ok(())
    }
    fn layout_children(&mut self, id: WidgetId) {
        let parent = &self.nodes[&id];
        if parent.kids.is_empty() {
            return;
        }
        let s = &parent.style;
        let [x, y, w, h] = parent.rect.bounds();
        let [t, r, b, l] = s.padding;
        let border = s.border;
        let origin = [x + l + border, y + t + border];
        let space = [
            (w - l - r - 2. * border).max(0.),
            (h - t - b - 2. * border).max(0.),
        ];
        let clip = if s.visible {
            intersect(parent.clip, rect(origin[0], origin[1], space[0], space[1]))
        } else {
            empty()
        };
        let main = usize::from(!s.row);
        let cross = 1 - main;
        let mut items = vec![];
        let mut total = 0.;
        for &kid in &parent.kids {
            let n = &self.nodes[&kid];
            if n.widget.absolute.is_some() || n.style.absolute || !n.style.visible {
                continue;
            }
            let st = &n.style;
            let lengths = [st.width, st.height];
            let m = st.margin;
            let margins = [[m[3], m[1]], [m[0], m[2]]];
            let base = lengths[main]
                .resolve(
                    space[main],
                    n.intrinsic.map_or_else(
                        || {
                            if main == 1 {
                                st.font_size * 1.5 + st.padding[0] + st.padding[2]
                            } else {
                                80.
                            }
                        },
                        |size| size[main],
                    ),
                )
                .clamp(st.min[main], st.max[main].max(st.min[main]));
            total += base + margins[main].iter().sum::<f32>();
            let grow = (st.grow, (st.max[main].max(st.min[main]) - base).max(0.));
            let shrink = (st.shrink * base, (base - st.min[main]).max(0.));
            items.push((kid, base, margins, grow, shrink));
        }
        let gaps = items.len().saturating_sub(1) as f32;
        total += s.gap * gaps;
        let extra = space[main] - total;
        let growing = extra > 0.;
        let mut limits = Vec::new();
        let mut weight = 0_f64;
        if extra != 0. {
            for &(_, _, _, grow, shrink) in &items {
                let (w, capacity) = if growing { grow } else { shrink };
                if w > 0. && capacity > 0. {
                    let w = f64::from(w);
                    weight += w;
                    limits.push((f64::from(capacity) / w, w));
                }
            }
        }
        let mut remaining = f64::from(extra.abs());
        let mut factor = 0_f64;
        if weight > 0. && limits.iter().any(|(limit, _)| *limit < remaining / weight) {
            limits.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (limit, item_weight) in limits {
                if weight <= 0. || remaining <= weight * (limit - factor) {
                    break;
                }
                remaining -= weight * (limit - factor);
                factor = limit;
                weight -= item_weight;
            }
        }
        if weight > 0. {
            factor += remaining / weight;
            remaining = 0.;
        }
        let free = if growing {
            remaining.max(0.) as f32
        } else {
            0.
        };
        let mut pos = match s.justify.as_str() {
            "end" => free,
            "center" => free / 2.,
            _ => 0.,
        };
        let gap = s.gap
            + if s.justify == "space-between" && gaps > 0. {
                free / gaps
            } else {
                0.
            };
        let mut positions = vec![];
        for (kid, base, m, grow, shrink) in items {
            let st = &self.nodes[&kid].style;
            let lengths = [st.width, st.height];
            let mut dims = [0.; 2];
            let (weight, capacity) = if growing { grow } else { shrink };
            let adjustment = (f64::from(weight) * factor).min(f64::from(capacity)) as f32;
            dims[main] = if growing {
                base + adjustment
            } else {
                base - adjustment
            };
            let available = (space[cross] - m[cross][0] - m[cross][1]).max(0.);
            dims[cross] = lengths[cross]
                .resolve(
                    space[cross],
                    if s.align == "stretch" {
                        available
                    } else {
                        self.nodes[&kid]
                            .intrinsic
                            .map_or(st.font_size * 1.5, |size| size[cross])
                    },
                )
                .clamp(st.min[cross], st.max[cross].max(st.min[cross]));
            let mut at = [0.; 2];
            at[main] = pos + m[main][0];
            at[cross] = m[cross][0]
                + match s.align.as_str() {
                    "end" => available - dims[cross],
                    "center" => (available - dims[cross]) / 2.,
                    _ => 0.,
                };
            pos = at[main] + dims[main] + m[main][1] + gap;
            positions.push((kid, at, dims));
        }
        for &kid in &parent.kids {
            let n = &self.nodes[&kid];
            if !n.style.visible {
                positions.push((kid, [0.; 2], [0.; 2]));
            } else if let Some(rect) = n.widget.absolute {
                let [x, y, w, h] = rect.bounds();
                positions.push((kid, [x, y], [w, h]));
            } else if n.style.absolute {
                let st = &n.style;
                positions.push((
                    kid,
                    [st.left.resolve(space[0], 0.), st.top.resolve(space[1], 0.)],
                    std::array::from_fn(|i| {
                        [st.width, st.height][i]
                            .resolve(space[i], n.intrinsic.map_or(space[i], |size| size[i]))
                            .clamp(st.min[i], st.max[i].max(st.min[i]))
                    }),
                ));
            }
        }
        let mut limit = [0_f32; 2];
        for (_, at, dim) in &positions {
            for i in 0..2 {
                limit[i] = limit[i].max(at[i] + dim[i] - space[i]);
            }
        }
        let scroll = if s.scroll {
            [
                parent.scroll[0].min(limit[0]),
                parent.scroll[1].min(limit[1]),
            ]
        } else {
            [0.; 2]
        };
        let usable = parent.usable;
        let p = self.nodes.get_mut(&id).unwrap();
        p.limit = limit;
        p.scroll = scroll;
        for (kid, at, dims) in positions {
            let n = self.nodes.get_mut(&kid).unwrap();
            n.rect = rect(
                origin[0] + at[0] - scroll[0],
                origin[1] + at[1] - scroll[1],
                dims[0],
                dims[1],
            );
            n.clip = intersect(clip, n.rect);
            n.usable = usable && !n.widget.disabled && n.style.visible;
        }
    }
    pub fn hit(&self, p: [f32; 2]) -> Option<WidgetId> {
        let point = LogicalPoint(p.map(f64::from));
        self.visible.iter().rev().find_map(|&(id, clip)| {
            if !clip.contains(point) {
                return None;
            }
            let node = &self.nodes[&id];
            ((node.style.radius == 0. || super::rounded::contains(node.rect, node.style.radius, p))
                && self.modal.is_none_or(|m| self.under(id, m)))
            .then_some(id)
        })
    }
    #[cfg(test)]
    pub(super) fn reference_hit(&self, p: [f32; 2]) -> Option<WidgetId> {
        self.visible.iter().rev().map(|&(id, _)| id).find(|id| {
            self.nodes[id].clip.contains(LogicalPoint(p.map(f64::from)))
                && (self.nodes[id].style.radius == 0.
                    || super::rounded::contains(
                        self.nodes[id].rect,
                        self.nodes[id].style.radius,
                        p,
                    ))
                && self.modal.is_none_or(|m| self.under(*id, m))
        })
    }
    pub fn scroll_by(&mut self, id: WidgetId, delta: [f32; 2]) -> bool {
        let Some(n) = self.nodes.get_mut(&id) else {
            return false;
        };
        if !n.style.scroll || delta.iter().any(|v| !v.is_finite()) {
            return false;
        }
        let next = std::array::from_fn(|i| (n.scroll[i] + delta[i]).clamp(0., n.limit[i]));
        if next == n.scroll {
            return false;
        }
        n.scroll = next;
        self.layout_dirty = true;
        true
    }
    /// Reveal a laid-out target in each scrolling ancestor, starting with its nearest one.
    pub fn scroll_into_view(&mut self, id: WidgetId) {
        let Some(bounds) = self.bounds(id) else {
            return;
        };
        let [x, y, w, h] = bounds.bounds();
        let mut at = [x, y];
        let mut ancestor = self.parent(id);
        while let Some(p) = ancestor {
            let n = &self.nodes[&p];
            let [l, t, width, height] = n.rect.bounds();
            let [top, right, bottom, left] = n.style.padding;
            let border = n.style.border;
            let near = [l + left + border, t + top + border];
            let far = [l + width - right - border, t + height - bottom - border];
            let delta = std::array::from_fn(|i| {
                if at[i] < near[i] {
                    at[i] - near[i]
                } else {
                    (at[i] + [w, h][i] - far[i]).max(0.).min(at[i] - near[i])
                }
            });
            let old = n.scroll;
            if self.scroll_by(p, delta) {
                for i in 0..2 {
                    at[i] -= self.nodes[&p].scroll[i] - old[i];
                }
            }
            ancestor = self.parent(p);
        }
    }
    /// Maximum legal scroll offset on each axis, after layout.
    pub fn scroll_limit(&self, id: WidgetId) -> Option<[f32; 2]> {
        let node = self.nodes.get(&id)?;
        Some(if node.style.scroll {
            node.limit
        } else {
            [0.; 2]
        })
    }
    pub fn scroll_offset(&self, id: WidgetId) -> Option<[f32; 2]> {
        Some(self.nodes.get(&id)?.scroll)
    }
    pub fn route(&mut self, e: &InputEvent, scale: f64) -> Option<Action> {
        self.route_scaled(e, scale, 1.)
    }
    /// Route logical pointer coordinates and physical wheel deltas into layout units.
    pub fn route_scaled(&mut self, e: &InputEvent, scale: f64, dpi: f64) -> Option<Action> {
        if !scale.is_finite() || scale <= 0. || !dpi.is_finite() || dpi <= 0. {
            return None;
        }
        let local = |p: crate::PointerLocation| p.logical.0.map(|v| (v / scale) as f32);
        match e {
            InputEvent::PointerMoved(p) => {
                let p = local(*p);
                let hit = self.hit(p).filter(|i| self.interaction(*i).hover);
                if hit != self.hover {
                    self.dirty.extend(self.hover);
                    self.dirty.extend(hit);
                    self.hover = hit;
                }
                self.capture.map(|i| Action::Drag(i, p))
            }
            InputEvent::PointerLeft => {
                self.dirty.extend(self.hover.take());
                None
            }
            InputEvent::Button {
                button: MouseButton::Left,
                pressed,
                origin,
                position,
                ..
            } => {
                if *origin != InputOrigin::Native {
                    return self.cancel_capture().map(Action::Cancel);
                }
                let p = position.map(local);
                let hit = p.and_then(|p| self.hit(p));
                if *pressed {
                    self.cancel_capture();
                    let (id, p) = hit.zip(p)?;
                    let policy = self.interaction(id);
                    if policy.pointer_focus && self.eligible(id) {
                        self.set_focus(Some(id), false);
                    }
                    if !policy.activate && !policy.capture {
                        return None;
                    }
                    self.pressed = Some(id);
                    self.capture = policy.capture.then_some(id);
                    self.dirty.insert(id);
                    Some(Action::Press(id, p))
                } else {
                    self.cancel_capture().map(|i| {
                        if Some(i) == hit && self.interaction(i).activate {
                            Action::Activate(i)
                        } else {
                            Action::Release(i)
                        }
                    })
                }
            }
            InputEvent::FocusChanged(false) | InputEvent::CaptureChanged(CaptureChange::Lost) => {
                self.cancel_capture().map(Action::Cancel)
            }
            InputEvent::Wheel(w) => {
                let at = match w.position? {
                    WheelPosition::AtMessage(p) | WheelPosition::LastMotion(p) => p,
                };
                let delta = match w.delta {
                    WheelDelta::Lines(v) => v.map(|n| (-n * 32.) as f32),
                    WheelDelta::Pixels(v) => v.map(|n| (-n / scale / dpi) as f32),
                };
                let mut hit = self.hit(local(at));
                while let Some(id) = hit {
                    if self.scroll_by(id, delta) {
                        return Some(Action::Scroll(id));
                    }
                    if self.modal == Some(id) {
                        break;
                    }
                    hit = self.parent(id);
                }
                None
            }
            InputEvent::Key {
                key: Key::Tab,
                transition: KeyTransition::Pressed,
                modifiers,
                ..
            } => {
                let ids: Vec<_> = self
                    .order
                    .iter()
                    .copied()
                    .filter(|i| self.eligible(*i))
                    .collect();
                if !ids.is_empty() {
                    let i = ids.iter().position(|id| Some(*id) == self.focus);
                    let n = ids.len();
                    let index = if modifiers.shift {
                        i.map_or(n - 1, |i| (i + n - 1) % n)
                    } else {
                        i.map_or(0, |i| (i + 1) % n)
                    };
                    self.set_focus(Some(ids[index]), true);
                    self.scroll_into_view(ids[index]);
                }
                Some(Action::Focus(self.focus))
            }
            InputEvent::Key {
                key: Key::Space | Key::Enter,
                transition: KeyTransition::Pressed,
                ..
            } => self
                .focus
                .filter(|id| {
                    self.eligible(*id)
                        && self.nodes[id].widget.kind != "field"
                        && self.nodes[id].widget.interaction.activate
                })
                .map(Action::Activate),
            _ => None,
        }
    }
}

pub fn visible_rows(
    count: usize,
    offset: f32,
    height: f32,
    row_height: f32,
    buffer: usize,
) -> std::ops::Range<usize> {
    if !row_height.is_finite() || row_height <= 0. || !height.is_finite() || !offset.is_finite() {
        return 0..0;
    }
    let start = (offset.max(0.) / row_height).floor() as usize;
    let end = ((offset.max(0.) + height.max(0.)) / row_height).ceil() as usize;
    start.saturating_sub(buffer).min(count)..end.saturating_add(buffer).min(count)
}
