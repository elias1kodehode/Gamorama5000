use std::sync::Arc;

use gamorama5000_engine::Color;
use gamorama5000_engine::presentation::DrawLayer2d;
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextLayout, TextStyle};
use gamorama5000_engine::ui::{
    ButtonAppearance, ButtonId, ButtonResponse, ButtonStyle, PanelStyle, UiPainter, UiRect, UiScale,
};
use gamorama5000_engine::viewport::{PhysicalRect, WindowMetrics};

pub(super) fn ink() -> Color {
    Color::rgba(0.86, 0.92, 1.0, 1.0)
}
pub(super) fn muted() -> Color {
    Color::rgba(0.55, 0.67, 0.78, 1.0)
}
pub(super) fn gold() -> Color {
    Color::rgba(1.0, 0.68, 0.23, 1.0)
}
pub(super) fn blue() -> Color {
    Color::rgba(0.25, 0.60, 1.0, 1.0)
}
pub(super) fn dark() -> Color {
    Color::rgba(0.018, 0.034, 0.061, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Direct,
    Low,
    High,
    Visibility,
    Filter,
    Placement,
    Sampling,
    Follow,
    Pause,
    Step,
    Speed,
    Circle,
    Crate,
    Impulse,
    Teleport,
    Remove,
    Camera,
    Reset,
    Panel,
    ApplyReset,
    Cancel,
}

impl Action {
    pub(super) const NORMAL: [Self; 19] = [
        Self::Direct,
        Self::Low,
        Self::High,
        Self::Visibility,
        Self::Filter,
        Self::Placement,
        Self::Sampling,
        Self::Follow,
        Self::Pause,
        Self::Step,
        Self::Speed,
        Self::Circle,
        Self::Crate,
        Self::Impulse,
        Self::Teleport,
        Self::Remove,
        Self::Camera,
        Self::Reset,
        Self::Panel,
    ];
    pub(super) const MODAL: [Self; 2] = [Self::ApplyReset, Self::Cancel];
    pub(super) const COUNT: usize = Self::NORMAL.len() + Self::MODAL.len();

    pub(super) fn id(self) -> ButtonId {
        ButtonId(self as u64 + 1)
    }

    fn caption(self) -> &'static str {
        match self {
            Self::Direct => "Direct",
            Self::Low => "400 x 300",
            Self::High => "800 x 600",
            Self::Visibility => "Viewport",
            Self::Filter => "Filter",
            Self::Placement => "Placement",
            Self::Sampling => "Pose sampling",
            Self::Follow => "Follow body",
            Self::Pause => "Pause / resume",
            Self::Step => "Single-step",
            Self::Speed => "Sim speed",
            Self::Circle => "Spawn circle",
            Self::Crate => "Spawn box",
            Self::Impulse => "Impulse",
            Self::Teleport => "Teleport",
            Self::Remove => "Remove",
            Self::Camera => "Reset camera",
            Self::Reset => "Reset scene...",
            Self::Panel => "World panel",
            Self::ApplyReset => "Reset scene",
            Self::Cancel => "Keep scene",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub metrics: WindowMetrics,
    pub hud: UiRect,
    pub settings: UiRect,
    pub body: UiRect,
    pub dialog: UiRect,
}

impl Layout {
    pub(super) fn new(metrics: WindowMetrics) -> Self {
        let [w, h] = metrics.logical_size().map(|n| n.min(16_000.0) as f32);
        let gutter = 12.0;
        let rail = (w - 2.0 * gutter).clamp(180.0, 258.0);
        Self {
            metrics,
            hud: rect(
                gutter,
                gutter,
                (w - 2.0 * gutter).clamp(180.0, 733.0),
                121.0,
            ),
            settings: rect((w - rail - gutter).max(gutter), 145.0, rail, 335.0),
            body: rect(
                gutter,
                (h - 88.0).max(134.0),
                (w - 2.0 * gutter).clamp(180.0, 585.0),
                76.0,
            ),
            dialog: rect(
                ((w - 344.0) * 0.5).max(8.0),
                ((h - 122.0) * 0.5).max(8.0),
                344.0,
                122.0,
            ),
        }
    }

    pub(super) fn world_panel(self) -> PhysicalRect {
        let [left, top, _, hud_height] = self.hud.bounds();
        let scale = self.metrics.scale_factor();
        let origin = [left, top + hud_height + 12.0].map(|v| (f64::from(v) * scale).ceil() as u32);
        let end = [
            self.settings.bounds()[0] - 12.0,
            self.body.bounds()[1] - 12.0,
        ]
        .map(|v| (f64::from(v) * scale).floor() as u32);
        // A collapsed layout requests a zero extent and reports an invalid destination.
        let size = std::array::from_fn(|i| end[i].saturating_sub(origin[i]));
        PhysicalRect { origin, size }
    }

    pub(super) fn button(self, action: Action) -> UiRect {
        if matches!(action, Action::ApplyReset | Action::Cancel) {
            let [x, y, _, _] = self.dialog.bounds();
            let column = f32::from(u8::from(action == Action::Cancel));
            return rect(x + 12.0 + 160.0 * column, y + 75.0, 151.0, 32.0);
        }
        let [x, y, w, _] = self.settings.bounds();
        let index = action as usize;
        let width = (w - 31.0) * 0.5;
        rect(
            x + 12.0 + (index % 2) as f32 * (width + 7.0),
            y + 39.0 + (index / 2) as f32 * 29.0,
            width,
            25.0,
        )
    }
}

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> UiRect {
    UiRect::new([x, y, w, h]).expect("bounded laboratory panel")
}

fn panel(fill: Color) -> PanelStyle {
    PanelStyle {
        background: fill,
        border: Some((1.0, Color::rgba(0.18, 0.30, 0.46, 1.0))),
    }
}

fn style() -> ButtonStyle {
    let state = |fill, tint| ButtonAppearance {
        panel: panel(fill),
        tint,
    };
    ButtonStyle {
        normal: state(Color::rgba(0.041, 0.087, 0.155, 1.0), ink()),
        hovered: state(Color::rgba(0.072, 0.17, 0.30, 1.0), ink()),
        pressed: state(Color::rgba(0.11, 0.21, 0.33, 1.0), gold()),
        disabled: state(Color::rgba(0.036, 0.047, 0.063, 1.0), muted()),
        padding: 3.0,
    }
}

pub(super) struct Text {
    fonts: Fonts,
    face: FontHandle,
    pub world_title: TextLayout,
    pub world_note: TextLayout,
    title: TextLayout,
    settings: TextLayout,
    selected: TextLayout,
    confirm: TextLayout,
    confirm_note: TextLayout,
    buttons: [TextLayout; Action::COUNT],
    lines: [(String, TextLayout); 6],
}

impl Text {
    pub(super) fn new() -> Self {
        let mut fonts = Fonts::new();
        let face = fonts
            .register(
                Arc::from(include_bytes!("../../assets/fonts/noto-sans-regular.ttf").as_slice()),
                0,
            )
            .expect("approved font fixture");
        let mut label = |value, size| make(&mut fonts, face, value, size);
        let world_title = label("Contact arena", 27.0);
        let world_note = label("World layer  /  40 units per meter", 14.0);
        let title = label("Presentation laboratory", 22.0);
        let settings = label("Settings", 18.0);
        let selected = label("Selected body", 16.0);
        let confirm = label("Reset the arena?", 21.0);
        let confirm_note = label("Bodies and simulation time will reset.", 14.0);
        let buttons = Action::NORMAL
            .into_iter()
            .chain(Action::MODAL)
            .map(|a| label(a.caption(), 13.0))
            .collect::<Vec<_>>()
            .try_into()
            .unwrap_or_else(|_| unreachable!("fixed action count"));
        let lines = std::array::from_fn(|_| (String::new(), label("", 13.0)));
        Self {
            fonts,
            face,
            world_title,
            world_note,
            title,
            settings,
            selected,
            confirm,
            confirm_note,
            buttons,
            lines,
        }
    }

    pub(super) fn update(&mut self, values: [String; 6]) {
        for ((old, layout), value) in self.lines.iter_mut().zip(values) {
            if *old != value {
                *layout = make(&mut self.fonts, self.face, &value, 13.0);
                *old = value;
            }
        }
    }

    pub(super) fn paint(
        &self,
        mut overlay: DrawLayer2d<'_>,
        layout: Layout,
        responses: &[Option<ButtonResponse>; Action::COUNT],
        modal: bool,
    ) {
        if modal {
            let [w, h] = layout.metrics.logical_size().map(|v| v as f32);
            overlay.fill_rectangle(0.0, 0.0, w, h, Color::rgba(0.0, 0.0, 0.0, 0.55));
        }
        let mut painter = UiPainter::new(overlay, UiScale::ONE);
        if modal {
            let [x, y, _, _] = layout.dialog.bounds();
            let _ = painter.panel(layout.dialog, panel(dark()));
            let _ = painter.label_at(&self.confirm, [x + 12.0, y + 9.0], gold());
            let _ = painter.label_at(&self.confirm_note, [x + 12.0, y + 39.0], ink());
        } else {
            for p in [layout.hud, layout.settings, layout.body] {
                let _ = painter.panel(p, panel(dark()));
            }
            let [x, y, _, _] = layout.hud.bounds();
            let _ = painter.label_at(&self.title, [x + 12.0, y + 7.0], ink());
            for (i, (_, line)) in self.lines[..4].iter().enumerate() {
                let _ = painter.label_at(
                    line,
                    [x + 12.0, y + 36.0 + 18.0 * i as f32],
                    if i == 3 { gold() } else { muted() },
                );
            }
            let [x, y, _, _] = layout.settings.bounds();
            let _ = painter.label_at(&self.settings, [x + 12.0, y + 11.0], ink());
            let [x, y, _, _] = layout.body.bounds();
            let _ = painter.label_at(&self.selected, [x + 12.0, y + 7.0], blue());
            for (i, (_, line)) in self.lines[4..].iter().enumerate() {
                let _ = painter.label_at(line, [x + 12.0, y + 31.0 + 17.0 * i as f32], ink());
            }
        }
        let actions: &[Action] = if modal {
            &Action::MODAL
        } else {
            &Action::NORMAL
        };
        for &action in actions {
            if let Some(response) = responses[action as usize] {
                let _ = painter.button(response, &self.buttons[action as usize], style());
            }
        }
    }
}

fn make(fonts: &mut Fonts, face: FontHandle, text: &str, size: f32) -> TextLayout {
    fonts
        .layout(
            face,
            text,
            TextStyle {
                size,
                line_align: HorizontalAlign::Start,
            },
        )
        .expect("bounded laboratory text layout")
}
