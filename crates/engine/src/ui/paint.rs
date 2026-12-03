use super::{ButtonResponse, ButtonState, UiRect, UiScale};
use crate::presentation::{DrawLayer2d, TextDrawError};
use crate::text::{HorizontalAlign, PlacementError, TextLayout, VerticalAlign};
use crate::{Color, Transform2d};

/// Explicit panel colors and border width in design units.
#[derive(Clone, Copy, Debug)]
pub struct PanelStyle {
    pub background: Color,
    pub border: Option<(f32, Color)>,
}

#[derive(Clone, Copy, Debug)]
pub struct ButtonAppearance {
    pub panel: PanelStyle,
    pub tint: Color,
}

#[derive(Clone, Copy, Debug)]
pub struct ButtonStyle {
    pub normal: ButtonAppearance,
    pub hovered: ButtonAppearance,
    pub pressed: ButtonAppearance,
    pub disabled: ButtonAppearance,
    pub padding: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UiDrawError {
    InvalidGeometry,
    Placement(PlacementError),
    Submission(TextDrawError),
}

impl std::fmt::Display for UiDrawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidGeometry => f.write_str("invalid scaled UI geometry"),
            Self::Placement(error) => error.fmt(f),
            Self::Submission(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for UiDrawError {}

/// Composes logical UI drawing in a configured overlay. The painter uses
/// the overlay's identity transform, plus the selected scale for text.
pub struct UiPainter<'a> {
    overlay: DrawLayer2d<'a>,
    scale: UiScale,
}

impl<'a> UiPainter<'a> {
    pub fn new(mut overlay: DrawLayer2d<'a>, scale: UiScale) -> Self {
        overlay.reset_transform();
        Self { overlay, scale }
    }

    /// Draw in the supplied logical rectangle. Insets may be computed by the caller.
    pub fn panel(&mut self, rect: UiRect, style: PanelStyle) -> Result<(), UiDrawError> {
        let [x, y, w, h] = rect.bounds();
        let border = style
            .border
            .map(|(width, c)| (width * self.scale.factor(), c));
        if border.is_some_and(|(width, _)| !width.is_finite() || width < 0.0) {
            return Err(UiDrawError::InvalidGeometry);
        }
        self.overlay.fill_rectangle(x, y, w, h, style.background);
        if let Some((width, color)) = border {
            self.overlay.stroke_rectangle(x, y, w, h, width, color);
        }
        Ok(())
    }

    pub fn label_at(
        &mut self,
        label: &TextLayout,
        origin: [f32; 2],
        tint: Color,
    ) -> Result<(), UiDrawError> {
        let transform =
            Transform2d::new(origin.map(f64::from), 0.0, f64::from(self.scale.factor()))
                .ok_or(UiDrawError::InvalidGeometry)?;
        self.overlay.set_transform(transform);
        let result = self.overlay.draw_layout(label, [0.0; 2], tint);
        self.overlay.reset_transform();
        result.map_err(UiDrawError::Submission)
    }

    /// Align to the logical advance box. Overflow can extend past the rectangle.
    pub fn label_in(
        &mut self,
        label: &TextLayout,
        rect: UiRect,
        horizontal: HorizontalAlign,
        vertical: VerticalAlign,
        tint: Color,
    ) -> Result<(), UiDrawError> {
        self.label_at(
            label,
            label_origin(label, rect, self.scale, horizontal, vertical)?,
            tint,
        )
    }

    /// Paint the exact hit rectangle returned by resolution.
    pub fn button(
        &mut self,
        response: ButtonResponse,
        label: &TextLayout,
        style: ButtonStyle,
    ) -> Result<(), UiDrawError> {
        let appearance = match response.state {
            ButtonState::Normal => style.normal,
            ButtonState::Hovered => style.hovered,
            ButtonState::Pressed => style.pressed,
            ButtonState::Disabled => style.disabled,
        };
        let content = response
            .rect
            .inset(style.padding * self.scale.factor())
            .ok_or(UiDrawError::InvalidGeometry)?;
        let [_, _, w, h] = response.rect.bounds();
        if w == 0.0 || h == 0.0 {
            return Ok(());
        }
        self.panel(response.rect, appearance.panel)?;
        self.label_in(
            label,
            content,
            HorizontalAlign::Center,
            VerticalAlign::Middle,
            appearance.tint,
        )
    }
}

pub(super) fn label_origin(
    label: &TextLayout,
    rect: UiRect,
    scale: UiScale,
    horizontal: HorizontalAlign,
    vertical: VerticalAlign,
) -> Result<[f32; 2], UiDrawError> {
    let [x, y, w, h] = rect.bounds();
    let scale = scale.factor();
    let [dx, dy] = label
        .anchor_in([0.0, 0.0, w / scale, h / scale], horizontal, vertical)
        .map_err(UiDrawError::Placement)?;
    Ok([x + dx * scale, y + dy * scale])
}
