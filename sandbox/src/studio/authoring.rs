use super::*;
use physics::BodyKind;
use scene::Object;

pub(super) const TOOLS: [&str; 7] = [
    "Move (1)",
    "Rotate (2)",
    "Resize (3)",
    "Select (0)",
    "Duplicate (Ctrl+D)",
    "Rename (F2)",
    "Delete",
];
pub(super) const PRESETS: [&str; 7] = [
    "Dynamic circle",
    "Dynamic box",
    "Static platform",
    "Kinematic rotor",
    "Sensor region",
    "Static circle",
    "Kinematic circle",
];

pub(super) fn snap(v: f64, step: f64) -> f64 {
    (v / step).round() * step
}

impl Studio {
    pub(super) fn frame_objects(&mut self, all: bool) {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for &id in self.scene.doc.objects.keys() {
            if !all && !self.scene.selection.contains(&id) {
                continue;
            }
            let [a, b] = self.scene.bounds(id);
            for i in 0..2 {
                lo[i] = lo[i].min(a[i]);
                hi[i] = hi[i].max(b[i]);
            }
        }
        if !lo[0].is_finite() {
            self.camera = Camera::default();
            return;
        }
        let [_, _, w, h] = self.projection().clip.bounds();
        self.camera.center = std::array::from_fn(|i| (lo[i] + hi[i]) / 2.);
        self.camera.zoom =
            (0.85 * self.ui_scale * (w as f64 / (hi[0] - lo[0])).min(h as f64 / (hi[1] - lo[1])))
                .clamp(0.001, 2000.);
        self.log("frame");
    }

    pub(super) fn open_menu(&mut self, at: [f32; 2], adding: bool) {
        self.adding = adding;
        for (i, &id) in self.tool_items.iter().enumerate() {
            self.ui
                .set_label(id, if adding { PRESETS[i] } else { TOOLS[i] });
            self.ui.edit(id, |w| {
                w.disabled =
                    !adding && i >= 4 && (!self.scene.editing() || self.scene.selection.is_empty())
            });
        }
        self.tools.open(&mut self.ui, at, [215., 248.], self.size);
        self.layout_ui();
        self.ui.set_focus(
            Some(self.tool_items[if adding { 0 } else { self.mode as usize }]),
            true,
        );
        self.log("menu-open");
    }
    pub(super) fn choose_tool(&mut self, item: WidgetId, window: &mut WindowControl<'_>) {
        let i = self.tool_items.iter().position(|&id| id == item).unwrap();
        if self.adding {
            self.placement = Some(i);
            self.place_at(self.camera.center);
            self.scene.status = "Click viewport to place - Escape cancels".into();
            self.ui.set_focus(Some(self.ids[&Viewport]), true);
        } else {
            match i {
                4 => self.activate(Duplicate, window),
                5 => self.rename(),
                6 => self.activate(Delete, window),
                _ => {
                    self.mode = [
                        ToolMode::Translate,
                        ToolMode::Rotate,
                        ToolMode::Resize,
                        ToolMode::Select,
                    ][i]
                }
            }
        }
        self.log("menu-select");
    }
    pub(super) fn rename(&mut self) {
        if !self.scene.editing() || self.scene.selection.is_empty() {
            return;
        }
        if !self.inspector_visible() {
            self.toggle_inspector();
        }
        self.tab(1);
        self.ui.set_focus(Some(self.ids[&Name]), true);
        self.ui.scroll_into_view(self.ids[&Name]);
        self.layout_ui();
        self.scene.status = "Edit name, Enter to commit".into();
    }
    pub(super) fn place_at(&mut self, at: [f64; 2]) {
        self.cursor = if self.snapping && !self.alt {
            at.map(|v| snap(v, self.grid))
        } else {
            at
        };
    }
    pub(super) fn pending_object(&self) -> Option<Object> {
        let i = self.placement?;
        let mut o = Object::platform(PRESETS[i], self.cursor);
        o.kind = match i {
            0 | 1 => BodyKind::Dynamic,
            3 | 6 => BodyKind::Kinematic,
            _ => BodyKind::Static,
        };
        o.circle = matches!(i, 0 | 5 | 6);
        if o.circle || i == 1 {
            o.half = [0.23; 2];
        }
        if i == 3 {
            o.velocity.angular = 1.;
        }
        if i == 6 {
            o.velocity.linear[0] = 0.5;
        }
        o.sensor = i == 4;
        Some(o)
    }
    pub(super) fn row_keys(&self) -> Vec<usize> {
        let needle = self.filter.text().to_lowercase();
        self.scene
            .doc
            .objects
            .iter()
            .filter(|(_, o)| needle.is_empty() || o.name.to_lowercase().contains(&needle))
            .map(|(&id, _)| id)
            .collect()
    }
    pub(super) fn focus_row(&mut self, index: usize, extend: bool) {
        if self.scene.has_draft() {
            self.scene.status = "Apply or cancel the object draft first".into();
            return;
        }
        let keys = self.row_keys();
        if let Some(&id) = keys.get(index) {
            if extend {
                self.scene.toggle(id);
            } else {
                self.scene.select(id);
                self.scene.status = format!("Selected {}", self.scene.draft.name);
            }
            self.page = index / 8;
            self.field.reset(&self.scene.draft.name);
            self.update_labels();
            self.layout_ui();
            let widget = self.ids[&Row(index % 8)];
            self.ui.set_focus(Some(widget), true);
            self.ui.scroll_into_view(widget);
            self.log("row");
        }
    }
    pub(super) fn authoring_input(
        &mut self,
        e: &InputEvent,
        scale: f64,
        window: &mut WindowControl<'_>,
    ) -> bool {
        match e {
            InputEvent::FocusChanged(false)
            | InputEvent::Window { .. }
            | InputEvent::PointerLeft => {
                self.pan = None;
                self.alt = false;
            }
            InputEvent::ModifiersChanged(m) => self.alt = m.alt,
            InputEvent::Button {
                button: MouseButton::Middle,
                pressed,
                position,
                ..
            } => {
                self.pan = None;
                if *pressed
                    && self.gesture.is_none()
                    && let Some(p) = position
                {
                    let at = p.logical.0.map(|v| (v / scale) as f32);
                    if self.ui.hit(at) == Some(self.ids[&Viewport]) {
                        self.pan = Some(self.projection().world(at));
                    }
                }
                return true;
            }
            InputEvent::PointerMoved(p) => {
                let at = p.logical.0.map(|v| (v / scale) as f32);
                let world = self.projection().world(at);
                if let Some(start) = self.pan {
                    for i in 0..2 {
                        self.camera.center[i] += start[i] - world[i];
                    }
                    return true;
                }
                if self.placement.is_some() {
                    self.place_at(world);
                }
            }
            _ => {}
        }
        if self.ui.focus() == Some(self.ids[&Filter]) {
            if let Ok(true) = self.filter.handle(e, window) {
                self.page = 0;
                return true;
            }
            return false;
        }
        if let InputEvent::Key {
            key,
            transition: KeyTransition::Pressed,
            modifiers,
            ..
        } = e
        {
            if matches!(self.gesture, Some(Gesture::Viewport(_)))
                && matches!(self.mode, ToolMode::Translate)
                && matches!(key, Key::X | Key::Y)
                && !modifiers.control
            {
                let axis = usize::from(*key == Key::Y);
                self.axis = (self.axis != Some(axis)).then_some(axis);
                return true;
            }
            if *key == Key::Escape && self.placement.take().is_some() {
                self.scene.status = "Placement cancelled".into();
                return true;
            }
            if self.text_focus() || self.gesture.is_some() {
                return false;
            }
            let command = modifiers.control || modifiers.super_key;
            if self.scene.has_draft() && ((*key == Key::A && command) || *key == Key::Escape) {
                self.scene.status = "Apply or cancel the object draft first".into();
                return true;
            }
            let row = (0..8).find(|&i| self.ui.focus() == Some(self.ids[&Row(i)]));
            match key {
                Key::ArrowUp | Key::ArrowDown if row.is_some() => {
                    let index = self.page * 8 + row.unwrap();
                    self.focus_row(
                        if *key == Key::ArrowUp {
                            index.saturating_sub(1)
                        } else {
                            index + 1
                        },
                        modifiers.shift,
                    );
                }
                Key::A if command => self.scene.choose(
                    self.scene.doc.objects.keys().copied().collect(),
                    self.scene.selected,
                ),
                Key::D if command => self.activate(Duplicate, window),
                Key::Delete => self.activate(Delete, window),
                Key::F2 => self.rename(),
                Key::Escape => self.scene.choose(Default::default(), scene::NONE),
                Key::F if !command => self.frame_objects(modifiers.shift),
                Key::G if !command => self.activate(Snap, window),
                Key::Digit0 => self.mode = ToolMode::Select,
                _ => return false,
            }
            self.field.reset(&self.scene.draft.name);
            self.log("shortcut");
            return true;
        }
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_and_framing() {
        assert_eq!(snap(-0.375, 0.25), -0.5);
        assert_eq!(snap(0.374, 0.25), 0.25);
        let mut a = Studio::new(false, false, 1.25);
        for size in [[800., 480.], [2200., 440.], [670., 1100.]] {
            a.size = size;
            a.arrange();
            a.frame_objects(true);
            let cam = a.projection();
            let [x, y, w, h] = cam.clip.bounds();
            for &id in a.scene.doc.objects.keys() {
                for point in a.scene.bounds(id) {
                    let [px, py] = cam.project(point);
                    assert!(px > x && py > y && px < x + w && py < y + h);
                }
            }
        }
    }
}
