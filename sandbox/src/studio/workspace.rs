//! Resolve the Studio chrome against the currently available client-logical area.
use super::Control::{self, *};
use gamorama5000_engine::ui::UiRect;

pub(super) const TOOLBAR: [(Control, f32); 12] = [
    (Play, 90.),
    (Step, 70.),
    (Launch, 92.),
    (Stop, 68.),
    (Tool, 142.),
    (Undo, 74.),
    (Redo, 74.),
    (Panel, 148.),
    (New, 62.),
    (Open, 70.),
    (Save, 68.),
    (SaveAs, 90.),
];

const MARGIN: f32 = 20.;
const SEPARATOR: f32 = 12.;
const MIN_VIEWPORT: f32 = 300.;
const MIN_INSPECTOR: f32 = 276.;
const TOOL_HEIGHT: f32 = 36.;
pub(super) const SCROLLBAR: f32 = 12.;

pub(super) struct Workspace {
    pub viewport: UiRect,
    pub splitter: Option<UiRect>,
    pub inspector: Option<UiRect>,
    pub toolbar: [(Control, UiRect); TOOLBAR.len()],
    pub title: UiRect,
    pub status: UiRect,
    pub dialog: UiRect,
}

pub(super) fn rect(x: f32, y: f32, width: f32, height: f32) -> UiRect {
    UiRect::new([x, y, width.max(0.), height.max(0.)]).unwrap()
}

pub(super) fn compact(width: f32) -> bool {
    width < MIN_VIEWPORT + MIN_INSPECTOR + MARGIN * 2. + SEPARATOR
}

impl Workspace {
    pub fn new([width, height]: [f32; 2], inspector_open: bool, preferred_width: f32) -> Self {
        let margin = MARGIN.min(width * 0.05);
        let available = (width - 2. * margin).max(0.);
        let title_height = if height >= 300. { 42. } else { 0. };
        let title = rect(margin, 12., available, title_height);
        let mut x = margin;
        let mut y = title_height + 16.;
        let toolbar = TOOLBAR.map(|(control, wanted)| {
            let button_width = wanted.min(available);
            if x > margin && x + button_width > width - margin {
                x = margin;
                y += TOOL_HEIGHT + 6.;
            }
            let bounds = rect(x, y, button_width, TOOL_HEIGHT);
            x += button_width + 6.;
            (control, bounds)
        });
        let body_y = y + TOOL_HEIGHT + 12.;
        let footer = (height - 36.).max(0.);
        let body_height = (footer - body_y).max(0.);
        let mut viewport_width = available;
        let mut splitter = None;
        let inspector = inspector_open.then(|| {
            let inspector_width = if compact(width) {
                // In a narrow window the inspector is a dismissible drawer.
                preferred_width.clamp(MIN_INSPECTOR, 480.).min(available)
            } else {
                let width =
                    preferred_width.clamp(MIN_INSPECTOR, available - MIN_VIEWPORT - SEPARATOR);
                viewport_width -= width + SEPARATOR;
                splitter = Some(rect(
                    margin + viewport_width,
                    body_y,
                    SEPARATOR,
                    body_height,
                ));
                width
            };
            rect(
                margin + available - inspector_width,
                body_y,
                inspector_width,
                body_height,
            )
        });
        let dialog_width = available.min(470.);
        let dialog_height = (height - 24.).clamp(0., 208.);
        Self {
            viewport: rect(margin, body_y, viewport_width, body_height),
            splitter,
            inspector,
            toolbar,
            title,
            status: rect(margin, footer + 4., available, 29.),
            dialog: rect(
                (width - dialog_width) / 2.,
                (height - dialog_height) / 2.,
                dialog_width,
                dialog_height,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_reflows_and_keeps_controls_at_the_same_height() {
        for size in [
            [800., 600.],
            [1280., 720.],
            [1920., 1080.],
            [2560., 1440.],
            [3840., 2160.],
            [1500., 480.],
            [640., 1000.],
        ] {
            let w = Workspace::new(size, true, 328.);
            let [x, y, width, height] = w.viewport.bounds();
            let [panel_x, _, panel_w, _] = w.inspector.unwrap().bounds();
            assert!(height > 0. && width >= MIN_VIEWPORT);
            assert!(panel_x >= x + width && panel_x + panel_w < size[0]);
            assert_eq!(w.toolbar[0].1.bounds()[3], TOOL_HEIGHT);
            for &(_, button) in &w.toolbar {
                let [x, top, width, height] = button.bounds();
                assert!(x + width <= size[0] && top + height <= y);
            }
            let hidden = Workspace::new(size, false, 328.);
            assert!(hidden.viewport.bounds()[2] > width);
        }
    }

    #[test]
    fn compact_drawer_preserves_the_viewport_and_toolbar_wraps() {
        let shown = Workspace::new([480., 700.], true, 300.);
        let hidden = Workspace::new([480., 700.], false, 300.);
        assert_eq!(shown.viewport, hidden.viewport);
        assert!(shown.splitter.is_none() && hidden.inspector.is_none());
        assert!(shown.toolbar.last().unwrap().1.bounds()[1] > shown.toolbar[0].1.bounds()[1]);
        let open = Workspace::new([800., 600.], true, 2000.);
        assert_eq!(open.viewport.bounds()[2], MIN_VIEWPORT);
        let open = Workspace::new([800., 600.], true, 10.);
        assert_eq!(open.inspector.unwrap().bounds()[2], MIN_INSPECTOR);
    }
}
