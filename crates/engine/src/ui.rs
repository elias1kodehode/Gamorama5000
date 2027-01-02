//! Application-owned controls and drawing for native configured presentation.

pub mod components;
pub mod controls;
pub mod edit;
pub mod gcss;
mod geometry;
mod paint;
pub mod presets;
mod rounded;
pub mod screen;
#[cfg(test)]
mod studio_tests;
pub mod tree;
pub mod view;

/// Immediate-style overlay HUD and menu widgets (re-exported from [`crate::overlay_ui`]).
pub mod overlay {
    pub use crate::overlay_ui::{ButtonResponse, OverlayButtonStyle, OverlayTheme, OverlayUi};
}

pub use crate::overlay_ui::{
    ButtonResponse as OverlayButtonResponse, OverlayButtonStyle, OverlayTheme, OverlayUi,
};
pub use geometry::{UiRect, UiScale};
pub use paint::{ButtonAppearance, ButtonStyle, PanelStyle, UiDrawError, UiPainter};
pub use presets::{DARK_THEME_GCSS, dark_theme_stylesheet};
pub use rounded::clipped_triangle;
pub use screen::{UiBuilder, UiFrameReport, UiScreen};

use crate::presentation::{PointerButtonEvent, PresentationFrame};
use crate::viewport::{LogicalPoint, PresentationIdentity};
use crate::{InputState, MouseButton};

pub const MAX_REGIONS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonState {
    Normal,
    Hovered,
    Pressed,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonResponse {
    pub rect: UiRect,
    pub state: ButtonState,
    /// Number of complete eligible clicks resolved this update.
    pub activations: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationError {
    DuplicateButton,
    Capacity,
}

impl std::fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::DuplicateButton => "duplicate UI button identity",
            Self::Capacity => "UI update exceeds 128 interactive regions",
        })
    }
}

impl std::error::Error for RegistrationError {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Region {
    rect: UiRect,
    kind: RegionKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RegionKind {
    Button(ButtonId, bool),
    Blocker,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Primary {
    #[default]
    None,
    World,
    Blocked,
    Button(usize),
}

/// Retain one state per configured native window. The state owns capture
/// and two bounded region lists. Screen identity and resulting actions
/// belong to the application.
#[derive(Default)]
pub struct UiState {
    current: Vec<Region>,
    previous: Vec<Region>,
    last_update: Option<u64>,
    screen: Option<(u64, bool)>,
    presented: Option<PresentationIdentity>,
    stable_after: u64,
    primary: Primary,
    world_other: Vec<MouseButton>,
}

impl UiState {
    /// Register a fresh ordered scene. Change the caller-supplied screen ID
    /// when the interaction context changes. Modal routing blocks all world events.
    pub fn begin(&mut self, screen: u64, modal: bool) -> UiRegistration<'_> {
        self.current.clear();
        UiRegistration {
            state: self,
            screen,
            modal,
            failed: false,
        }
    }

    /// Cancel capture and invalidate the current layout, retaining the update
    /// stamp and any primary release that still needs to be consumed.
    pub fn reset(&mut self) {
        self.screen = None;
        self.cancel();
    }

    fn cancel(&mut self) {
        if self.primary != Primary::None {
            self.primary = Primary::Blocked;
        }
        self.world_other.clear();
    }
}

/// Register interactive regions back to front in visual order, then resolve
/// once. A registration error suppresses all pointer actions for this update.
pub struct UiRegistration<'a> {
    state: &'a mut UiState,
    screen: u64,
    modal: bool,
    failed: bool,
}

impl<'a> UiRegistration<'a> {
    pub fn button(
        &mut self,
        id: ButtonId,
        rect: UiRect,
        enabled: bool,
    ) -> Result<(), RegistrationError> {
        if self
            .state
            .current
            .iter()
            .any(|region| matches!(region.kind, RegionKind::Button(existing,_) if existing == id))
        {
            self.failed = true;
            return Err(RegistrationError::DuplicateButton);
        }
        self.register(Region {
            rect,
            kind: RegionKind::Button(id, enabled),
        })
    }

    /// A visual panel blocks only if its rectangle is explicitly registered.
    pub fn block(&mut self, rect: UiRect) -> Result<(), RegistrationError> {
        self.register(Region {
            rect,
            kind: RegionKind::Blocker,
        })
    }

    fn register(&mut self, region: Region) -> Result<(), RegistrationError> {
        if self.state.current.len() == MAX_REGIONS {
            self.failed = true;
            return Err(RegistrationError::Capacity);
        }
        self.state.current.push(region);
        Ok(())
    }

    pub fn resolve(self, frame: &PresentationFrame, input: &InputState) -> ResolvedUi<'a> {
        self.resolve_update(Update {
            id: frame.update_id(),
            presentation: frame.last_presented().map(|p| p.identity),
            events: frame.pointer_button_events(),
            cursor: frame.pointer(),
            usable: input.is_focused()
                && !input.focus_lost()
                && frame.dropped_pointer_button_events() == 0,
            held: input.is_mouse_button_down(MouseButton::Left),
        })
    }

    fn resolve_update(self, update: Update<'_>) -> ResolvedUi<'a> {
        let state = self.state;
        let mut result = ResolvedUi {
            regions: &[],
            activations: [0; MAX_REGIONS],
            world: 0,
            events: update.events.len(),
            hover: None,
            pressed: None,
        };
        if state.last_update == Some(update.id) {
            result.regions = &state.previous;
            return result;
        }
        let consecutive = state
            .last_update
            .is_some_and(|last| last.checked_add(1) == Some(update.id));
        let changed = !consecutive
            || state.screen != Some((self.screen, self.modal))
            || state.previous != state.current
            || update.presentation.map(|p| p.metrics_generation)
                != state.presented.map(|p| p.metrics_generation);
        state.last_update = Some(update.id);
        state.presented = update.presentation;
        state.screen = (!self.failed).then_some((self.screen, self.modal));
        std::mem::swap(&mut state.previous, &mut state.current);
        if changed || self.failed {
            state.cancel();
            state.stable_after = update.presentation.map_or(0, |p| p.frame_id.0);
        }
        let valid = update.events.len() <= u64::BITS as usize
            && update.usable
            && !self.failed
            && update.presentation.is_some_and(|p| {
                p.frame_id.0 > state.stable_after
                    && update.events.iter().all(|event| {
                        event.metrics_generation == p.metrics_generation
                            && event
                                .position()
                                .is_some_and(|pos| pos.metrics_generation() == p.metrics_generation)
                            && event.presentation().is_some_and(|shown| {
                                let id = shown.identity;
                                id.metrics_generation == p.metrics_generation
                                    && id.frame_id.0 > state.stable_after
                                    && id.frame_id.0 <= p.frame_id.0
                            })
                    })
            });
        if valid {
            for (index, event) in update.events.iter().enumerate() {
                let point = event.position().expect("validated pointer event").logical();
                if state.route(event, point, self.modal, &mut result.activations) {
                    result.world |= 1 << index;
                }
            }
            let point = update
                .cursor
                .filter(|pos| {
                    update
                        .presentation
                        .is_some_and(|p| p.metrics_generation == pos.metrics_generation())
                })
                .map(|pos| pos.logical());
            if let Some(point) = point {
                match state.primary {
                    Primary::Button(index)
                        if state.previous[index].rect.contains(point) && update.held =>
                    {
                        result.pressed = Some(index);
                    }
                    Primary::None => {
                        result.hover = frontmost(&state.previous, point).filter(|&i| {
                            matches!(state.previous[i].kind, RegionKind::Button(_, true))
                        });
                    }
                    _ => {}
                }
            }
        } else {
            state.cancel();
            if update.held {
                state.primary = Primary::Blocked;
            }
        }
        if !update.held {
            state.primary = Primary::None;
        }
        result.regions = &state.previous;
        result
    }
}

struct Update<'a> {
    id: u64,
    presentation: Option<PresentationIdentity>,
    events: &'a [PointerButtonEvent],
    cursor: Option<crate::presentation::PointerObservation>,
    usable: bool,
    held: bool,
}

impl UiState {
    fn route(
        &mut self,
        event: &PointerButtonEvent,
        point: LogicalPoint,
        modal: bool,
        activations: &mut [u8; MAX_REGIONS],
    ) -> bool {
        if event.button != MouseButton::Left {
            // Record only forwarded presses. An unmatched release is consumed.
            if event.pressed {
                let blocked = self
                    .previous
                    .iter()
                    .rev()
                    .any(|r| r.kind == RegionKind::Blocker && r.rect.contains(point));
                if !modal && !blocked && self.world_other.len() < 64 {
                    self.world_other.push(event.button);
                    return true;
                }
            } else if let Some(index) = self
                .world_other
                .iter()
                .position(|button| *button == event.button)
            {
                self.world_other.swap_remove(index);
                return !modal;
            }
            return false;
        }

        if event.pressed {
            if self.primary != Primary::None {
                return false;
            }
            self.primary =
                match frontmost(&self.previous, point).map(|i| (i, self.previous[i].kind)) {
                    Some((i, RegionKind::Button(_, true))) => Primary::Button(i),
                    Some(_) => Primary::Blocked,
                    None if modal => Primary::Blocked,
                    None => Primary::World,
                };
            return self.primary == Primary::World;
        }

        match std::mem::take(&mut self.primary) {
            Primary::World => !modal,
            Primary::Button(index) => {
                if self.previous[index].rect.contains(point) {
                    activations[index] = activations[index].saturating_add(1);
                }
                false
            }
            _ => false,
        }
    }
}

fn frontmost(regions: &[Region], point: LogicalPoint) -> Option<usize> {
    regions.iter().rposition(|region| {
        !matches!(region.kind, RegionKind::Button(_, false)) && region.rect.contains(point)
    })
}

/// Results for this update. Read the routing result before applying screen
/// changes. Event indices refer to the original presentation event slice.
pub struct ResolvedUi<'a> {
    regions: &'a [Region],
    activations: [u8; MAX_REGIONS],
    world: u64,
    events: usize,
    hover: Option<usize>,
    pressed: Option<usize>,
}

impl ResolvedUi<'_> {
    pub fn world_available(&self, event_index: usize) -> bool {
        event_index < self.events && event_index < 64 && self.world & (1 << event_index) != 0
    }

    pub fn button(&self, id: ButtonId) -> Option<ButtonResponse> {
        self.regions.iter().enumerate().find_map(|(index, region)| {
            let RegionKind::Button(button, enabled) = region.kind else {
                return None;
            };
            if button != id {
                return None;
            }
            let state = if !enabled {
                ButtonState::Disabled
            } else if self.pressed == Some(index) {
                ButtonState::Pressed
            } else if self.hover == Some(index) {
                ButtonState::Hovered
            } else {
                ButtonState::Normal
            };
            Some(ButtonResponse {
                rect: region.rect,
                state,
                activations: self.activations[index],
            })
        })
    }
}

#[cfg(test)]
mod tests;
