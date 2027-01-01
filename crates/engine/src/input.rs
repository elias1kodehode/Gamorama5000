use std::collections::HashSet;
use std::hash::Hash;

mod events;
#[cfg(test)]
mod measure;
use events::EventBatch;
pub use events::{
    CaptureChange, InputDiagnostics, InputEvent, InputOrigin, KeyTransition, Modifiers,
    PointerLocation, ScrollPhase, WheelDelta, WheelEvent, WheelPosition,
};

/// A supported physical keyboard key. Letter and digit names refer to their
/// positions on a standard US keyboard layout.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub enum Key {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Space,
    Escape,
    Enter,
    Tab,
    Backspace,
    Delete,
    Home,
    End,
    ShiftLeft,
    ShiftRight,
    ControlLeft,
    ControlRight,
    AltLeft,
    AltRight,
    SuperLeft,
    SuperRight,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

/// A mouse button reported by the application's window.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    /// An additional button identified by its native button number.
    Other(u16),
}

use crate::presentation::PresentationFrame;
use crate::viewport::{PhysicalPoint, WindowMetrics};

/// One deterministic input action scheduled for headless execution.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ScriptAction {
    /// Press a physical key (ignored if unfocused, matching native behavior).
    KeyDown(Key),
    /// Release a physical key.
    KeyUp(Key),
    /// Press a mouse button (ignored if unfocused, matching native behavior).
    MouseDown(MouseButton),
    /// Release a mouse button.
    MouseUp(MouseButton),
    /// Move the cursor to logical client coordinates `(x, y)`.
    CursorMove(f64, f64),
    /// Move the cursor out of the client area, clearing `cursor_position`.
    CursorLeave,
    /// Lose window focus, releasing all held keys and mouse buttons.
    FocusLost,
    /// Regain window focus so subsequent presses are accepted.
    FocusGained,
}

/// Ordered timeline of deterministic input actions indexed by 0-based tick.
///
/// Actions scheduled for tick `t` are applied to [`InputState`] immediately
/// before the update callback executes for tick `t`, preserving insertion order
/// among actions scheduled on the same tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputScript {
    actions: Vec<(u64, ScriptAction)>,
}

impl InputScript {
    /// Creates an empty input script.
    pub fn new() -> Self {
        Self::default()
    }

    /// Schedules `action` before update tick `tick` (0-based).
    pub fn at(mut self, tick: u64, action: ScriptAction) -> Self {
        self.push(tick, action);
        self
    }

    /// Appends `action` to run before update tick `tick` (0-based).
    pub fn push(&mut self, tick: u64, action: ScriptAction) {
        self.actions.push((tick, action));
    }

    /// Schedules pressing `key` before `tick`.
    pub fn key_down(self, tick: u64, key: Key) -> Self {
        self.at(tick, ScriptAction::KeyDown(key))
    }

    /// Schedules releasing `key` before `tick`.
    pub fn key_up(self, tick: u64, key: Key) -> Self {
        self.at(tick, ScriptAction::KeyUp(key))
    }

    /// Schedules pressing `key` at `start_tick` and releasing it at `end_tick`.
    pub fn key_hold(self, start_tick: u64, end_tick: u64, key: Key) -> Self {
        self.key_down(start_tick, key).key_up(end_tick, key)
    }

    /// Schedules pressing `button` before `tick`.
    pub fn mouse_down(self, tick: u64, button: MouseButton) -> Self {
        self.at(tick, ScriptAction::MouseDown(button))
    }

    /// Schedules releasing `button` before `tick`.
    pub fn mouse_up(self, tick: u64, button: MouseButton) -> Self {
        self.at(tick, ScriptAction::MouseUp(button))
    }

    /// Schedules moving the cursor to logical coordinates `(x, y)` before `tick`.
    pub fn cursor_move(self, tick: u64, x: f64, y: f64) -> Self {
        self.at(tick, ScriptAction::CursorMove(x, y))
    }

    /// Schedules moving the cursor to logical coordinates `(x, y)` and clicking
    /// `button` (press followed by release) before `tick`.
    pub fn mouse_click(self, tick: u64, x: f64, y: f64, button: MouseButton) -> Self {
        self.cursor_move(tick, x, y)
            .mouse_down(tick, button)
            .mouse_up(tick, button)
    }

    /// Schedules the cursor leaving the client area before `tick`.
    pub fn cursor_leave(self, tick: u64) -> Self {
        self.at(tick, ScriptAction::CursorLeave)
    }

    /// Schedules focus loss before `tick`, releasing all held controls.
    pub fn focus_lost(self, tick: u64) -> Self {
        self.at(tick, ScriptAction::FocusLost)
    }

    /// Schedules regaining focus before `tick`.
    pub fn focus_gained(self, tick: u64) -> Self {
        self.at(tick, ScriptAction::FocusGained)
    }

    /// Returns the total number of scheduled actions.
    pub fn len(&self) -> usize {
        self.actions.len()
    }

    /// Returns whether no actions are scheduled.
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }

    /// Iterates over actions scheduled for `tick` in insertion order.
    pub fn actions_at(&self, tick: u64) -> impl Iterator<Item = ScriptAction> + '_ {
        self.actions
            .iter()
            .filter_map(move |&(scheduled, action)| (scheduled == tick).then_some(action))
    }
}

/// Keyboard and mouse state available during a game update.
///
/// Held input persists between updates. Press and release queries report
/// transitions since the previous update, or since startup for the first
/// update. Both queries can be true for the same key or button if it changed
/// state twice. Losing focus releases all held keys and buttons.
#[derive(Default)]
pub struct InputState {
    keys: DigitalInput<Key>,
    mouse_buttons: DigitalInput<MouseButton>,
    cursor_position: Option<(f64, f64)>,
    pointer: Option<PointerLocation>,
    focused: bool,
    focus_lost: bool,
    modifiers: Modifiers,
    capture: bool,
    text_enabled: bool,
    composing: bool,
    repeated: HashSet<Key>,
    batch: EventBatch,
    window: Option<crate::application::WindowState>,
}

impl InputState {
    /// Returns whether `key` is currently held.
    pub fn is_key_down(&self, key: Key) -> bool {
        self.keys.down.contains(&key)
    }

    /// Held physical keys. Iteration order is unspecified.
    pub fn held_keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.keys.down.iter().copied()
    }

    /// Returns whether `key` was pressed since the previous update.
    pub fn is_key_pressed(&self, key: Key) -> bool {
        self.keys.pressed.contains(&key)
    }

    /// Returns whether `key` was released since the previous update.
    pub fn is_key_released(&self, key: Key) -> bool {
        self.keys.released.contains(&key)
    }

    /// Whether the platform generated a repeat since the preceding update.
    pub fn is_key_repeated(&self, key: Key) -> bool {
        self.repeated.contains(&key)
    }

    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// Returns whether `button` is currently held.
    pub fn is_mouse_button_down(&self, button: MouseButton) -> bool {
        self.mouse_buttons.down.contains(&button)
    }

    /// Held mouse buttons. Iteration order is unspecified.
    pub fn held_mouse_buttons(&self) -> impl Iterator<Item = MouseButton> + '_ {
        self.mouse_buttons.down.iter().copied()
    }

    /// Returns whether `button` was pressed since the previous update.
    pub fn is_mouse_button_pressed(&self, button: MouseButton) -> bool {
        self.mouse_buttons.pressed.contains(&button)
    }

    /// Returns whether `button` was released since the previous update.
    pub fn is_mouse_button_released(&self, button: MouseButton) -> bool {
        self.mouse_buttons.released.contains(&button)
    }

    /// Returns the cursor's `(x, y)` in logical pixels relative to the top left
    /// of the window's client area. X increases rightward and Y downward.
    /// Returns `None` before a valid position is known or outside the window.
    pub fn cursor_position(&self) -> Option<(f64, f64)> {
        self.cursor_position
    }

    /// Most recent pointer motion, including an outside client position during capture.
    pub fn pointer(&self) -> Option<PointerLocation> {
        self.pointer
    }

    pub fn has_pointer_capture(&self) -> bool {
        self.capture
    }

    pub fn text_input_enabled(&self) -> bool {
        self.text_enabled
    }

    pub fn is_composing_text(&self) -> bool {
        self.composing
    }

    /// Ordered interaction transitions, consumed by the application update.
    /// The runner clears the batch after that callback, independent of physics
    /// scheduling or redraws. Adjacent pointer motions may be coalesced.
    pub fn events(&self) -> &[InputEvent] {
        &self.batch.events
    }

    pub fn diagnostics(&self) -> InputDiagnostics {
        InputDiagnostics {
            reserved_events: self.batch.events.capacity(),
            ..self.batch.stats
        }
    }

    /// Latest native window metrics and visibility observed by the runner.
    pub fn window_state(&self) -> Option<crate::application::WindowState> {
        self.window
    }

    /// Whether the window currently accepts focused input.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether focus was lost since the previous update, even if it returned.
    pub fn focus_lost(&self) -> bool {
        self.focus_lost
    }

    pub(crate) fn set_focused(&mut self, focused: bool) {
        if focused == self.focused {
            return;
        }
        self.focused = focused;
        self.record(InputEvent::FocusChanged(focused));
        if !focused {
            self.focus_lost = true;
            self.set_modifiers(Modifiers::default());
            for key in self.keys.release_all() {
                self.record(InputEvent::Key {
                    key,
                    transition: KeyTransition::Released,
                    modifiers: self.modifiers,
                    origin: InputOrigin::FocusLost,
                });
            }
            self.release_buttons(InputOrigin::FocusLost);
            self.set_capture(CaptureChange::Lost);
            self.cancel_composition();
            self.invalidate_pointer();
        }
    }

    #[cfg(test)]
    fn set_key(&mut self, key: Key, down: bool) {
        self.key_event(key, down, false);
    }

    pub(crate) fn key_event(&mut self, key: Key, down: bool, repeat: bool) {
        let transition = if repeat && down {
            if !self.focused || !self.is_key_down(key) {
                return;
            }
            self.repeated.insert(key);
            KeyTransition::Repeated
        } else if (self.focused || !down) && self.keys.set_down(key, down) {
            if down {
                KeyTransition::Pressed
            } else {
                KeyTransition::Released
            }
        } else {
            return;
        };
        self.record(InputEvent::Key {
            key,
            transition,
            modifiers: self.modifiers,
            origin: InputOrigin::Native,
        });
    }

    pub(crate) fn set_modifiers(&mut self, modifiers: Modifiers) {
        if self.modifiers != modifiers {
            self.modifiers = modifiers;
            self.record(InputEvent::ModifiersChanged(modifiers));
        }
    }

    pub(crate) fn set_mouse_button(&mut self, button: MouseButton, down: bool) -> bool {
        if !(self.focused || !down) || !self.mouse_buttons.set_down(button, down) {
            return false;
        }
        self.button(button, down, InputOrigin::Native);
        true
    }

    #[cfg(test)]
    pub(crate) fn set_cursor_position(&mut self, position: Option<(f64, f64)>) {
        self.cursor_position = position;
    }

    pub(crate) fn motion(&mut self, position: Option<PointerLocation>) {
        self.pointer = position;
        self.cursor_position = position
            .filter(|p| p.in_client)
            .map(|p| (p.logical.0[0], p.logical.0[1]));
        if let Some(position) = position {
            self.record(InputEvent::PointerMoved(position));
        }
    }

    pub(crate) fn invalidate_pointer(&mut self) {
        self.pointer = None;
        self.cursor_position = None;
    }

    pub(crate) fn set_capture(&mut self, change: CaptureChange) {
        let captured = change == CaptureChange::Acquired;
        if self.capture != captured {
            self.capture = captured;
            if change == CaptureChange::Lost {
                self.release_buttons(InputOrigin::CaptureLost);
                self.invalidate_pointer();
            }
            self.record(InputEvent::CaptureChanged(change));
        }
    }

    pub(crate) fn any_button_down(&self) -> bool {
        !self.mouse_buttons.down.is_empty()
    }

    pub(crate) fn cancel_pointer(&mut self) {
        self.release_buttons(InputOrigin::Cancelled);
        self.set_capture(CaptureChange::Released);
        self.invalidate_pointer();
    }

    fn release_buttons(&mut self, origin: InputOrigin) {
        for button in self.mouse_buttons.release_all() {
            self.button(button, false, origin);
        }
    }

    fn button(&mut self, button: MouseButton, pressed: bool, origin: InputOrigin) {
        self.record(InputEvent::Button {
            button,
            pressed,
            position: self.pointer,
            modifiers: self.modifiers,
            origin,
        });
    }

    pub(crate) fn set_text_enabled(&mut self, enabled: bool) {
        self.text_enabled = enabled;
        if !enabled {
            self.cancel_composition();
        }
    }

    pub(crate) fn key_text(&mut self, text: &str) {
        // Winit's Windows KeyEvent::text can include the key's printable
        // counterpart under Control. Preserve AltGr while reserving Ctrl and
        // Super shortcuts for the application's editing actions.
        if !(self.composing
            || self.modifiers.super_key
            || (self.modifiers.control && !self.modifiers.alt))
        {
            self.committed_text(text);
        }
    }

    pub(crate) fn committed_text(&mut self, text: &str) {
        if !self.focused || !self.text_enabled || text.is_empty() {
            return;
        }
        let valid = |c: &char| !c.is_control();
        let used = text.chars().filter(valid).map(char::len_utf8).sum();
        if used == 0 {
            return;
        }
        if let Some(mut owned) = self.text_buffer(used) {
            owned.extend(text.chars().filter(valid));
            self.record(InputEvent::TextCommitted(owned));
        }
    }

    pub(crate) fn preedit(&mut self, text: &str, selection: Option<(usize, usize)>) {
        if !self.focused || !self.text_enabled {
            return;
        }
        self.composing = !text.is_empty();
        if let Some(mut owned) = self.text_buffer(text.len()) {
            owned.push_str(text);
            self.record(InputEvent::TextComposition {
                text: owned,
                selection: selection
                    .filter(|&(a, b)| text.is_char_boundary(a) && text.is_char_boundary(b)),
            });
        }
    }

    pub(crate) fn cancel_composition(&mut self) {
        if std::mem::take(&mut self.composing) {
            self.record(InputEvent::TextComposition {
                text: String::new(),
                selection: None,
            });
        }
    }

    fn text_buffer(&mut self, len: usize) -> Option<String> {
        let mut text = String::new();
        if len > self.batch.text_budget() || text.try_reserve_exact(len).is_err() {
            self.batch.drop_text();
            return None;
        }
        Some(text)
    }

    pub(crate) fn record(&mut self, event: InputEvent) {
        self.batch.push(event);
    }

    pub(crate) fn observe_window(&mut self, state: crate::application::WindowState) {
        self.window = Some(state);
    }

    pub(crate) fn diagnostics_mut(&mut self) -> &mut InputDiagnostics {
        &mut self.batch.stats
    }

    pub(crate) fn apply_script_action(
        &mut self,
        action: ScriptAction,
        metrics: Option<WindowMetrics>,
        presentation: Option<&mut PresentationFrame>,
    ) {
        match action {
            ScriptAction::KeyDown(key) => self.key_event(key, true, false),
            ScriptAction::KeyUp(key) => self.key_event(key, false, false),
            ScriptAction::MouseDown(button) => {
                if self.set_mouse_button(button, true)
                    && let Some(frame) = presentation
                {
                    frame.record_pointer_button(button, true);
                }
            }
            ScriptAction::MouseUp(button) => {
                if self.set_mouse_button(button, false)
                    && let Some(frame) = presentation
                {
                    frame.record_pointer_button(button, false);
                }
            }
            ScriptAction::CursorMove(x, y) => {
                let point = PhysicalPoint([x, y]);
                let location =
                    metrics.and_then(|metrics| PointerLocation::from_physical(point, metrics));
                self.motion(location);
                if let Some(frame) = presentation {
                    frame.observe_pointer(point, self.is_focused());
                }
            }
            ScriptAction::CursorLeave => {
                self.invalidate_pointer();
                self.record(InputEvent::PointerLeft);
                if let Some(frame) = presentation {
                    frame.invalidate_pointer();
                }
            }
            ScriptAction::FocusLost => {
                if self.is_focused()
                    && let Some(frame) = presentation
                {
                    frame.invalidate_pointer();
                }
                self.set_focused(false);
            }
            ScriptAction::FocusGained => {
                self.set_focused(true);
            }
        }
    }

    pub(crate) fn finish_update(&mut self) {
        self.focus_lost = false;
        self.repeated.clear();
        self.keys.clear_transitions();
        self.mouse_buttons.clear_transitions();
        self.batch.finish();
    }
}

struct DigitalInput<T> {
    down: HashSet<T>,
    pressed: HashSet<T>,
    released: HashSet<T>,
}

impl<T> Default for DigitalInput<T> {
    fn default() -> Self {
        Self {
            down: HashSet::new(),
            pressed: HashSet::new(),
            released: HashSet::new(),
        }
    }
}

impl<T: Copy + Eq + Ord + Hash> DigitalInput<T> {
    fn set_down(&mut self, control: T, down: bool) -> bool {
        if down {
            if self.down.insert(control) {
                self.pressed.insert(control);
                return true;
            }
        } else if self.down.remove(&control) {
            self.released.insert(control);
            return true;
        }
        false
    }

    fn release_all(&mut self) -> Vec<T> {
        let mut released: Vec<_> = self.down.drain().collect();
        released.sort_unstable();
        self.released.extend(&released);
        released
    }

    fn clear_transitions(&mut self) {
        self.pressed.clear();
        self.released.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::time::Duration;

    use super::*;
    use crate::physics::runtime::FixedStepScheduler;
    use crate::viewport::{PhysicalPoint, WindowMetrics};

    fn focused_input() -> InputState {
        let mut input = InputState::default();
        input.set_focused(true);
        input
    }

    #[test]
    fn focus_loss_edge_survives_quick_refocus_until_update_consumes_it() {
        let mut input = focused_input();
        assert!(input.is_focused());
        input.set_focused(false);
        input.set_focused(true);
        assert!(input.is_focused() && input.focus_lost());
        input.finish_update();
        assert!(!input.focus_lost());
    }

    #[test]
    fn initial_input_is_empty() {
        let input = InputState::default();

        assert!(!input.is_key_down(Key::A));
        assert!(!input.is_key_pressed(Key::A));
        assert!(!input.is_key_released(Key::A));
        assert!(!input.is_mouse_button_down(MouseButton::Left));
        assert!(!input.is_mouse_button_pressed(MouseButton::Left));
        assert!(!input.is_mouse_button_released(MouseButton::Left));
        assert_eq!(input.cursor_position(), None);
    }

    #[test]
    fn key_transitions_clear_after_updates_and_held_state_persists() {
        let mut input = focused_input();

        input.set_key(Key::A, true);
        assert!(input.is_key_down(Key::A));
        assert!(input.is_key_pressed(Key::A));
        assert!(!input.is_key_released(Key::A));

        input.finish_update();
        assert!(input.is_key_down(Key::A));
        assert!(!input.is_key_pressed(Key::A));

        input.set_key(Key::A, false);
        assert!(!input.is_key_down(Key::A));
        assert!(input.is_key_released(Key::A));

        input.finish_update();
        assert!(!input.is_key_down(Key::A));
        assert!(!input.is_key_released(Key::A));
    }

    #[test]
    fn duplicate_key_events_do_not_create_new_transitions() {
        let mut input = focused_input();

        input.set_key(Key::A, true);
        input.set_key(Key::A, true);
        assert!(input.is_key_pressed(Key::A));
        input.finish_update();

        input.set_key(Key::A, true);
        assert!(input.is_key_down(Key::A));
        assert!(!input.is_key_pressed(Key::A));

        input.set_key(Key::A, false);
        input.finish_update();
        input.set_key(Key::A, false);
        assert!(!input.is_key_released(Key::A));
    }

    #[test]
    fn a_key_tap_between_updates_preserves_both_transitions() {
        let mut input = focused_input();

        input.set_key(Key::Space, true);
        input.set_key(Key::Space, false);
        assert!(!input.is_key_down(Key::Space));
        assert!(input.is_key_pressed(Key::Space));
        assert!(input.is_key_released(Key::Space));

        input.finish_update();
        assert!(!input.is_key_pressed(Key::Space));
        assert!(!input.is_key_released(Key::Space));
    }

    #[test]
    fn simultaneous_keys_are_tracked_independently() {
        let mut input = focused_input();

        input.set_key(Key::W, true);
        input.set_key(Key::ShiftLeft, true);
        assert!(input.is_key_down(Key::W));
        assert!(input.is_key_down(Key::ShiftLeft));
        assert!(input.is_key_pressed(Key::W));
        assert!(input.is_key_pressed(Key::ShiftLeft));

        input.set_key(Key::W, false);
        assert!(!input.is_key_down(Key::W));
        assert!(input.is_key_released(Key::W));
        assert!(input.is_key_down(Key::ShiftLeft));
        assert!(!input.is_key_released(Key::ShiftLeft));
    }

    #[test]
    fn mouse_buttons_hold_across_updates_and_preserve_quick_taps() {
        let mut input = focused_input();

        input.set_mouse_button(MouseButton::Left, true);
        input.set_mouse_button(MouseButton::Right, true);
        input.set_mouse_button(MouseButton::Right, false);
        assert!(input.is_mouse_button_down(MouseButton::Left));
        assert!(input.is_mouse_button_pressed(MouseButton::Left));
        assert!(!input.is_mouse_button_down(MouseButton::Right));
        assert!(input.is_mouse_button_pressed(MouseButton::Right));
        assert!(input.is_mouse_button_released(MouseButton::Right));

        input.finish_update();
        assert!(input.is_mouse_button_down(MouseButton::Left));
        assert!(!input.is_mouse_button_pressed(MouseButton::Left));
        assert!(!input.is_mouse_button_pressed(MouseButton::Right));
        assert!(!input.is_mouse_button_released(MouseButton::Right));

        input.set_mouse_button(MouseButton::Left, false);
        assert!(!input.is_mouse_button_down(MouseButton::Left));
        assert!(input.is_mouse_button_released(MouseButton::Left));
    }

    #[test]
    fn cursor_position_persists_until_changed_or_unavailable() {
        let mut input = focused_input();

        input.set_cursor_position(Some((12.5, 27.25)));
        input.finish_update();
        assert_eq!(input.cursor_position(), Some((12.5, 27.25)));

        input.set_cursor_position(Some((0.0, 39.5)));
        assert_eq!(input.cursor_position(), Some((0.0, 39.5)));

        input.set_cursor_position(None);
        assert_eq!(input.cursor_position(), None);
    }

    #[test]
    fn focus_loss_releases_held_input_and_preserves_pending_transitions() {
        let mut input = focused_input();
        input.set_key(Key::W, true);
        input.set_mouse_button(MouseButton::Left, true);
        input.finish_update();
        input.set_key(Key::Space, true);
        input.set_mouse_button(MouseButton::Right, true);

        input.set_focused(false);
        assert!(!input.is_key_down(Key::W));
        assert!(!input.is_key_down(Key::Space));
        assert!(input.is_key_released(Key::W));
        assert!(input.is_key_pressed(Key::Space));
        assert!(input.is_key_released(Key::Space));
        assert!(!input.is_mouse_button_down(MouseButton::Left));
        assert!(!input.is_mouse_button_down(MouseButton::Right));
        assert!(input.is_mouse_button_released(MouseButton::Left));
        assert!(input.is_mouse_button_pressed(MouseButton::Right));
        assert!(input.is_mouse_button_released(MouseButton::Right));

        input.finish_update();
        input.set_focused(false);
        input.set_key(Key::W, false);
        input.set_mouse_button(MouseButton::Left, false);
        assert!(!input.is_key_released(Key::W));
        assert!(!input.is_mouse_button_released(MouseButton::Left));
    }

    #[test]
    fn presses_are_ignored_while_unfocused_and_resume_when_focused() {
        let mut input = InputState::default();

        input.set_key(Key::A, true);
        input.set_mouse_button(MouseButton::Left, true);
        assert!(!input.is_key_down(Key::A));
        assert!(!input.is_key_pressed(Key::A));
        assert!(!input.is_mouse_button_down(MouseButton::Left));
        assert!(!input.is_mouse_button_pressed(MouseButton::Left));

        input.set_focused(true);
        assert!(!input.is_key_down(Key::A));
        assert!(!input.is_mouse_button_down(MouseButton::Left));

        input.set_key(Key::A, true);
        input.set_mouse_button(MouseButton::Left, true);
        assert!(input.is_key_pressed(Key::A));
        assert!(input.is_mouse_button_pressed(MouseButton::Left));
    }

    #[test]
    fn ordered_repeats_and_modifier_changes_preserve_only_one_press() {
        let mut input = focused_input();
        input.finish_update();
        input.set_modifiers(Modifiers {
            shift: true,
            control: true,
            ..Default::default()
        });
        input.key_event(Key::A, true, false);
        input.key_event(Key::A, true, true);
        input.key_event(Key::A, true, true);
        input.key_event(Key::A, false, false);
        input.key_event(Key::B, true, true);
        let transitions: Vec<_> = input
            .events()
            .iter()
            .filter_map(|event| match event {
                InputEvent::Key {
                    transition,
                    modifiers,
                    ..
                } => {
                    assert!(modifiers.shift && modifiers.control);
                    Some(*transition)
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            transitions,
            [
                KeyTransition::Pressed,
                KeyTransition::Repeated,
                KeyTransition::Repeated,
                KeyTransition::Released
            ]
        );
        assert!(input.is_key_pressed(Key::A) && input.is_key_repeated(Key::A));
        assert!(!input.is_key_pressed(Key::B));
        input.finish_update();
        assert!(input.modifiers().shift);
        assert!(!input.is_key_repeated(Key::A));
    }

    #[test]
    fn captured_motion_stays_signed_and_loss_releases_multiple_buttons() {
        let mut input = focused_input();
        let metrics = WindowMetrics::new([1200, 900], 1.5).unwrap();
        let inside = PointerLocation::from_physical(PhysicalPoint([150., 75.]), metrics).unwrap();
        input.motion(Some(inside));
        input.set_mouse_button(MouseButton::Left, true);
        input.set_mouse_button(MouseButton::Right, true);
        input.set_capture(CaptureChange::Acquired);
        let outside = PointerLocation::from_physical(PhysicalPoint([-15., 930.]), metrics).unwrap();
        input.motion(Some(outside));
        assert_eq!(input.pointer().unwrap().logical.0, [-10., 620.]);
        assert!(input.cursor_position().is_none());
        input.set_capture(CaptureChange::Lost);
        assert!(!input.has_pointer_capture());
        assert!(input.pointer().is_none());
        assert!(input.is_mouse_button_released(MouseButton::Left));
        assert!(input.is_mouse_button_released(MouseButton::Right));
        assert!(input.events().iter().any(|event| matches!(event,
            InputEvent::Button { pressed: false, origin: InputOrigin::CaptureLost,
             position: Some(location), .. } if *location == outside)));
    }

    #[test]
    fn unicode_commits_filter_editing_keys_and_clear_preedit_on_focus_loss() {
        let mut input = focused_input();
        input.set_text_enabled(true);
        input.finish_update();
        input.key_text("æØå😀\u{8}\r\t");
        input.preedit("aø", Some((1, 2)));
        input.key_text("ignored during preedit");
        input.preedit("", None);
        input.committed_text("日本語𐐷");
        input.preedit("é", Some((0, 3)));
        input.set_focused(false);
        input.committed_text("ignored without focus");
        assert!(!input.is_composing_text());
        let events = input.events();
        assert!(matches!(&events[0], InputEvent::TextCommitted(text) if text == "æØå😀"));
        assert!(matches!(
            &events[1],
            InputEvent::TextComposition {
                selection: None,
                ..
            }
        ));
        assert!(matches!(&events[3], InputEvent::TextCommitted(text) if text == "日本語𐐷"));
        assert!(matches!(
            &events[4],
            InputEvent::TextComposition {
                selection: Some((0, 3)),
                ..
            }
        ));
        assert!(matches!(events[5], InputEvent::FocusChanged(false)));
        assert!(matches!(&events[6], InputEvent::TextComposition { text, .. } if text.is_empty()));
        assert_eq!(events.len(), 7);
    }

    #[test]
    fn control_shortcuts_do_not_insert_their_printable_counterparts() {
        let mut input = focused_input();
        input.set_text_enabled(true);
        input.set_modifiers(Modifiers {
            control: true,
            ..Default::default()
        });
        input.key_text("v");
        input.set_modifiers(Modifiers {
            control: true,
            alt: true,
            ..Default::default()
        });
        input.key_text("@");
        let text: Vec<_> = input
            .events()
            .iter()
            .filter_map(|event| {
                if let InputEvent::TextCommitted(text) = event {
                    Some(text.as_str())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(text, ["@"]);
    }

    #[test]
    fn overflow_exposes_loss_without_leaving_stuck_controls_or_partial_text() {
        let mut input = focused_input();
        input.set_text_enabled(true);
        input.set_key(Key::W, true);
        input.committed_text(&"ø".repeat(20_000));
        assert_eq!(input.diagnostics().dropped_text, 1);
        assert_eq!(input.diagnostics().retained_text_bytes, 0);
        for _ in 0..512 {
            input.key_event(Key::W, true, true);
        }
        assert!(input.diagnostics().dropped_events > 0);
        input.set_focused(false);
        assert!(input.focus_lost() && input.is_key_released(Key::W));
        assert!(
            input
                .events()
                .iter()
                .any(|event| matches!(event, InputEvent::FocusChanged(false)))
        );
        for _ in 0..512 {
            input.set_focused(!input.is_focused());
        }
        assert_eq!(input.events().len(), events::EVENT_LIMIT);
        assert!(input.diagnostics().dropped_lifecycle > 0);
        let capacity = input.diagnostics().reserved_events;
        input.finish_update();
        assert!(input.events().is_empty());
        assert!(!input.is_key_down(Key::W));
        assert_eq!(input.diagnostics().reserved_events, capacity);
    }

    #[test]
    fn pointer_coalescing_preserves_order_around_wheel_events() {
        let mut input = focused_input();
        input.finish_update();
        let metrics = WindowMetrics::new([200, 160], 2.0).unwrap();
        let at = |x| PointerLocation::from_physical(PhysicalPoint([x, 10.]), metrics);
        input.motion(at(1.));
        input.motion(at(2.));
        for delta in [
            WheelDelta::Lines([0.25, -0.5]),
            WheelDelta::Pixels([-4., 0.]),
        ] {
            input.record(InputEvent::Wheel(WheelEvent {
                delta,
                position: at(2.).map(WheelPosition::LastMotion),
                modifiers: Modifiers::default(),
                phase: ScrollPhase::Moved,
            }));
        }
        input.motion(at(3.));
        assert_eq!(input.events().len(), 4);
        assert_eq!(input.diagnostics().coalesced_moves, 1);
        assert!(matches!(input.events()[0], InputEvent::PointerMoved(p) if Some(p)==at(2.)));
        assert!(matches!(
            input.events()[1],
            InputEvent::Wheel(WheelEvent {
                delta: WheelDelta::Lines([0.25, -0.5]),
                ..
            })
        ));
        assert!(matches!(
            input.events()[2],
            InputEvent::Wheel(WheelEvent {
                delta: WheelDelta::Pixels([-4., 0.]),
                ..
            })
        ));
        assert!(matches!(input.events()[3], InputEvent::PointerMoved(p) if Some(p)==at(3.)));
    }

    #[test]
    fn one_update_batch_can_feed_zero_or_many_fixed_ticks_without_redelivery() {
        let mut input = focused_input();
        let mut scheduler = FixedStepScheduler::new(60, 8).unwrap();
        let mut pending = VecDeque::new();
        let mut committed = Vec::new();
        for (elapsed, y) in [(1, 0.25), (48, 0.5), (0, 0.)] {
            if y != 0. {
                input.record(InputEvent::Wheel(WheelEvent {
                    delta: WheelDelta::Lines([0., y]),
                    position: None,
                    modifiers: Modifiers::default(),
                    phase: ScrollPhase::Moved,
                }));
            }
            for event in input.events() {
                if let InputEvent::Wheel(wheel) = event {
                    pending.push_back(wheel.delta);
                }
            }
            scheduler
                .execute(Duration::from_millis(elapsed), false, || {
                    committed.push(pending.drain(..).collect::<Vec<_>>());
                    Ok::<(), ()>(())
                })
                .unwrap();
            input.finish_update();
        }
        assert_eq!(
            committed,
            [
                vec![WheelDelta::Lines([0., 0.25]), WheelDelta::Lines([0., 0.5])],
                vec![]
            ]
        );
        scheduler.set_paused(true);
        assert_eq!(
            scheduler
                .execute(Duration::from_secs(2), false, || Ok::<(), ()>(()))
                .unwrap()
                .0
                .completed,
            0
        );
        assert_eq!(
            scheduler
                .execute(Duration::ZERO, true, || Ok::<(), ()>(()))
                .unwrap()
                .0
                .completed,
            1
        );
    }

    #[test]
    fn input_script_reproduces_native_press_hold_release_cursor_and_focus_loss_semantics() {
        let script = InputScript::new()
            .cursor_move(0, 120.5, 80.25)
            .key_hold(0, 2, Key::D)
            .mouse_down(1, MouseButton::Left)
            .cursor_leave(2)
            .key_down(3, Key::W)
            .focus_lost(4)
            .key_down(4, Key::Space) // ignored while unfocused
            .focus_gained(5)
            .key_down(5, Key::Space);
        assert_eq!(script.len(), 10);
        assert!(!script.is_empty());

        let metrics = Some(WindowMetrics::new([640, 360], 1.0).unwrap());
        let mut input = focused_input();
        input.finish_update();

        // Tick 0: cursor moved + D pressed & held.
        for action in script.actions_at(0) {
            input.apply_script_action(action, metrics, None);
        }
        assert_eq!(input.cursor_position(), Some((120.5, 80.25)));
        assert!(input.is_key_pressed(Key::D) && input.is_key_down(Key::D));
        input.finish_update();

        // Tick 1: D still held (not pressed again), Left mouse pressed.
        for action in script.actions_at(1) {
            input.apply_script_action(action, metrics, None);
        }
        assert!(input.is_key_down(Key::D) && !input.is_key_pressed(Key::D));
        assert!(input.is_mouse_button_pressed(MouseButton::Left));
        assert!(input.is_mouse_button_down(MouseButton::Left));
        input.finish_update();

        // Tick 2: D released, cursor leaves client area.
        for action in script.actions_at(2) {
            input.apply_script_action(action, metrics, None);
        }
        assert!(!input.is_key_down(Key::D) && input.is_key_released(Key::D));
        assert_eq!(input.cursor_position(), None);
        input.finish_update();

        // Tick 3: W pressed & held alongside Left mouse button.
        for action in script.actions_at(3) {
            input.apply_script_action(action, metrics, None);
        }
        assert!(input.is_key_down(Key::W) && input.is_mouse_button_down(MouseButton::Left));
        input.finish_update();

        // Tick 4: focus lost releases W and Left mouse; Space press while unfocused is ignored.
        for action in script.actions_at(4) {
            input.apply_script_action(action, metrics, None);
        }
        assert!(!input.is_focused() && input.focus_lost());
        assert!(!input.is_key_down(Key::W) && input.is_key_released(Key::W));
        assert!(
            !input.is_mouse_button_down(MouseButton::Left)
                && input.is_mouse_button_released(MouseButton::Left)
        );
        assert!(!input.is_key_down(Key::Space) && !input.is_key_pressed(Key::Space));
        input.finish_update();

        // Tick 5: focus regained, Space press is now accepted.
        for action in script.actions_at(5) {
            input.apply_script_action(action, metrics, None);
        }
        assert!(input.is_focused() && !input.focus_lost());
        assert!(input.is_key_down(Key::Space) && input.is_key_pressed(Key::Space));
    }
}
