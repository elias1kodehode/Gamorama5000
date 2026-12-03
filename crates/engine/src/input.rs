use std::collections::HashSet;
use std::hash::Hash;

/// A supported physical keyboard key. Letter and digit names refer to their
/// positions on a standard US keyboard layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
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
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    /// An additional button identified by its native button number.
    Other(u16),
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
    focused: bool,
    focus_lost: bool,
}

impl InputState {
    /// Returns whether `key` is currently held.
    pub fn is_key_down(&self, key: Key) -> bool {
        self.keys.down.contains(&key)
    }

    /// Returns whether `key` was pressed since the previous update.
    pub fn is_key_pressed(&self, key: Key) -> bool {
        self.keys.pressed.contains(&key)
    }

    /// Returns whether `key` was released since the previous update.
    pub fn is_key_released(&self, key: Key) -> bool {
        self.keys.released.contains(&key)
    }

    /// Returns whether `button` is currently held.
    pub fn is_mouse_button_down(&self, button: MouseButton) -> bool {
        self.mouse_buttons.down.contains(&button)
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

    /// Whether the window currently accepts focused input.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether focus was lost since the previous update, even if it returned.
    pub fn focus_lost(&self) -> bool {
        self.focus_lost
    }

    pub(crate) fn set_focused(&mut self, focused: bool) {
        self.focus_lost |= self.focused && !focused;
        self.focused = focused;
        if !focused {
            self.keys.release_all();
            self.mouse_buttons.release_all();
        }
    }

    pub(crate) fn set_key(&mut self, key: Key, down: bool) {
        if self.focused || !down {
            self.keys.set_down(key, down);
        }
    }

    pub(crate) fn set_mouse_button(&mut self, button: MouseButton, down: bool) -> bool {
        (self.focused || !down) && self.mouse_buttons.set_down(button, down)
    }

    pub(crate) fn set_cursor_position(&mut self, position: Option<(f64, f64)>) {
        self.cursor_position = position;
    }

    pub(crate) fn finish_update(&mut self) {
        self.focus_lost = false;
        self.keys.clear_transitions();
        self.mouse_buttons.clear_transitions();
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

impl<T: Copy + Eq + Hash> DigitalInput<T> {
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

    fn release_all(&mut self) {
        self.released.extend(self.down.drain());
    }

    fn clear_transitions(&mut self) {
        self.pressed.clear();
        self.released.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{InputState, Key, MouseButton};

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
}
