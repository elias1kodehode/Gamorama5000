//! Ergonomic fluent builder and one-line [`PresentationFrame`] driver for
//! retained [`WidgetTree`] + GCSS screens.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use super::edit::TextBuffer;
use super::gcss::{Diagnostic, Stylesheet};
use super::presets::dark_theme_stylesheet;
use super::tree::{Action, Widget, WidgetId, WidgetTree};
use super::view::WidgetPainter;
use crate::presentation::PresentationFrame;
#[cfg(feature = "builtin-font")]
use crate::text::FontError;
use crate::text::{FontHandle, Fonts};
use crate::{
    InputEvent, InputOrigin, InputState, Key, KeyTransition, MouseButton, Transform2d,
    WindowControl,
};

/// Compact per-tick interaction report returned after driving a retained UI
/// screen against [`PresentationFrame`] and [`InputState`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiFrameReport {
    /// Widgets activated during this tick (button clicks, checkbox toggles, or
    /// keyboard Space/Enter confirmations).
    pub activated: Vec<WidgetId>,
    /// All [`Action`]s emitted while routing this tick's input events.
    pub actions: Vec<Action>,
    /// `true` whenever the pointer interacted with or hovered any non-root UI
    /// widget (or a modal subtree was active), so gameplay code can gate world
    /// aiming and clicking with `if !report.consumed_pointer`.
    pub consumed_pointer: bool,
    /// `true` whenever keyboard or text-editing input was consumed by the UI or
    /// a focused text field, so gameplay code can gate movement keys with
    /// `if !report.consumed_keyboard`.
    pub consumed_keyboard: bool,
    /// Currently focused widget after routing and layout.
    pub focused: Option<WidgetId>,
    /// Currently hovered widget after routing and layout.
    pub hovered: Option<WidgetId>,
}

impl UiFrameReport {
    /// Returns `true` if `id` was activated during this tick.
    pub fn was_activated(&self, id: WidgetId) -> bool {
        self.activated.contains(&id)
    }
}

/// Fluent builder for assembling retained [`WidgetTree`] hierarchies without
/// manual parent-ID plumbing.
///
/// Can target either a standalone [`WidgetTree`] via [`UiBuilder::new`] or a
/// [`UiScreen`] via [`UiScreen::build`] (which also auto-registers [`TextBuffer`]
/// storage for every [`Self::text_field`]).
pub struct UiBuilder<'a> {
    tree: &'a mut WidgetTree,
    fields: Option<&'a mut BTreeMap<WidgetId, TextBuffer>>,
    parent: WidgetId,
}

impl<'a> UiBuilder<'a> {
    /// Starts building children under `tree.root()`.
    pub fn new(tree: &'a mut WidgetTree) -> Self {
        let parent = tree.root();
        Self {
            tree,
            fields: None,
            parent,
        }
    }

    /// Starts building children under `parent`.
    pub fn at(tree: &'a mut WidgetTree, parent: WidgetId) -> Self {
        Self {
            tree,
            fields: None,
            parent,
        }
    }

    fn with_fields(
        tree: &'a mut WidgetTree,
        fields: &'a mut BTreeMap<WidgetId, TextBuffer>,
        parent: WidgetId,
    ) -> Self {
        Self {
            tree,
            fields: Some(fields),
            parent,
        }
    }

    /// Returns the container widget currently receiving new children.
    pub fn parent(&self) -> WidgetId {
        self.parent
    }

    /// Borrows the underlying [`WidgetTree`].
    pub fn tree(&self) -> &WidgetTree {
        self.tree
    }

    /// Mutably borrows the underlying [`WidgetTree`].
    pub fn tree_mut(&mut self) -> &mut WidgetTree {
        self.tree
    }

    /// Adds a custom [`Widget`] under the current parent, returning an error if
    /// the tree budget is exceeded or the parent does not exist.
    pub fn try_widget(&mut self, widget: Widget) -> Result<WidgetId, &'static str> {
        self.tree.add(self.parent, widget)
    }

    /// Adds a custom [`Widget`] under the current parent.
    pub fn widget(&mut self, widget: Widget) -> WidgetId {
        self.try_widget(widget)
            .expect("retained UI widget insertion should stay within tree limits")
    }

    /// Adds a container [`Widget`] and runs `build` scoped to its children.
    pub fn container(
        &mut self,
        widget: Widget,
        build: impl FnOnce(&mut UiBuilder<'_>),
    ) -> WidgetId {
        let id = self.widget(widget);
        let mut child = UiBuilder {
            tree: self.tree,
            fields: self.fields.as_deref_mut(),
            parent: id,
        };
        build(&mut child);
        id
    }

    /// Adds a full-viewport translucent `.scrim` modal backdrop and builds its
    /// children inside it.
    pub fn scrim(&mut self, name: &str, build: impl FnOnce(&mut UiBuilder<'_>)) -> WidgetId {
        self.container(Widget::new("panel", name).class("scrim"), build)
    }

    /// Adds a centered `.card` container (default `400px x 340px` in
    /// [`crate::ui::DARK_THEME_GCSS`]) and builds its children inside it.
    pub fn card(&mut self, name: &str, build: impl FnOnce(&mut UiBuilder<'_>)) -> WidgetId {
        self.container(Widget::new("panel", name).class("card"), build)
    }

    /// Adds a `.card` container with explicit logical `width` and `height`.
    pub fn card_sized(
        &mut self,
        name: &str,
        width: f32,
        height: f32,
        build: impl FnOnce(&mut UiBuilder<'_>),
    ) -> WidgetId {
        let mut widget = Widget::new("panel", name).class("card");
        if width.is_finite() && width > 0.0 {
            widget = widget.style("width", &format!("{width}px"));
        }
        if height.is_finite() && height > 0.0 {
            widget = widget.style("height", &format!("{height}px"));
        }
        self.container(widget, build)
    }

    /// Adds a bordered `.panel` surface container.
    pub fn panel(&mut self, name: &str, build: impl FnOnce(&mut UiBuilder<'_>)) -> WidgetId {
        self.container(Widget::new("panel", name).class("panel"), build)
    }

    /// Adds a horizontal `.row` flex container.
    pub fn row(&mut self, name: &str, build: impl FnOnce(&mut UiBuilder<'_>)) -> WidgetId {
        self.container(Widget::new("panel", name).class("row"), build)
    }

    /// Adds a vertical `.column` flex container.
    pub fn column(&mut self, name: &str, build: impl FnOnce(&mut UiBuilder<'_>)) -> WidgetId {
        self.container(Widget::new("panel", name).class("column"), build)
    }

    /// Adds a vertically scrollable `.scroll-list` container.
    pub fn scroll_list(&mut self, name: &str, build: impl FnOnce(&mut UiBuilder<'_>)) -> WidgetId {
        self.container(Widget::new("panel", name).class("scroll-list"), build)
    }

    /// Adds a centered `.title` heading label.
    pub fn title(&mut self, text: impl Into<String>) -> WidgetId {
        self.widget(Widget::new("label", "title").class("title").label(text))
    }

    /// Adds a standard `.label` text widget.
    pub fn label(&mut self, text: impl Into<String>) -> WidgetId {
        self.widget(Widget::new("label", "label").class("label").label(text))
    }

    /// Adds a muted `.subtitle` helper label.
    pub fn muted_label(&mut self, text: impl Into<String>) -> WidgetId {
        self.widget(
            Widget::new("label", "subtitle")
                .class("subtitle")
                .label(text),
        )
    }

    /// Adds a standard clickable `.btn` button.
    pub fn button(&mut self, name: &str, label: impl Into<String>) -> WidgetId {
        self.widget(Widget::new("button", name).class("btn").label(label))
    }

    /// Adds an accent `.btn-primary` button (emerald in [`crate::ui::DARK_THEME_GCSS`]).
    pub fn primary_button(&mut self, name: &str, label: impl Into<String>) -> WidgetId {
        self.widget(
            Widget::new("button", name)
                .class("btn")
                .class("btn-primary")
                .label(label),
        )
    }

    /// Adds a destructive `.btn-danger` button (coral in [`crate::ui::DARK_THEME_GCSS`]).
    pub fn danger_button(&mut self, name: &str, label: impl Into<String>) -> WidgetId {
        self.widget(
            Widget::new("button", name)
                .class("btn")
                .class("btn-danger")
                .label(label),
        )
    }

    /// Adds a selectable `.list-item` button intended for `.scroll-list` rows.
    pub fn list_item(&mut self, name: &str, label: impl Into<String>) -> WidgetId {
        self.widget(Widget::new("button", name).class("list-item").label(label))
    }

    /// Adds a toggleable `checkbox` (`.toggle`) whose checked state flips
    /// automatically when activated through [`UiScreen`].
    pub fn checkbox(&mut self, name: &str, label: impl Into<String>, checked: bool) -> WidgetId {
        let mut widget = Widget::new("checkbox", name).class("toggle").label(label);
        widget.checked = checked;
        self.widget(widget)
    }

    /// Adds an editable single-line `.field` text input.
    ///
    /// When constructed through [`UiScreen::build`], a [`TextBuffer`] bounded by
    /// `max_bytes` and seeded with `initial_text` is automatically registered
    /// and kept in sync with pointer clicks, keyboard editing, and painting.
    pub fn text_field(&mut self, name: &str, initial_text: &str, max_bytes: usize) -> WidgetId {
        let id = self.widget(Widget::new("field", name).class("field"));
        if let Some(fields) = self.fields.as_deref_mut() {
            let mut buffer = TextBuffer::new(false, max_bytes.max(1));
            let _ = buffer.reset(initial_text);
            fields.insert(id, buffer);
        }
        id
    }
}

/// Self-contained retained UI screen owning a [`WidgetTree`], [`WidgetPainter`],
/// and per-field [`TextBuffer`] map for one-line [`PresentationFrame`] integration.
pub struct UiScreen {
    tree: WidgetTree,
    painter: WidgetPainter,
    fields: BTreeMap<WidgetId, TextBuffer>,
    scale: f64,
}

impl UiScreen {
    /// Creates a new retained UI screen with a caller-supplied font and [`Stylesheet`].
    pub fn new(font: FontHandle, fonts: Fonts, stylesheet: Stylesheet) -> Result<Self, Diagnostic> {
        let mut tree = WidgetTree::new();
        tree.stylesheet(stylesheet)?;
        Ok(Self {
            tree,
            painter: WidgetPainter::new(font, fonts),
            fields: BTreeMap::new(),
            scale: 1.0,
        })
    }

    /// Creates a new retained UI screen preloaded with [`dark_theme_stylesheet`].
    pub fn with_dark_theme(font: FontHandle, fonts: Fonts) -> Self {
        Self::new(font, fonts, dark_theme_stylesheet())
            .expect("built-in dark_theme_stylesheet must apply to an empty tree")
    }

    /// Creates a new retained UI screen using the embedded fallback font
    /// ([`Fonts::with_builtin`]) and [`dark_theme_stylesheet`].
    ///
    /// Requires the optional `builtin-font` Cargo feature.
    #[cfg(feature = "builtin-font")]
    pub fn with_builtin_dark() -> Result<Self, FontError> {
        let (fonts, font) = Fonts::with_builtin()?;
        Ok(Self::with_dark_theme(font, fonts))
    }

    /// Starts a fluent [`UiBuilder`] scoped to the screen root.
    pub fn build(&mut self) -> UiBuilder<'_> {
        let root = self.tree.root();
        UiBuilder::with_fields(&mut self.tree, &mut self.fields, root)
    }

    /// Starts a fluent [`UiBuilder`] scoped to an existing container widget.
    pub fn build_in(&mut self, parent: WidgetId) -> UiBuilder<'_> {
        UiBuilder::with_fields(&mut self.tree, &mut self.fields, parent)
    }

    /// Borrows the underlying [`WidgetTree`].
    pub fn tree(&self) -> &WidgetTree {
        &self.tree
    }

    /// Mutably borrows the underlying [`WidgetTree`].
    pub fn tree_mut(&mut self) -> &mut WidgetTree {
        &mut self.tree
    }

    /// Borrows the underlying [`WidgetPainter`].
    pub fn painter(&self) -> &WidgetPainter {
        &self.painter
    }

    /// Mutably borrows the underlying [`WidgetPainter`].
    pub fn painter_mut(&mut self) -> &mut WidgetPainter {
        &mut self.painter
    }

    /// Returns the UI layout scale factor (`1.0` by default).
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Sets the UI layout scale factor (ignored if non-finite or `<= 0.0`).
    pub fn set_scale(&mut self, scale: f64) {
        if scale.is_finite() && scale > 0.0 {
            self.scale = scale;
        }
    }

    /// Restricts input routing to `modal` and its descendants (or clears modal
    /// capture when `None`).
    pub fn set_modal(&mut self, modal: Option<WidgetId>) {
        self.tree.set_modal(modal);
    }

    /// Registers or replaces the [`TextBuffer`] associated with a `field` widget.
    pub fn register_field(&mut self, id: WidgetId, buffer: TextBuffer) {
        self.fields.insert(id, buffer);
    }

    /// Returns the current text of a registered text field, if present.
    pub fn field_text(&self, id: WidgetId) -> Option<&str> {
        self.fields.get(&id).map(TextBuffer::text)
    }

    /// Replaces the text of a registered text field, resetting its undo history.
    pub fn set_field_text(&mut self, id: WidgetId, text: &str) -> bool {
        self.fields.get_mut(&id).is_some_and(|buf| buf.reset(text))
    }

    /// Borrows a registered [`TextBuffer`].
    pub fn field_buffer(&self, id: WidgetId) -> Option<&TextBuffer> {
        self.fields.get(&id)
    }

    /// Mutably borrows a registered [`TextBuffer`].
    pub fn field_buffer_mut(&mut self, id: WidgetId) -> Option<&mut TextBuffer> {
        self.fields.get_mut(&id)
    }

    /// Returns whether a checkbox/toggle widget is currently checked.
    pub fn is_checked(&self, id: WidgetId) -> bool {
        self.tree.widget(id).is_some_and(|w| w.checked)
    }

    /// Updates a checkbox/toggle widget's checked state.
    pub fn set_checked(&mut self, id: WidgetId, checked: bool) -> bool {
        self.tree.edit(id, |w| w.checked = checked)
    }

    /// Routes input from `input`, lays out the tree against `frame`'s logical
    /// viewport, paints all widgets (including registered text fields) onto
    /// `frame.overlay()`, and returns a compact [`UiFrameReport`].
    ///
    /// Works identically in both native apps and [`crate::HeadlessApp`].
    pub fn update_and_draw(
        &mut self,
        frame: &mut PresentationFrame,
        input: &InputState,
    ) -> UiFrameReport {
        drive_tree_internal(
            &mut self.tree,
            &mut self.painter,
            Some(&mut self.fields),
            frame,
            input,
            None,
            self.scale,
        )
    }

    /// Same as [`Self::update_and_draw`], additionally enabling platform text
    /// input (IME) while a text field is focused and wiring clipboard shortcuts
    /// (`Ctrl+C`/`Ctrl+X`/`Ctrl+V`) through `window`.
    pub fn update_and_draw_interactive(
        &mut self,
        frame: &mut PresentationFrame,
        input: &InputState,
        window: &mut WindowControl<'_>,
    ) -> UiFrameReport {
        drive_tree_internal(
            &mut self.tree,
            &mut self.painter,
            Some(&mut self.fields),
            frame,
            input,
            Some(window),
            self.scale,
        )
    }
}

impl WidgetTree {
    /// One-line [`PresentationFrame`] driver for callers managing a standalone
    /// [`WidgetTree`] and [`WidgetPainter`] directly.
    ///
    /// Lays out the tree against `frame`'s logical viewport, routes ordered
    /// events from `input`, refreshes hover/focus/active styles immediately,
    /// paints onto `frame.overlay()`, and returns a [`UiFrameReport`].
    pub fn drive_presentation(
        &mut self,
        frame: &mut PresentationFrame,
        input: &InputState,
        painter: &mut WidgetPainter,
    ) -> UiFrameReport {
        drive_tree_internal(self, painter, None, frame, input, None, 1.0)
    }
}

fn drive_tree_internal(
    tree: &mut WidgetTree,
    painter: &mut WidgetPainter,
    mut fields: Option<&mut BTreeMap<WidgetId, TextBuffer>>,
    frame: &mut PresentationFrame,
    input: &InputState,
    mut window: Option<&mut WindowControl<'_>>,
    scale: f64,
) -> UiFrameReport {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (viewport, dpi) = frame
        .metrics()
        .map(|m| {
            let [w, h] = m.logical_size();
            ([(w / scale) as f32, (h / scale) as f32], m.scale_factor())
        })
        .unwrap_or(([0.0, 0.0], 1.0));

    // Ensure geometry and hit-test bounds are current before routing tick-0 events.
    let _ = tree.layout_measured(viewport, painter);

    let mut report = UiFrameReport::default();
    let root = tree.root();

    for event in input.events() {
        let mut field_handled_key = false;
        let is_tab = matches!(
            event,
            InputEvent::Key {
                key: Key::Tab,
                transition: KeyTransition::Pressed,
                ..
            }
        );

        // Route text/key editing into the focused TextBuffer (letting Tab fall through to tree).
        if !is_tab
            && let Some(focused) = tree.focus()
            && let Some(map) = fields.as_deref_mut()
            && let Some(buf) = map.get_mut(&focused)
        {
            let handled = if let Some(win) = window.as_deref_mut() {
                buf.handle(event, win).unwrap_or(false)
            } else {
                handle_text_buffer_headless(buf, event)
            };
            if handled {
                field_handled_key = true;
                report.consumed_keyboard = true;
            }
        }

        // Blur focus if user clicks outside all UI widgets (when not modal).
        if tree.modal().is_none()
            && let InputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
                origin: InputOrigin::Native,
                position: Some(pos),
                ..
            } = event
        {
            let local = pos.logical.0.map(|v| (v / scale) as f32);
            if tree.hit(local).is_none() {
                tree.set_focus(None, false);
            }
        }

        if let Some(action) = tree.route_scaled(event, scale, dpi) {
            match action {
                Action::Press(id, pos) => {
                    if id != root {
                        report.consumed_pointer = true;
                    }
                    if let Some(map) = fields.as_deref_mut()
                        && let Some(buf) = map.get_mut(&id)
                    {
                        let byte = painter.field_byte_at(tree, id, buf, pos);
                        let extend = matches!(
                            event,
                            InputEvent::Button { modifiers, .. } if modifiers.shift
                        );
                        buf.select_to(byte, extend);
                    }
                }
                Action::Drag(id, pos) => {
                    if id != root {
                        report.consumed_pointer = true;
                    }
                    if let Some(map) = fields.as_deref_mut()
                        && let Some(buf) = map.get_mut(&id)
                    {
                        let byte = painter.field_byte_at(tree, id, buf, pos);
                        buf.select_to(byte, true);
                    }
                }
                Action::Release(id) | Action::Cancel(id) | Action::Scroll(id) => {
                    if id != root {
                        report.consumed_pointer = true;
                    }
                }
                Action::Activate(id) => {
                    if matches!(event, InputEvent::Key { .. }) {
                        report.consumed_keyboard = true;
                    } else if id != root {
                        report.consumed_pointer = true;
                    }
                    if tree.widget(id).is_some_and(|w| w.kind == "checkbox") {
                        tree.edit(id, |w| w.checked = !w.checked);
                    }
                    report.activated.push(id);
                }
                Action::Focus(_) => {
                    if matches!(event, InputEvent::Key { .. }) {
                        report.consumed_keyboard = true;
                    }
                }
            }
            report.actions.push(action);
        } else if !field_handled_key
            && matches!(
                event,
                InputEvent::Button {
                    position: Some(pos),
                    ..
                } if tree
                    .hit(pos.logical.0.map(|v| (v / scale) as f32))
                    .is_some_and(|id| id != root)
            )
        {
            report.consumed_pointer = true;
        }
    }

    // Re-run layout so hover/focus/active/checked/scroll updates paint on this same frame.
    let _ = tree.layout_measured(viewport, painter);

    let pointer = frame
        .pointer()
        .map(|obs| obs.logical().0)
        .or_else(|| input.cursor_position().map(|(x, y)| [x, y]))
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .map(|p| [(p[0] / scale) as f32, (p[1] / scale) as f32]);

    if tree.modal().is_some()
        || tree.capture().is_some_and(|id| id != root)
        || tree.hover().is_some_and(|id| id != root)
        || pointer.is_some_and(|p| tree.hit(p).is_some_and(|id| id != root))
    {
        report.consumed_pointer = true;
    }

    let focused_field = tree
        .focus()
        .and_then(|id| tree.widget(id))
        .is_some_and(|w| w.kind == "field");
    if focused_field {
        report.consumed_keyboard = true;
    }
    if let Some(win) = window {
        win.set_text_input_enabled(focused_field);
    }

    report.focused = tree.focus();
    report.hovered = tree.hover();

    // Paint onto the overlay layer (with optional UI scale transform).
    let mut overlay = frame.overlay();
    let scaled = if (scale - 1.0).abs() > f64::EPSILON
        && let Some(transform) = Transform2d::new([0.0, 0.0], 0.0, scale)
    {
        overlay.set_transform(transform);
        true
    } else {
        false
    };
    if let Some(map) = fields {
        for &id in tree.order() {
            if let Some(buf) = map.get(&id) {
                painter.paint_field(tree, id, &mut overlay, buf);
            } else {
                painter.paint_widget(tree, id, &mut overlay);
            }
        }
    } else {
        painter.paint(tree, &mut overlay);
    }
    if scaled {
        overlay.reset_transform();
    }

    report
}

fn handle_text_buffer_headless(buf: &mut TextBuffer, event: &InputEvent) -> bool {
    match event {
        InputEvent::TextCommitted(s) => buf.replace(s),
        InputEvent::ImeAvailable(false) | InputEvent::FocusChanged(false) => {
            buf.clear_preedit();
            false
        }
        InputEvent::Key {
            key,
            transition,
            modifiers,
            ..
        } if *transition != KeyTransition::Released => {
            let command = modifiers.control || modifiers.super_key;
            buf.key(*key, modifiers.shift, command)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::PresentationConfig;
    use crate::{AppBuilder, InputScript, WindowConfig};
    use std::sync::Arc;

    const TEST_FONT: &[u8] =
        include_bytes!("../../../../sandbox/assets/fonts/noto-sans-regular.ttf");

    fn test_screen() -> UiScreen {
        let mut fonts = Fonts::new();
        let font = fonts
            .register(Arc::from(TEST_FONT), 0)
            .expect("test font should register");
        UiScreen::with_dark_theme(font, fonts)
    }

    #[test]
    fn builder_modal_click_consumes_pointer_toggles_checkbox_and_passes_outside_clicks() {
        let mut screen = test_screen();
        let mut apply_id = None;
        let mut toggle_id = None;
        let mut field_id = None;

        screen.build().card_sized("settings", 360.0, 260.0, |ui| {
            ui.title("Settings");
            ui.label("Player Name");
            field_id = Some(ui.text_field("name", "Pilot", 32));
            toggle_id = Some(ui.checkbox("invert", "Invert Y-Axis", false));
            ui.row("actions", |ui| {
                apply_id = Some(ui.primary_button("apply", "Apply"));
                ui.button("back", "Back");
            });
        });

        let apply = apply_id.unwrap();
        let toggle = toggle_id.unwrap();
        let field = field_id.unwrap();

        // Pre-layout at 800x600 so we know exact button & toggle centers for scripted clicks.
        screen
            .tree
            .layout_measured([800.0, 600.0], &mut screen.painter)
            .unwrap();
        let apply_bounds = screen.tree().bounds(apply).unwrap().bounds();
        let toggle_bounds = screen.tree().bounds(toggle).unwrap().bounds();
        let apply_cx = f64::from(apply_bounds[0] + apply_bounds[2] * 0.5);
        let apply_cy = f64::from(apply_bounds[1] + apply_bounds[3] * 0.5);
        let toggle_cx = f64::from(toggle_bounds[0] + toggle_bounds[2] * 0.5);
        let toggle_cy = f64::from(toggle_bounds[1] + toggle_bounds[3] * 0.5);

        struct State {
            screen: UiScreen,
            apply_hits: u32,
            consumed_on_apply: bool,
            world_clicks: u32,
            tab_consumed_keyboard: bool,
        }

        let script = InputScript::new()
            // Tick 0: click the Apply button
            .mouse_click(0, apply_cx, apply_cy, MouseButton::Left)
            // Tick 1: click the checkbox toggle
            .mouse_click(1, toggle_cx, toggle_cy, MouseButton::Left)
            // Tick 2: click outside the centered card -> passes through to world
            .mouse_click(2, 16.0, 16.0, MouseButton::Left)
            // Tick 3: press Tab to cycle keyboard focus
            .key_down(3, Key::Tab);

        let report = AppBuilder::new(WindowConfig {
            title: "RetainedModal".into(),
            width: 800,
            height: 600,
        })
        .presentation(PresentationConfig::default())
        .with_state(State {
            screen,
            apply_hits: 0,
            consumed_on_apply: false,
            world_clicks: 0,
            tab_consumed_keyboard: false,
        })
        .run_headless(4, &script, |state, _dt, input, frame| {
            let ui_report = state.screen.update_and_draw(frame, input);
            if ui_report.was_activated(apply) {
                state.apply_hits += 1;
                state.consumed_on_apply = ui_report.consumed_pointer;
            }
            if !ui_report.consumed_pointer && input.is_mouse_button_pressed(MouseButton::Left) {
                state.world_clicks += 1;
            }
            if input.is_key_pressed(Key::Tab) {
                state.tab_consumed_keyboard = ui_report.consumed_keyboard;
            }
        })
        .expect("headless run should succeed");

        assert_eq!(report.state.apply_hits, 1);
        assert!(report.state.consumed_on_apply);
        assert!(report.state.screen.is_checked(toggle));
        assert_eq!(report.state.world_clicks, 1);
        assert!(report.state.tab_consumed_keyboard);
        assert_eq!(report.state.screen.field_text(field), Some("Pilot"));
    }

    #[test]
    fn standalone_widget_tree_drive_presentation_routes_and_paints() {
        let mut fonts = Fonts::new();
        let font = fonts
            .register(Arc::from(TEST_FONT), 0)
            .expect("test font should register");
        let mut painter = WidgetPainter::new(font, fonts);
        let mut tree = WidgetTree::new();
        tree.stylesheet(dark_theme_stylesheet()).unwrap();

        let mut btn_id = None;
        UiBuilder::new(&mut tree).card_sized("box", 240.0, 120.0, |ui| {
            btn_id = Some(ui.primary_button("ok", "OK"));
        });
        let btn = btn_id.unwrap();
        tree.layout_measured([400.0, 300.0], &mut painter).unwrap();
        let [x, y, w, h] = tree.bounds(btn).unwrap().bounds();

        struct Standalone {
            tree: WidgetTree,
            painter: WidgetPainter,
            activated: bool,
            consumed: bool,
            overlay_cmds: usize,
        }

        let script = InputScript::new().mouse_click(
            0,
            f64::from(x + w * 0.5),
            f64::from(y + h * 0.5),
            MouseButton::Left,
        );

        let report = AppBuilder::new(WindowConfig {
            title: "StandaloneTree".into(),
            width: 400,
            height: 300,
        })
        .presentation(PresentationConfig::default())
        .with_state(Standalone {
            tree,
            painter,
            activated: false,
            consumed: false,
            overlay_cmds: 0,
        })
        .run_headless(1, &script, |s, _dt, input, frame| {
            let ui_report = s.tree.drive_presentation(frame, input, &mut s.painter);
            s.activated = ui_report.was_activated(btn);
            s.consumed = ui_report.consumed_pointer;
            s.overlay_cmds = frame.overlay_command_count();
        })
        .expect("headless run should succeed");

        assert!(report.state.activated);
        assert!(report.state.consumed);
        assert!(report.state.overlay_cmds > 0);
    }

    #[cfg(feature = "builtin-font")]
    #[test]
    fn headless_capture_renders_retained_dark_theme_card_field_and_button() {
        use crate::{CaptureError, Color, HeadlessRenderer};

        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        let mut screen = UiScreen::with_builtin_dark().expect("builtin dark screen should load");
        let mut title_id = None;
        let mut field_id = None;
        let mut apply_id = None;

        screen.build().card_sized("profile", 280.0, 200.0, |ui| {
            title_id = Some(ui.title("PROFILE"));
            field_id = Some(ui.text_field("callsign", "ACE-01", 24));
            ui.checkbox("audio", "Retro SFX", true);
            ui.row("actions", |ui| {
                apply_id = Some(ui.primary_button("apply", "APPLY"));
                ui.danger_button("quit", "QUIT");
            });
        });

        let title = title_id.unwrap();
        let field = field_id.unwrap();
        let apply = apply_id.unwrap();

        let mut app = AppBuilder::new(WindowConfig {
            title: "RetainedCapture".into(),
            width: 360,
            height: 260,
        })
        .presentation(PresentationConfig {
            background: Color::srgb_u8(6, 8, 12, 255),
            ..PresentationConfig::default()
        })
        .with_state(screen)
        .build_headless(|screen, _dt, input, frame| {
            let _ = screen.update_and_draw(frame, input);
        })
        .expect("headless app should build");

        app.step();

        let captured = app
            .capture_frame(&mut renderer)
            .expect("single-shot capture should succeed");
        assert_eq!(captured.width, 360);
        assert_eq!(captured.height, 260);

        let pixel = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * captured.width + x) * 4) as usize;
            [
                captured.rgba[i],
                captured.rgba[i + 1],
                captured.rgba[i + 2],
                captured.rgba[i + 3],
            ]
        };

        let bg = pixel(4, 4);
        // Primary APPLY button should render in bright emerald green.
        let [bx, by, bw, bh] = app.state().tree().bounds(apply).unwrap().bounds();
        let btn_px = pixel((bx + 6.0) as u32, (by + bh * 0.5) as u32);
        assert!(
            btn_px[1] > 120 && btn_px[1] > btn_px[0] + 50 && btn_px[1] > bg[1] + 80,
            "expected emerald primary button fill, got {btn_px:?} vs bg {bg:?}"
        );

        // Title ("PROFILE") and text field ("ACE-01") regions should contain bright glyph pixels.
        let count_bright = |rect: [f32; 4]| -> usize {
            let x0 = (rect[0].max(0.0) as u32).min(captured.width);
            let y0 = (rect[1].max(0.0) as u32).min(captured.height);
            let x1 = ((rect[0] + rect[2]).max(0.0) as u32).min(captured.width);
            let y1 = ((rect[1] + rect[3]).max(0.0) as u32).min(captured.height);
            let mut count = 0;
            for y in y0..y1 {
                for x in x0..x1 {
                    let px = pixel(x, y);
                    if px[0] > 180 && px[1] > 180 && px[2] > 180 {
                        count += 1;
                    }
                }
            }
            count
        };

        let title_rect = app.state().tree().bounds(title).unwrap().bounds();
        let field_rect = app.state().tree().bounds(field).unwrap().bounds();
        let title_glyphs = count_bright(title_rect);
        let field_glyphs = count_bright(field_rect);
        assert!(
            title_glyphs > 30,
            "expected rendered glyphs for PROFILE title, found {title_glyphs}"
        );
        assert!(
            field_glyphs > 20,
            "expected rendered glyphs for ACE-01 text field, found {field_glyphs}"
        );
        assert!(bw > 40.0);
    }
}
