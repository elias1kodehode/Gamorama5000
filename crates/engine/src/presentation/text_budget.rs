use crate::text::TextLayout;

const MAX_DRAWABLE_GLYPHS: usize = 8192;

/// A rejected configured text command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextDrawError {
    InvalidAnchor,
    GlyphLimit,
}

impl std::fmt::Display for TextDrawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidAnchor => "text anchor must be finite",
            Self::GlyphLimit => "configured frame exceeds 8192 drawable glyphs",
        })
    }
}

impl std::error::Error for TextDrawError {}

/// Shared by both configured layers for one submitted frame.
#[derive(Default)]
pub(super) struct TextBudget {
    admitted: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Admission {
    Empty,
    Retain,
    GlyphLimit,
}

impl TextBudget {
    #[cfg(feature = "profiling")]
    pub(super) fn admitted(&self) -> usize {
        self.admitted
    }

    pub fn admit(&mut self, layout: &TextLayout) -> Admission {
        let count = layout.drawable_count();
        if count == 0 {
            return Admission::Empty;
        }
        if count > MAX_DRAWABLE_GLYPHS - self.admitted {
            return Admission::GlyphLimit;
        }
        self.admitted += count;
        Admission::Retain
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::{STYLE, catalog};

    #[test]
    fn configured_layers_share_quota_and_release_retained_faces() {
        let mut fonts = crate::text::Fonts::new();
        let bytes = std::sync::Arc::<[u8]>::from(crate::text::tests::FONT);
        let weak = std::sync::Arc::downgrade(&bytes);
        let face = fonts.register(bytes, 0).unwrap();
        let heavy = fonts.layout(face, &"A".repeat(4096), STYLE).unwrap();
        let sparse = fonts
            .layout(face, &format!("{}A", " ".repeat(4095)), STYLE)
            .unwrap();
        assert_eq!(sparse.drawable_indices().collect::<Vec<_>>(), [4095]);
        let blank = fonts.layout(face, &" ".repeat(4096), STYLE).unwrap();
        let mut frame = super::super::PresentationFrame::new(Default::default());
        use crate::Color;
        frame.begin_frame(None);
        assert_eq!(
            frame
                .overlay()
                .draw_layout(&sparse, [0.0, f32::NAN], Color::WHITE),
            Err(TextDrawError::InvalidAnchor)
        );
        frame
            .world()
            .draw_layout(&heavy, [0.0; 2], Color::WHITE)
            .unwrap();
        frame
            .overlay()
            .draw_layout(&heavy, [0.0; 2], Color::WHITE)
            .unwrap();
        assert_eq!(
            frame.overlay().draw_layout(&sparse, [0.0; 2], Color::WHITE),
            Err(TextDrawError::GlyphLimit)
        );
        frame
            .overlay()
            .draw_layout(&blank, [0.0; 2], Color::WHITE)
            .unwrap();
        assert_eq!(frame.overlay.command_count(), 1);
        drop((heavy, sparse, blank, fonts));
        assert!(weak.upgrade().is_some());
        frame.begin_frame(None);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn frame_quota_is_atomic_and_empty_submissions_need_no_command() {
        let (mut fonts, font) = catalog();
        let mut layout = |s: &str| fonts.layout(font, s, STYLE).unwrap();
        let large = layout(&"A".repeat(4096));
        let one = layout(" A ");
        let blank = layout("   ");
        let mut budget = TextBudget::default();
        assert_eq!(budget.admit(&blank), Admission::Empty);
        assert_eq!(budget.admit(&large), Admission::Retain);
        assert_eq!(budget.admit(&one), Admission::Retain);
        assert_eq!(budget.admit(&large), Admission::GlyphLimit);
        assert_eq!(budget.admit(&layout(&"B".repeat(4095))), Admission::Retain);
        assert_eq!(budget.admitted, 8192);
        assert_eq!(budget.admit(&one), Admission::GlyphLimit);
        assert_eq!(budget.admit(&blank), Admission::Empty);
    }
}
