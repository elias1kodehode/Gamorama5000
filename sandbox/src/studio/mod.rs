mod authoring;
mod browser;
mod camera;
mod experiment;
mod files;
mod inspector;
mod lab;
#[cfg(test)]
mod measure;
mod preferences;
mod scene;
mod storage;
mod workspace;
use camera::{Camera, Projection, disc, geom, line};
use gamorama5000_engine::{
    physics::runtime::FixedStepScheduler,
    presentation::DrawLayer2d,
    text::Fonts,
    ui::{
        UiRect,
        components::{Axis, Popup, Scrollbar, Tooltip},
        controls::show,
        edit::TextBuffer,
        tree::*,
        view::{ThemeFiles, WidgetPainter},
    },
    *,
};
use scene::{Mode, Scene};
use std::{collections::BTreeMap, path::PathBuf, process::ExitCode, sync::Arc};
use workspace::{Workspace, rect};
fn rgb(r: f32, g: f32, b: f32) -> Color {
    Color::rgba(r, g, b, 1.)
}
fn paper() -> Color {
    rgb(0.85, 0.89, 0.85)
}
fn gold() -> Color {
    rgb(0.98, 0.63, 0.23)
}
fn slate() -> Color {
    rgb(0.06, 0.09, 0.12)
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Control {
    Tab(usize),
    Number(inspector::Property),
    Kind,
    Ccd,
    Combine,
    Budget,
    Detailed,
    Parallel,
    Islands,
    Warm,
    Overlay(usize),
    Impulse,
    Horizon,
    Surface,
    Sensor,
    Add,
    Delete,
    Page,
    Previous,
    Filter,
    Hierarchy,
    Duplicate,
    Snap,
    Grid,
    Degrees,
    Frame,
    Fit,
    Tool,
    Theme,
    Inspect,
    Play,
    Step,
    Launch,
    Stop,
    Undo,
    Redo,
    Row(usize),
    Name,
    Angle,
    NumericAngle,
    Apply,
    Revert,
    Keep,
    New,
    Open,
    Save,
    SaveAs,
    FilePath,
    Browse(browser::Command),
    Confirm,
    Leave,
    Viewport,
    Panel,
    Splitter,
}
use Control::*;

fn place(tree: &mut WidgetTree, id: WidgetId, bounds: UiRect) {
    if tree.widget(id).unwrap().absolute != Some(bounds) {
        tree.edit(id, |w| w.absolute = Some(bounds));
    }
}

fn flow_row(tree: &mut WidgetTree, parent: WidgetId, name: &str, height: f32) -> WidgetId {
    tree.add(
        parent,
        Widget::new("panel", name)
            .class("studio-row")
            .style("height", &format!("{height}px"))
            .style("flex-shrink", "0"),
    )
    .unwrap()
}

fn caption(
    tree: &mut WidgetTree,
    parent: WidgetId,
    name: &str,
    title: &str,
    height: f32,
) -> WidgetId {
    tree.add(
        parent,
        Widget::new("label", name)
            .label(title)
            .class("caption")
            .style("height", &format!("{height}px"))
            .style("flex-shrink", "0"),
    )
    .unwrap()
}
fn themes(light: bool) -> ThemeFiles {
    let dir = std::env::var_os("GAMORAMA_STUDIO_STYLES")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/studio"));
    ThemeFiles::new(vec![
        dir.join(if light { "light.gcss" } else { "dark.gcss" }),
        dir.join("studio.gcss"),
    ])
}
fn painter() -> WidgetPainter {
    let mut fonts = Fonts::new();
    let font = fonts
        .register(
            Arc::from(include_bytes!("../../assets/fonts/noto-sans-regular.ttf").as_slice()),
            0,
        )
        .unwrap();
    WidgetPainter::new(font, fonts)
}
#[derive(Clone, Copy, Debug)]
enum ToolMode {
    Translate,
    Rotate,
    Resize,
    Select,
}
enum Gesture {
    Viewport([f32; 2]),
    Angle(f64),
    Marquee([f32; 2], [f32; 2], bool),
    Place,
    Splitter { start: f32, width: f32 },
}

struct Studio {
    scene: Scene,
    camera: Camera,
    clock: FixedStepScheduler,
    ui: WidgetTree,
    ids: BTreeMap<Control, WidgetId>,
    group: WidgetId,
    dialog: WidgetId,
    question: WidgetId,
    files: files::Files,
    browser: browser::Browser,
    path_field: TextBuffer,
    title: WidgetId,
    legend: WidgetId,
    tabs: ui::components::Tabs,
    tab_strip: WidgetId,
    numbers: BTreeMap<inspector::Property, TextBuffer>,
    overlays: [bool; 7],
    callback_ms: f64,
    stats: WidgetId,
    inspector_frame: WidgetId,
    inspector: WidgetId,
    scrollbar: Scrollbar,
    inspector_open: Option<bool>,
    inspector_width: f32,
    size: [f32; 2],
    ui_scale: f64,
    status: WidgetId,
    angle_label: WidgetId,
    detail: WidgetId,
    painter: WidgetPainter,
    theme: ThemeFiles,
    light: bool,
    inspect: bool,
    mode: ToolMode,
    tools: Popup,
    tooltip: Tooltip,
    tool_items: [WidgetId; 7],
    adding: bool,
    placement: Option<usize>,
    cursor: [f64; 2],
    pan: Option<[f64; 2]>,
    axis: Option<usize>,
    snapping: bool,
    grid: f64,
    degrees: f64,
    alt: bool,
    page: usize,
    filter: TextBuffer,
    hierarchy: WidgetId,
    expanded: bool,
    field: TextBuffer,
    numeric_angle: TextBuffer,
    inspected: Option<WidgetId>,
    gesture: Option<Gesture>,
    stepped: usize,
    row_selection: ui::components::RowSelection<usize>,
    trace: bool,
    watch: bool,
    error: String,
}
impl Studio {
    fn new(trace: bool, watch: bool, ui_scale: f64) -> Self {
        let mut ui = WidgetTree::new();
        let root = ui.root();
        let empty = rect(0., 0., 0., 0.);
        let title = ui
            .add(
                root,
                Widget::new("label", "title")
                    .label("Gamorama Studio")
                    .class("heading")
                    .at(empty),
            )
            .unwrap();
        let legend = ui
            .add(
                root,
                Widget::new("label", "legend")
                    .class("caption")
                    .style("text-align", "end")
                    .style("text-overflow", "ellipsis")
                    .at(empty),
            )
            .unwrap();
        let status = ui
            .add(
                root,
                Widget::new("label", "status")
                    .class("caption")
                    .at(empty)
                    .style("text-overflow", "ellipsis"),
            )
            .unwrap();
        let mut ids = BTreeMap::new();
        for (control, _) in workspace::TOOLBAR {
            ids.insert(
                control,
                ui.add(
                    root,
                    Widget::new("button", &format!("{control:?}"))
                        .style("text-overflow", "ellipsis")
                        .at(empty),
                )
                .unwrap(),
            );
        }
        ids.insert(
            Viewport,
            ui.add(root, Widget::new("viewport", "Viewport").at(empty))
                .unwrap(),
        );
        ids.insert(
            Splitter,
            ui.add(
                root,
                Widget::new("slider", "Splitter")
                    .class("studio-divider")
                    .label("|")
                    .at(empty),
            )
            .unwrap(),
        );
        let inspector_frame = ui
            .add(
                root,
                Widget::new("panel", "inspector-frame")
                    .class("inspector-frame")
                    .at(empty),
            )
            .unwrap();
        let inspector = ui
            .add(
                inspector_frame,
                Widget::new("panel", "inspector-scroll")
                    .class("studio-inspector")
                    .style("overflow", "auto")
                    .at(empty),
            )
            .unwrap();
        let scrollbar = Scrollbar::attach(
            &mut ui,
            inspector_frame,
            inspector,
            Axis::Vertical,
            Widget::new("slider", "inspector-scrollbar")
                .style("padding", "0")
                .at(empty),
        )
        .unwrap();
        let tab_strip = ui
            .add(
                inspector_frame,
                Widget::new("panel", "sections")
                    .class("studio-row")
                    .at(empty),
            )
            .unwrap();
        let mut pairs = vec![];
        for (i, height) in [650, 775, 590, 735].into_iter().enumerate() {
            let id = ui
                .add(
                    tab_strip,
                    Widget::new("tab", &format!("tab-{i}"))
                        .style("flex-grow", "1")
                        .style("width", "0px")
                        .style("height", "34px")
                        .style("font-size", "14px")
                        .style("padding", "3px")
                        .style("text-align", "center"),
                )
                .unwrap();
            ids.insert(Tab(i), id);
            let page = ui
                .add(
                    inspector,
                    Widget::new("panel", &format!("page-{i}"))
                        .style("gap", "5px")
                        .style("height", &format!("{height}px"))
                        .style("flex-shrink", "0"),
                )
                .unwrap();
            pairs.push((id, page));
        }
        let [scene_tab, object_tab, world_tab, debug_tab] = std::array::from_fn(|i| pairs[i].1);
        let mut tabs = ui::components::Tabs::new(pairs);
        tabs.select(&mut ui, ids[&Tab(0)]);
        let tools_row = flow_row(&mut ui, scene_tab, "inspector-actions", 36.);
        let button = |ui: &mut WidgetTree, parent, control: Control, height: f32| {
            ui.add(
                parent,
                Widget::new("button", &format!("{control:?}"))
                    .style("flex-grow", "1")
                    .style("height", &format!("{height}px"))
                    .style("flex-shrink", "0")
                    .style("text-overflow", "ellipsis"),
            )
            .unwrap()
        };
        for control in [Theme, Inspect] {
            ids.insert(control, button(&mut ui, tools_row, control, 38.));
        }
        let action_row = flow_row(&mut ui, scene_tab, "object-actions", 44.);
        ui.edit(action_row, |w| {
            w.classes.insert("object-actions".into());
        });
        for (control, text) in [(Add, "Add"), (Delete, "Remove"), (Duplicate, "Copy")] {
            ids.insert(
                control,
                ui.add(
                    action_row,
                    Widget::new("button", &format!("{control:?}"))
                        .label(text)
                        .class("object-action")
                        .style("text-overflow", "ellipsis"),
                )
                .unwrap(),
            );
        }
        for controls in [&[Frame, Fit][..], &[Snap, Grid, Degrees]] {
            let row = flow_row(&mut ui, scene_tab, "camera-row", 34.);
            for &control in controls {
                ids.insert(control, button(&mut ui, row, control, 34.));
            }
        }
        let toggle = button(&mut ui, scene_tab, Hierarchy, 34.);
        ui.edit(toggle, |w| {
            w.overrides.insert("flex-grow".into(), "0".into());
        });
        ids.insert(Hierarchy, toggle);
        let hierarchy = ui
            .add(
                scene_tab,
                Widget::new("panel", "scene-list")
                    .style("height", "339px")
                    .style("gap", "3px")
                    .style("flex-shrink", "0"),
            )
            .unwrap();
        let search = flow_row(&mut ui, hierarchy, "search", 32.);
        caption(&mut ui, search, "search-label", "Find", 32.);
        ids.insert(
            Filter,
            ui.add(
                search,
                Widget::new("field", "Filter").style("flex-grow", "1"),
            )
            .unwrap(),
        );
        for i in 0..8 {
            let id = button(&mut ui, hierarchy, Row(i), 30.);
            ui.edit(id, |w| {
                w.overrides.insert("font-size".into(), "13px".into());
            });
            ids.insert(Row(i), id);
        }
        let pages = flow_row(&mut ui, hierarchy, "pages", 34.);
        for control in [Previous, Page] {
            ids.insert(control, button(&mut ui, pages, control, 34.));
        }
        caption(
            &mut ui,
            object_tab,
            "object-name",
            "Initial values - Enter commits",
            22.,
        );
        ids.insert(
            Name,
            ui.add(
                object_tab,
                Widget::new("field", "Name")
                    .style("height", "36px")
                    .style("flex-shrink", "0"),
            )
            .unwrap(),
        );
        caption(&mut ui, object_tab, "rotation", "Rotation", 22.);
        let rotation = flow_row(&mut ui, object_tab, "rotation-values", 36.);
        ids.insert(
            Angle,
            ui.add(
                rotation,
                Widget::new("slider", "Angle").style("flex-grow", "1"),
            )
            .unwrap(),
        );
        ids.insert(
            NumericAngle,
            ui.add(
                rotation,
                Widget::new("field", "NumericAngle").style("width", "92px"),
            )
            .unwrap(),
        );
        let angle_label = caption(&mut ui, object_tab, "angle-readout", "", 22.);
        let edits = flow_row(&mut ui, object_tab, "edit-actions", 38.);
        ids.insert(Apply, button(&mut ui, edits, Apply, 38.));
        ids.insert(Revert, button(&mut ui, edits, Revert, 38.));
        ui.edit(ids[&Apply], |w| {
            w.classes.insert("primary".into());
        });
        let horizon = button(&mut ui, scene_tab, Horizon, 32.);
        ui.edit(horizon, |w| {
            w.overrides.insert("flex-grow".into(), "0".into());
        });
        ids.insert(Horizon, horizon);
        let detail = caption(&mut ui, scene_tab, "detail", "", 65.);
        let material = flow_row(&mut ui, object_tab, "material-actions", 38.);
        for control in [Surface, Sensor] {
            ids.insert(control, button(&mut ui, material, control, 38.));
        }
        let motion = flow_row(&mut ui, object_tab, "motion", 34.);
        for id in [Kind, Ccd] {
            ids.insert(id, button(&mut ui, motion, id, 34.));
        }
        caption(
            &mut ui,
            world_tab,
            "world-heading",
            "World - Enter commits",
            24.,
        );
        let mut numbers = BTreeMap::new();
        for (tab, fields) in [
            (object_tab, &inspector::OBJECT[..]),
            (world_tab, &inspector::WORLD[..]),
        ] {
            for &(prop, label) in fields {
                let row = flow_row(&mut ui, tab, "numeric-property", 31.);
                let id = caption(&mut ui, row, "property-label", label, 31.);
                ui.edit(id, |w| {
                    w.overrides.insert("width".into(), "131px".into());
                });
                let field = ui
                    .add(
                        row,
                        Widget::new("field", &format!("{prop:?}"))
                            .style("width", "108px")
                            .style("flex-grow", "1"),
                    )
                    .unwrap();
                ids.insert(Number(prop), field);
                numbers.insert(prop, TextBuffer::new(false, 40));
            }
        }
        for id in [Combine, Budget, Warm, Detailed, Parallel, Islands] {
            ids.insert(id, button(&mut ui, world_tab, id, 33.));
        }
        caption(
            &mut ui,
            world_tab,
            "warning",
            "Detail and workers add cost.",
            24.,
        );
        let stats = caption(&mut ui, debug_tab, "stats", "", 336.);
        ids.insert(Impulse, button(&mut ui, debug_tab, Impulse, 34.));
        for i in 0..7 {
            ids.insert(Overlay(i), button(&mut ui, debug_tab, Overlay(i), 35.));
        }
        caption(
            &mut ui,
            debug_tab,
            "legend",
            "Contacts and islands need Detail",
            28.,
        );
        let tooltip_label = ui
            .add(
                root,
                Widget::new("label", "tool-help")
                    .class("tooltip")
                    .style("visibility", "hidden")
                    .style("pointer-events", "none")
                    .at(UiRect::new([0.; 4]).unwrap()),
            )
            .unwrap();
        let tooltip = Tooltip::new(tooltip_label, std::time::Duration::from_millis(520));
        let tools_panel = ui
            .add(
                root,
                Widget::new("panel", "tool-menu")
                    .class("slider-popup")
                    .style("visibility", "hidden")
                    .style("overflow", "auto")
                    .at(UiRect::new([0.; 4]).unwrap()),
            )
            .unwrap();
        let tool_items = authoring::TOOLS.map(|label| {
            ui.add(tools_panel, Widget::new("button", label).label(label))
                .unwrap()
        });
        let tools = Popup::new(ids[&Tool], tools_panel, tool_items.to_vec());
        let group = ui
            .add(
                root,
                Widget::new("panel", "close")
                    .class("scrim")
                    .at(empty)
                    .style("visibility", "hidden"),
            )
            .unwrap();
        let dialog = ui
            .add(
                group,
                Widget::new("dialog", "confirmation")
                    .class("studio-confirmation")
                    .at(empty),
            )
            .unwrap();
        let question = ui
            .add(
                dialog,
                Widget::new("label", "question")
                    .label("Discard unsaved changes?")
                    .style("font-size", "22px")
                    .style("white-space", "normal")
                    .style("height", "56px")
                    .style("flex-shrink", "0"),
            )
            .unwrap();
        let browser = browser::Browser::mount(&mut ui, dialog, &mut ids);
        ids.insert(
            FilePath,
            ui.add(
                dialog,
                Widget::new("field", "FilePath")
                    .style("height", "36px")
                    .style("flex-shrink", "0"),
            )
            .unwrap(),
        );
        let actions = flow_row(&mut ui, dialog, "close-actions", 40.);
        for control in [Keep, Leave, Confirm] {
            ids.insert(control, button(&mut ui, actions, control, 40.));
        }
        let mut theme = themes(false);
        let error = theme.reload(&mut ui, true).err().unwrap_or_default();
        let scene = Scene::new();
        let mut field = TextBuffer::new(false, 256);
        field.reset(&scene.draft.name);
        Self {
            scene,
            camera: Camera::default(),
            clock: FixedStepScheduler::new(240, 12).unwrap(),
            ui,
            ids,
            group,
            dialog,
            question,
            files: Default::default(),
            browser,
            path_field: TextBuffer::new(false, 65536),
            title,
            legend,
            tabs,
            tab_strip,
            numbers,
            stats,
            overlays: [false; 7],
            callback_ms: 0.,
            inspector_frame,
            inspector,
            scrollbar,
            inspector_open: None,
            inspector_width: 328.,
            size: [0.; 2],
            ui_scale,
            status,
            angle_label,
            detail,
            painter: painter(),
            theme,
            light: false,
            inspect: false,
            mode: ToolMode::Translate,
            tools,
            tooltip,
            tool_items,
            adding: false,
            placement: None,
            cursor: [0.; 2],
            pan: None,
            axis: None,
            snapping: false,
            grid: 0.25,
            degrees: 15.,
            alt: false,
            page: 0,
            filter: TextBuffer::new(false, 128),
            hierarchy,
            expanded: true,
            field,
            numeric_angle: TextBuffer::new(false, 16),
            inspected: None,
            gesture: None,
            stepped: 0,
            row_selection: Default::default(),
            trace,
            watch,
            error,
        }
    }
    fn workspace(&self) -> Workspace {
        Workspace::new(self.size, self.inspector_visible(), self.inspector_width)
    }

    fn inspector_visible(&self) -> bool {
        self.inspector_open
            .unwrap_or(!workspace::compact(self.size[0]))
    }

    fn arrange(&mut self) {
        let w = self.workspace();
        let [x, y, width, height] = w.title.bounds();
        let info = if width >= 780. {
            width.min(1000.) * 0.48
        } else {
            0.
        };
        place(&mut self.ui, self.title, rect(x, y, width - info, height));
        place(
            &mut self.ui,
            self.legend,
            rect(x + width - info, y, info, height),
        );
        place(&mut self.ui, self.status, w.status);
        place(&mut self.ui, self.ids[&Viewport], w.viewport);
        for (control, bounds) in w.toolbar {
            place(&mut self.ui, self.ids[&control], bounds);
        }
        let empty = rect(0., 0., 0., 0.);
        place(
            &mut self.ui,
            self.ids[&Splitter],
            w.splitter.unwrap_or(empty),
        );
        let divider_visible = w.splitter.is_some();
        let panel_visible = w.inspector.is_some();
        for (id, visible) in [
            (self.ids[&Splitter], divider_visible),
            (self.inspector_frame, panel_visible),
        ] {
            let want = if visible { "visible" } else { "hidden" };
            if self
                .ui
                .widget(id)
                .unwrap()
                .overrides
                .get("visibility")
                .map(String::as_str)
                != Some(want)
            {
                show(&mut self.ui, id, visible);
            }
        }
        if let Some(bounds) = w.inspector {
            let [_, _, width, height] = bounds.bounds();
            place(&mut self.ui, self.inspector_frame, bounds);
            place(&mut self.ui, self.tab_strip, rect(6., 4., width - 12., 34.));
            let track = workspace::SCROLLBAR.min(width);
            place(
                &mut self.ui,
                self.inspector,
                rect(0., 42., width - track, height - 42.),
            );
            place(
                &mut self.ui,
                self.scrollbar.track(),
                rect(width - track, 42., track, height - 42.),
            );
        }
        place(
            &mut self.ui,
            self.group,
            rect(0., 0., self.size[0], self.size[1]),
        );
        let dialog = self.browse_bounds(w.dialog);
        place(&mut self.ui, self.dialog, dialog);
        self.layout_ui();
    }

    fn layout_ui(&mut self) {
        let layout = |this: &mut Self| this.ui.layout_measured(this.size, &mut this.painter);
        let outcome = layout(self).and_then(|()| {
            let track = self.scrollbar.track();
            let overflow = self.ui.scroll_limit(self.inspector).unwrap()[1] > 0.;
            let track_visible = self.inspector_visible() && overflow;
            let current = self
                .ui
                .widget(track)
                .unwrap()
                .overrides
                .get("visibility")
                .map(String::as_str);
            let desired = if track_visible { "visible" } else { "hidden" };
            if current != Some(desired) {
                show(&mut self.ui, track, track_visible);
                layout(self)?;
            }
            if track_visible && self.scrollbar.refresh(&mut self.ui) {
                layout(self)?;
            }
            Ok(())
        });
        if let Err(error) = outcome {
            self.error = error.to_string();
        }
    }

    fn projection(&self) -> Projection {
        self.camera
            .projection(self.ui.bounds(self.ids[&Viewport]).unwrap(), self.ui_scale)
    }

    fn toggle_inspector(&mut self) {
        self.inspector_open = Some(!self.inspector_visible());
        self.arrange();
    }

    fn log_layout(&self, physical: [u32; 2], dpi: f64) {
        if self.trace {
            println!(
                "studio-layout,({physical:?}, {dpi}, {:?}, {}, {:?}, {:?}, {:.6}, {}, {}, {:?})",
                self.size,
                self.ui_scale,
                self.ui.bounds(self.ids[&Viewport]).unwrap().bounds(),
                self.camera.center,
                self.camera.zoom,
                self.scene.active().world.completed_ticks(),
                self.scene.history(),
                self.scene.actual().position,
            );
            for (&id, &widget) in &self.ids {
                println!(
                    "studio-control,{id:?},({:?}, {:?})",
                    self.ui.bounds(widget).unwrap().bounds(),
                    self.ui.clipped(widget).unwrap().bounds()
                );
            }
            println!(
                "studio-inspector,({:?}, {:?}, {:?})",
                self.ui.bounds(self.inspector).unwrap().bounds(),
                self.ui.scroll_offset(self.inspector).unwrap(),
                self.ui.scroll_limit(self.inspector).unwrap()
            );
        }
    }
    fn log(&self, action: &str) {
        if self.trace {
            let s = &self.scene;
            println!(
                "state,{action},mode={:?},digest={:016x},tracked={:?}",
                s.mode,
                s.doc.digest(),
                s.target().map(|id| s.state(id))
            );
            println!(
                "studio,{action},selected={},actual={:.5},draft={:.5},applies={},undos={},history={},name={:?},modal={},tick={},trajectory={},rev={},draft_rev={},status={:?},zoom={:.2},camera={:?},committed_at={:?},draft_at={:?}",
                s.selected,
                s.actual().angle,
                s.draft.pose.angle,
                s.applies,
                s.undos,
                s.history(),
                s.draft.name,
                self.modal(),
                s.active().world.completed_ticks(),
                s.path.len(),
                s.revision,
                s.draft_revision(),
                s.status,
                self.camera.zoom,
                self.camera.center,
                s.actual().position,
                s.draft.pose.position
            );
        }
    }
    fn modal(&self) -> bool {
        self.ui.widget(self.group).unwrap().overrides["visibility"] == "visible"
    }
    fn modal_change(&mut self, on: bool) {
        self.ui.edit(self.group, |w| {
            w.overrides.insert(
                "visibility".into(),
                if on { "visible" } else { "hidden" }.into(),
            );
        });
        if !on {
            self.browser.cancel();
        }
        let dialog = self.browse_bounds(self.workspace().dialog);
        place(&mut self.ui, self.dialog, dialog);
        self.layout_ui();
        self.ui.set_modal(on.then_some(self.group));
        if on {
            self.ui.set_focus(Some(self.ids[&Keep]), true);
        }
    }
    // Commands run once in event order. Even two Steps in the same
    // callback must advance twice before the next scheduled batch.
    fn transport(&mut self, id: Control) {
        let starting = self.scene.editing() || id == Launch;
        match id {
            Stop => self.scene.stop(),
            Launch => self.scene.play(),
            Step => {
                if self.scene.editing() {
                    self.scene.play();
                }
                if !self.scene.editing() {
                    self.scene.mode = Mode::Paused;
                    match self.scene.tick() {
                        Ok(_) => {
                            self.stepped += 1;
                            self.scene.status = "Single step".into();
                        }
                        Err(e) => self.scene.status = format!("Tick rejected: {e}"),
                    }
                }
            }
            _ => match self.scene.mode {
                Mode::Edit => self.scene.play(),
                Mode::Playing => {
                    self.scene.mode = Mode::Paused;
                    self.scene.status = "Simulation paused".into();
                }
                Mode::Paused => {
                    self.scene.mode = Mode::Playing;
                    self.scene.status = "Simulation resumed".into();
                }
            },
        }
        if !self.scene.editing() && starting {
            self.tab(3);
        }
        if id == Stop {
            self.tab(0);
        }
        if starting {
            self.clock = FixedStepScheduler::new(self.scene.doc.step.frequency_hz, 12).unwrap();
        }
    }
    fn activate(&mut self, id: Control, window: &mut WindowControl<'_>) {
        if !self.scene.editing()
            && matches!(
                id,
                Duplicate
                    | Add
                    | Delete
                    | Apply
                    | Undo
                    | Redo
                    | Revert
                    | Surface
                    | Sensor
                    | New
                    | Open
                    | Save
                    | SaveAs
            )
        {
            self.scene.status = "Stop simulation to edit".into();
            return;
        }
        if self.scene.has_draft() && matches!(id, Delete | Duplicate | Add | Undo | Redo) {
            self.scene.status = "Apply or cancel the object draft first".into();
            return;
        }
        self.placement = None;
        match id {
            Tab(i) => self.tab(i),
            Overlay(i) => {
                self.overlays[i] = !self.overlays[i];
                self.scene.status = "Overlay changed".into();
            }
            Ccd | Kind | Combine | Budget | Warm | Detailed | Parallel | Islands => {
                self.configure(id)
            }
            Impulse => self.scene.impulse(),
            Horizon => {
                self.scene.horizon = match self.scene.horizon {
                    120 => 600,
                    600 => 1200,
                    _ => 120,
                };
                self.scene.invalidate();
            }
            Surface => {
                self.scene.draft.material.restitution =
                    if self.scene.draft.material.restitution == 0. {
                        0.8
                    } else {
                        0.
                    };
                self.scene.status = "Material draft - Apply to commit".into();
                self.scene.invalidate();
            }
            Sensor => {
                self.scene.draft.sensor = !self.scene.draft.sensor;
                self.scene.status = "Sensor draft - Apply to commit".into();
                self.scene.invalidate();
            }
            Play | Step | Stop | Launch => self.transport(id),
            Undo => self.scene.undo(),
            Redo => self.scene.redo(),
            Apply => self.scene.apply(),
            Revert => {
                self.scene
                    .choose(self.scene.selection.clone(), self.scene.selected);
                self.scene.status = "Draft cancelled".into();
            }
            Row(i) => self.focus_row(self.page * 8 + i, false),
            Add => {
                let [x, y, _, _] = self.ui.bounds(self.ids[&Add]).unwrap().bounds();
                self.open_menu([x, y], true);
            }
            Delete => self.scene.remove(),
            Duplicate => self.scene.duplicate(),
            Page => self.page += 1,
            Previous => self.page = self.page.saturating_sub(1),
            Hierarchy => {
                self.expanded = !self.expanded;
                show(&mut self.ui, self.hierarchy, self.expanded);
                self.layout_ui();
            }
            Snap => self.snapping = !self.snapping,
            Grid => {
                self.grid = if self.grid >= 1. {
                    0.125
                } else {
                    self.grid * 2.
                }
            }
            Degrees => {
                self.degrees = match self.degrees as i32 {
                    5 => 15.,
                    15 => 30.,
                    30 => 45.,
                    _ => 5.,
                }
            }
            Frame | Fit => self.frame_objects(id == Fit),
            Browse(cmd) => self.browse(cmd, true, window),
            New | Open | Save | SaveAs | Keep | Leave | Confirm => self.file_action(id, window),
            Theme => {
                let mut candidate = themes(!self.light);
                match candidate.reload(&mut self.ui, true) {
                    Ok(_) => {
                        self.theme = candidate;
                        self.light = !self.light;
                        self.error.clear();
                    }
                    Err(e) => self.error = e,
                }
            }
            Inspect => {
                self.inspect = !self.inspect;
                self.inspected = None;
            }
            Panel => self.toggle_inspector(),
            Tool => {
                let [x, y, _, height] = self.ui.bounds(self.ids[&Tool]).unwrap().bounds();
                self.open_tools([x, y + height + 4.]);
            }
            _ => {}
        }
        if self.field.text() != self.scene.draft.name {
            self.field.reset(&self.scene.draft.name);
        }
        self.log(&format!("{id:?}"));
    }
    fn change(&mut self, p: [f32; 2]) {
        match self.gesture {
            Some(Gesture::Marquee(a, _, extend)) => {
                self.gesture = Some(Gesture::Marquee(a, p, extend))
            }
            Some(Gesture::Place) => self.place_at(self.projection().world(p)),
            Some(Gesture::Angle(_)) => {
                let [left, _, width, _] = self.ui.bounds(self.ids[&Angle]).unwrap().bounds();
                self.scene.draft.pose.angle =
                    f64::from(((p[0] - left) / width.max(1.)).clamp(0., 1.) * 170. - 85.)
                        .to_radians();
                self.scene.invalidate();
            }
            Some(Gesture::Splitter { start, width }) => {
                self.inspector_width = width + start - p[0];
                self.arrange();
                if let Some(panel) = self.workspace().inspector {
                    self.inspector_width = panel.bounds()[2];
                }
            }
            Some(Gesture::Viewport(start)) => {
                let Some(original) = self.scene.original_geometry() else {
                    return;
                };
                let mut pose = original.pose;
                let mut half = original.half;
                if (p[0] - start[0]).hypot(p[1] - start[1]) >= 3. {
                    let grab = self.projection().world(start);
                    let pointer = self.projection().world(p);
                    let [gx, gy] = [grab[0] - pose.position[0], grab[1] - pose.position[1]];
                    let [nx, ny] = [pointer[0] - pose.position[0], pointer[1] - pose.position[1]];
                    match self.mode {
                        ToolMode::Translate => {
                            pose.position =
                                std::array::from_fn(|i| pose.position[i] + pointer[i] - grab[i])
                        }
                        ToolMode::Rotate if nx.hypot(ny) > 0.015 => {
                            let base = if gx.hypot(gy) > 0.015 {
                                gy.atan2(gx)
                            } else {
                                pose.angle
                            };
                            pose.angle = (pose.angle + ny.atan2(nx) - base + std::f64::consts::PI)
                                .rem_euclid(std::f64::consts::TAU)
                                - std::f64::consts::PI;
                        }
                        ToolMode::Resize => {
                            let (sin, cos) = pose.angle.sin_cos();
                            if self.scene.selection.len() == 1 {
                                if original.circle {
                                    half = [(half[0] + nx.hypot(ny) - gx.hypot(gy))
                                        .clamp(0.005, 100.);
                                        2];
                                } else {
                                    half[0] = (half[0] + (nx * cos + ny * sin).abs()
                                        - (gx * cos + gy * sin).abs())
                                    .clamp(0.005, 100.);
                                    half[1] = (half[1] + (ny * cos - nx * sin).abs()
                                        - (gy * cos - gx * sin).abs())
                                    .clamp(0.005, 100.);
                                }
                            }
                        }
                        _ => {}
                    }
                    if self.snapping && !self.alt {
                        match self.mode {
                            ToolMode::Translate => {
                                pose.position = pose.position.map(|v| authoring::snap(v, self.grid))
                            }
                            ToolMode::Rotate => {
                                pose.angle = authoring::snap(pose.angle.to_degrees(), self.degrees)
                                    .to_radians()
                            }
                            ToolMode::Resize if self.scene.selection.len() == 1 => {
                                half = half.map(|v| {
                                    authoring::snap(v, self.grid * 0.5).max(self.grid * 0.5)
                                })
                            }
                            _ => {}
                        }
                    }
                }
                if matches!(self.mode, ToolMode::Translate)
                    && let Some(i) = self.axis
                {
                    pose.position[1 - i] = original.pose.position[1 - i];
                }
                self.scene.preview(pose, half);
            }
            None => {}
        }
    }

    fn cancel_gesture(&mut self) -> bool {
        match self.gesture.take() {
            Some(Gesture::Viewport(_)) => {
                self.scene.cancel_manipulation();
            }
            Some(Gesture::Angle(angle)) => {
                self.scene.draft.pose.angle = angle;
                self.scene.invalidate();
                self.scene.status = "Manipulation cancelled".into();
            }
            Some(Gesture::Splitter { .. } | Gesture::Marquee(..) | Gesture::Place) => {}
            None => return false,
        }
        self.ui.cancel_capture();
        self.log("cancel-gesture");
        true
    }

    fn open_tools(&mut self, at: [f32; 2]) {
        self.open_menu(at, false);
    }
    fn text_focus(&self) -> bool {
        self.ui
            .focus()
            .is_some_and(|id| self.ui.widget(id).is_some_and(|w| w.kind == "field"))
    }
    fn input(&mut self, e: &InputEvent, scale: f64, dpi: f64, window: &mut WindowControl<'_>) {
        if (matches!(
            e,
            InputEvent::Window {
                change: WindowChange::Resized(_) | WindowChange::ScaleFactorChanged(_),
                ..
            }
        ) || matches!(e, InputEvent::Window{state,..} if state.minimized==Some(true))
            || matches!(
                e,
                InputEvent::Key {
                    key: Key::Escape,
                    transition: KeyTransition::Pressed,
                    ..
                }
            ))
            && self.cancel_gesture()
        {
            window.cancel_pointer_drag();
            return;
        }
        if self.modal()
            && matches!(
                e,
                InputEvent::Key {
                    key: Key::Escape,
                    transition: KeyTransition::Pressed,
                    ..
                }
            )
        {
            self.activate(Keep, window);
            return;
        }
        if self.tools.is_open(&self.ui) {
            if let Some(item) = self.tools.input(&mut self.ui, e, scale, dpi) {
                self.choose_tool(item, window);
            }
            if !self.tools.is_open(&self.ui) {
                let _ = self.ui.layout_measured(self.size, &mut self.painter);
                self.log("menu-close");
            }
            return;
        }
        if !self.modal() && (self.number_input(e, window) || self.tabs.keyboard(&mut self.ui, e)) {
            self.layout_ui();
            return;
        }
        if self.file_input(e, window) {
            return;
        }
        if !self.modal() && self.authoring_input(e, scale, window) {
            return;
        }
        if !self.modal()
            && self.gesture.is_none()
            && let InputEvent::Button {
                button: MouseButton::Right,
                pressed: true,
                origin: InputOrigin::Native,
                position: Some(position),
                ..
            } = e
        {
            let at = position.logical.0.map(|v| (v / scale) as f32);
            if let Some(i) = (0..8).find(|&i| self.ui.hit(at) == Some(self.ids[&Row(i)])) {
                self.focus_row(self.page * 8 + i, false);
                self.open_tools(at);
                return;
            }
            if self.ui.hit(at) == Some(self.ids[&Viewport])
                && let Some(id) = self.scene.pick(self.projection().world(at))
            {
                if id != self.scene.selected && self.scene.has_draft() {
                    self.scene.status = "Apply or cancel the object draft first".into();
                    return;
                }
                if id != self.scene.selected {
                    self.scene.select(id);
                    self.field.reset(&self.scene.draft.name);
                }
                self.ui.set_focus(Some(self.ids[&Viewport]), false);
                self.open_tools(at);
                return;
            }
        }
        if !self.modal()
            && self.ui.focus() == Some(self.ids[&Viewport])
            && matches!(e,InputEvent::Key{key:Key::F10,transition:KeyTransition::Pressed,modifiers,..} if modifiers.shift)
        {
            let at = self.projection().project(self.scene.actual().position);
            self.open_tools(at);
            return;
        }
        if !self.modal() && self.gesture.is_none() {
            if let InputEvent::Wheel(w) = e
                && let Some(WheelPosition::AtMessage(p) | WheelPosition::LastMotion(p)) = w.position
            {
                let at = p.logical.0.map(|v| (v / scale) as f32);
                if self.ui.hit(at) == Some(self.ids[&Viewport]) {
                    let dy = match w.delta {
                        WheelDelta::Lines(v) => v[1],
                        WheelDelta::Pixels(v) => v[1] / (32. * dpi),
                    };
                    let clip = self.projection().clip;
                    self.camera.zoom_at(at, clip, self.ui_scale, dy);
                    self.log("zoom");
                    return;
                }
            }
            if self.ui.focus() == Some(self.ids[&Viewport])
                && let InputEvent::Key {
                    key, transition, ..
                } = e
                && *transition != KeyTransition::Released
            {
                match key {
                    Key::ArrowLeft => self.camera.center[0] -= 24. / self.camera.zoom,
                    Key::ArrowRight => self.camera.center[0] += 24. / self.camera.zoom,
                    Key::ArrowUp => self.camera.center[1] += 24. / self.camera.zoom,
                    Key::ArrowDown => self.camera.center[1] -= 24. / self.camera.zoom,
                    Key::Home => self.camera = Camera::default(),
                    _ => {}
                }
                if matches!(
                    key,
                    Key::Home | Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
                ) {
                    self.log("camera");
                }
            }
        }
        if self.inspect
            && !self.modal()
            && let InputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
                origin: InputOrigin::Native,
                position: Some(position),
                ..
            } = e
            && let Some(id) = self.ui.hit(position.logical.0.map(|v| (v / scale) as f32))
            && id != self.ids[&Inspect]
            && id != self.ids[&Panel]
            && id != self.ids[&Splitter]
        {
            self.inspected = Some(id);
            self.log("inspect-pick");
            return;
        }

        if self.scene.editing() && self.ui.focus() == Some(self.ids[&NumericAngle]) && !self.modal()
        {
            if let InputEvent::Key {
                key,
                transition: KeyTransition::Pressed,
                ..
            } = e
            {
                match key {
                    Key::Enter => {
                        self.submit_numeric_angle();
                        return;
                    }
                    Key::Escape => {
                        self.reset_numeric();
                        self.scene.status = "Rotation draft cancelled".into();
                        return;
                    }
                    _ => {}
                }
            }
            match self.numeric_angle.handle(e, window) {
                Ok(true) => return,
                Err(error) => {
                    self.error = error.to_string();
                    return;
                }
                _ => {}
            }
        }
        if self.scene.editing() && self.ui.focus() == Some(self.ids[&Name]) && !self.modal() {
            if matches!(
                e,
                InputEvent::Key {
                    key: Key::Enter,
                    transition: KeyTransition::Pressed,
                    ..
                }
            ) {
                self.activate(Apply, window);
                return;
            }
            match self.field.handle(e, window) {
                Ok(true) => {
                    self.scene.draft.name = self.field.text().into();
                    self.scene.status = "Name draft - Enter to commit".into();
                    self.log("name");
                    return;
                }
                Err(e) => {
                    self.error = e.to_string();
                    return;
                }
                _ => {}
            }
        }
        if !self.modal()
            && !self.text_focus()
            && let InputEvent::Key {
                key,
                transition: KeyTransition::Pressed,
                modifiers,
                ..
            } = e
        {
            let command = modifiers.control || modifiers.super_key;
            match key {
                Key::I if !command && !modifiers.alt => {
                    self.activate(Panel, window);
                    return;
                }
                Key::ArrowLeft | Key::ArrowRight
                    if self.ui.focus() == Some(self.ids[&Splitter]) =>
                {
                    self.inspector_width += if *key == Key::ArrowLeft { 24. } else { -24. };
                    self.arrange();
                    if let Some(panel) = self.workspace().inspector {
                        self.inspector_width = panel.bounds()[2];
                    }
                    return;
                }
                Key::Z | Key::Y if command => {
                    if self.cancel_gesture() {
                        window.cancel_pointer_drag();
                    }
                    self.activate(
                        if *key == Key::Y || modifiers.shift {
                            Redo
                        } else {
                            Undo
                        },
                        window,
                    );
                    return;
                }
                Key::Digit1 | Key::Digit2 | Key::Digit3 if !command && !modifiers.alt => {
                    if self.cancel_gesture() {
                        window.cancel_pointer_drag();
                    }
                    self.mode = match key {
                        Key::Digit1 => ToolMode::Translate,
                        Key::Digit2 => ToolMode::Rotate,
                        _ => ToolMode::Resize,
                    };
                    self.log("tool-shortcut");
                    return;
                }
                _ => {}
            }
        }
        if !self.modal()
            && self.ui.focus() == Some(self.ids[&Angle])
            && let InputEvent::Key {
                key: key @ (Key::ArrowLeft | Key::ArrowRight),
                transition,
                ..
            } = e
            && *transition != KeyTransition::Released
        {
            self.scene.draft.pose.angle = (self.scene.draft.pose.angle
                + if *key == Key::ArrowLeft { -0.02 } else { 0.02 })
            .clamp(-1.49, 1.49);
            self.scene.invalidate();
        }
        if self.scrollbar.keyboard(&mut self.ui, e) {
            self.layout_ui();
            return;
        }
        let Some(action) = self.ui.route_scaled(e, scale, dpi) else {
            return;
        };
        if self.scrollbar.route(&mut self.ui, action)
            || matches!(action, Action::Scroll(_) | Action::Focus(_))
        {
            self.layout_ui();
            return;
        }
        let wid = match action {
            Action::Press(i, _)
            | Action::Drag(i, _)
            | Action::Activate(i)
            | Action::Cancel(i)
            | Action::Release(i) => i,
            _ => return,
        };
        let Some(id) = self.ids.iter().find_map(|(k, v)| (*v == wid).then_some(*k)) else {
            return;
        };
        match action {
            Action::Press(_, _) if matches!(id, Browse(browser::Command::Item(_))) => {
                if let Browse(browser::Command::Item(i)) = id {
                    self.browser.item_press(i);
                }
            }
            Action::Press(_, _) if matches!(id, Row(_)) => {
                if let Row(i) = id {
                    self.row_selection
                        .press(self.row_keys().get(self.page * 8 + i).copied());
                }
            }
            Action::Press(_, p) if id == Splitter => {
                if let Some(panel) = self.workspace().inspector {
                    self.gesture = Some(Gesture::Splitter {
                        start: p[0],
                        width: panel.bounds()[2],
                    });
                }
            }
            Action::Press(_, p) if id == Viewport => {
                let extend = matches!(e,InputEvent::Button{modifiers,..} if modifiers.shift||modifiers.control);
                let at = self.projection().world(p);
                if self.scene.has_draft()
                    && (extend
                        || self.scene.pick(at) != Some(self.scene.selected)
                        || matches!(self.mode, ToolMode::Select))
                {
                    self.scene.status = "Apply or cancel the object draft first".into();
                    return;
                }
                if self.placement.is_some() {
                    self.place_at(at);
                    self.gesture = Some(Gesture::Place);
                } else if let Some(i) = self.scene.pick(at) {
                    if extend {
                        self.scene.toggle(i);
                    } else if !self.scene.selection.contains(&i)
                        || matches!(self.mode, ToolMode::Select)
                    {
                        self.scene.select(i);
                    }
                    self.field.reset(&self.scene.draft.name);
                    self.scene.status = format!("{} selected", self.scene.selection.len());
                    if !self.scene.editing() {
                        self.log("runtime-pick");
                        return;
                    }
                    if !extend && !matches!(self.mode, ToolMode::Select) {
                        if matches!(self.mode, ToolMode::Resize) && self.scene.selection.len() > 1 {
                            self.scene.status = "Resize one object at a time".into();
                            return;
                        }
                        self.axis = None;
                        self.scene.begin_manipulation(self.mode);
                        self.gesture = Some(Gesture::Viewport(p));
                    }
                    self.log("pick");
                } else {
                    self.gesture = Some(Gesture::Marquee(p, p, extend));
                }
            }
            Action::Press(_, p) if id == Angle => {
                self.gesture = Some(Gesture::Angle(self.scene.draft.pose.angle));
                self.change(p);
            }
            Action::Press(_, p) | Action::Drag(_, p)
                if matches!(
                    id,
                    Number(_)
                        | Name
                        | NumericAngle
                        | Filter
                        | FilePath
                        | Browse(browser::Command::Search)
                ) =>
            {
                let buffer = if let Number(prop) = id {
                    self.numbers.get_mut(&prop).unwrap()
                } else if id == Browse(browser::Command::Search) {
                    &mut self.browser.search
                } else if id == FilePath {
                    &mut self.path_field
                } else if id == Filter {
                    &mut self.filter
                } else if id == Name {
                    &mut self.field
                } else {
                    &mut self.numeric_angle
                };
                let byte = self.painter.field_byte_at(&self.ui, wid, buffer, p);
                buffer.select_to(byte, matches!(action, Action::Drag(..)));
            }
            Action::Drag(_, p) => self.change(p),
            Action::Activate(_) if id == Viewport => {
                if let InputEvent::Button {
                    position: Some(position),
                    origin: InputOrigin::Native,
                    ..
                } = e
                {
                    self.change(position.logical.0.map(|v| (v / scale) as f32));
                    match self.gesture.take() {
                        Some(Gesture::Marquee(a, b, extend)) => {
                            let cam = self.projection();
                            self.scene.marquee(cam.world(a), cam.world(b), extend);
                            self.log("marquee");
                        }
                        Some(Gesture::Place) => {
                            if let Some(o) = self.pending_object() {
                                let rev = self.scene.revision;
                                self.scene.insert(vec![o]);
                                if self.scene.revision != rev {
                                    self.placement = None;
                                }
                                self.log("place");
                            }
                        }
                        _ => {}
                    }
                    self.field.reset(&self.scene.draft.name);
                    if let Some(outcome) = self.scene.finish_manipulation() {
                        self.log(outcome);
                    }
                }
            }
            Action::Activate(_) => {
                self.gesture = None;
                if let Browse(cmd) = id {
                    self.browse(cmd, matches!(e, InputEvent::Key { .. }), window);
                } else if let Row(i) = id {
                    let Some(&key) = self.row_keys().get(self.page * 8 + i) else {
                        return;
                    };
                    if !self
                        .row_selection
                        .activate(key, matches!(e, InputEvent::Key { .. }))
                    {
                        return;
                    }
                    self.focus_row(self.page*8+i,matches!(e,InputEvent::Button{modifiers,..}if modifiers.control||modifiers.shift));
                } else {
                    self.activate(id, window);
                }
            }
            Action::Release(_) | Action::Cancel(_) => {
                self.cancel_gesture();
            }
            _ => {}
        }
    }
    fn submit_numeric_angle(&mut self) {
        let angle = match self.numeric_angle.number(-180.0..=180.0) {
            Ok(angle) => angle.to_radians(),
            Err(error) => {
                self.scene.status = format!("Rotation draft: {error}");
                return;
            }
        };
        if self.scene.has_draft() {
            self.scene.draft.pose.angle = angle;
            self.scene.invalidate();
            self.scene.status = "Primary rotation staged - Apply to commit together".into();
        } else {
            let mut pose = self.scene.actual();
            pose.angle = angle;
            self.scene.begin_manipulation(ToolMode::Rotate);
            self.scene.preview(pose, self.scene.draft.half);
            if let Some(outcome) = self.scene.finish_manipulation() {
                self.log(outcome);
            }
        }
        self.reset_numeric();
    }

    fn reset_numeric(&mut self) {
        let angle = if self.scene.editing() {
            self.scene.draft.pose.angle
        } else {
            self.scene.actual().angle
        };
        let text = format!("{:.1}", angle.to_degrees());
        if self.numeric_angle.text() != text {
            self.numeric_angle.reset(&text);
        }
    }
    fn update_labels(&mut self) {
        let browsing = self.browsing();
        if browsing {
            self.browser.poll(&mut self.ui, &self.ids);
        }
        self.refresh_numbers();
        if self.tabs.selected() == Some(self.ids[&Tab(3)]) {
            self.ui.set_label(self.stats, &self.diagnostics());
        }
        if self.ui.focus() != Some(self.ids[&NumericAngle]) {
            self.reset_numeric();
        }
        let keys = self.row_keys();
        let pages = keys.len().div_ceil(8).max(1);
        self.page = self.page.min(pages - 1);
        let s = &self.scene;
        self.ui.set_label(
            self.title,
            &format!(
                "Studio   /   {}{}    {}",
                self.files
                    .current
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or(&s.doc.title),
                if s.doc != s.initial { " *" } else { "" },
                if s.has_draft() { "(draft)" } else { "" }
            ),
        );
        for (&id, &wid) in &self.ids {
            if matches!(id, Browse(_)) && !browsing {
                continue;
            }
            let disabled = match id {
                Browse(cmd) => self.browser.disabled(cmd),
                Impulse => {
                    s.editing()
                        || s.selection.is_empty()
                        || s.draft.kind != physics::BodyKind::Dynamic
                }
                Horizon => !s.editing(),
                Number(p) => p.disabled(s),
                Kind => !s.editing() || s.selection.is_empty(),
                Ccd => {
                    !s.editing()
                        || s.selection.is_empty()
                        || s.draft.kind != physics::BodyKind::Dynamic
                }
                Combine | Budget | Detailed | Parallel | Islands | Warm => !s.editing(),
                Overlay(3 | 4) => !s.doc.detailed,
                Overlay(6) => !s.doc.detailed || !s.doc.execution.velocity_islands,
                Stop | Launch => s.editing(),
                Name | NumericAngle | Angle | Sensor | Surface | Apply | Revert | Delete => {
                    !s.editing() || !s.doc.objects.contains_key(&s.selected)
                }
                Duplicate => !s.editing() || s.selection.is_empty(),
                Previous => self.page == 0,
                Page => self.page + 1 >= pages,
                Row(i) => self.page * 8 + i >= keys.len(),
                Add | Undo | Redo | New | Open | Save | SaveAs => !s.editing(),
                _ => false,
            };
            if self.ui.widget(wid).unwrap().disabled != disabled {
                self.ui.edit(wid, |w| w.disabled = disabled);
            }
            let title = match id {
                Tab(i) => ["Scene", "Object", "World", "Debug"][i],
                Number(p) => self.numbers[&p].text(),
                Kind => &format!("{:?}", s.draft.kind),
                Ccd => {
                    if s.draft.ccd {
                        "CCD on"
                    } else {
                        "CCD off"
                    }
                }
                Combine => &format!("Restitution   {:?}", s.doc.combine),
                Budget => &format!("CCD   {:?}", s.doc.ccd.advancement),
                Detailed => &format!("Detail   {}", s.doc.detailed),
                Parallel => &format!("Parallel geometry   {}", s.doc.execution.angular_geometry),
                Islands => &format!("Parallel islands   {}", s.doc.execution.velocity_islands),
                Warm => &format!("Warm start   {}", s.doc.step.warm_start),
                Overlay(i) => &format!(
                    "{} {}",
                    if self.overlays[i] { "[x]" } else { "[ ]" },
                    [
                        "Centers +",
                        "Velocity x 0.2 s",
                        "Collider outlines",
                        "Contact points + normals",
                        "Normal impulse (1 m/Ns)",
                        "CCD impacts (X)",
                        "Island connections"
                    ][i]
                ),
                Play => match s.mode {
                    Mode::Edit => "Play",
                    Mode::Paused => "Resume",
                    Mode::Playing => "Pause",
                },
                Step => "Step",
                Launch => "Restart",
                Stop => "Stop",
                Undo => "Undo",
                Redo => "Redo",
                Row(i) => &keys
                    .get(self.page * 8 + i)
                    .map(|id| {
                        let o = &s.doc.objects[id];
                        format!(
                            "{} {} {} {}  {}",
                            if s.selection.contains(id) {
                                "[x]"
                            } else {
                                "[ ]"
                            },
                            if o.circle { "Circle" } else { "Box" },
                            match o.kind {
                                physics::BodyKind::Dynamic => "D",
                                physics::BodyKind::Static => "S",
                                physics::BodyKind::Kinematic => "K",
                            },
                            if o.sensor { "sensor" } else { "" },
                            o.name
                        )
                    })
                    .unwrap_or_default(),
                Hierarchy => &format!(
                    "{} Scene   {}/{} selected",
                    if self.expanded { "-" } else { "+" },
                    s.selection.len(),
                    s.doc.objects.len()
                ),
                Filter => self.filter.text(),
                Previous => "Previous",
                Page => &format!("Next {}/{}", self.page + 1, pages),
                Duplicate => "Copy",
                Snap => {
                    if self.snapping {
                        "Snap on"
                    } else {
                        "Snap off"
                    }
                }
                Grid => &format!("{} m", self.grid),
                Degrees => &format!("{} deg", self.degrees),
                Frame => "Frame (F)",
                Fit => "Fit all",
                Impulse => "Runtime: +3 N s upward",
                Horizon => &format!("Prediction   {} ticks", s.horizon),
                Surface => &format!("Bounce {}", s.draft.material.restitution),
                Sensor => {
                    if s.draft.sensor {
                        "Sensor   on"
                    } else {
                        "Sensor   off"
                    }
                }
                Add => "Add",
                Delete => "Remove",

                Name => &s.draft.name,
                NumericAngle => self.numeric_angle.text(),
                Angle => &format!("{:.1} deg", s.draft.pose.angle.to_degrees()),
                Apply => "Apply",
                Revert => "Cancel edit",
                Keep => "Cancel",
                Leave => "Discard",
                Confirm => match self.files.prompt {
                    files::Prompt::OpenPath => "Open",
                    files::Prompt::Overwrite => "Replace",
                    _ => "Save",
                },
                New => "New",
                Open => "Open",
                Save => "Save",
                SaveAs => "Save as",
                FilePath => self.path_field.text(),
                Browse(cmd) => &self.browser.label(cmd),
                Viewport => "",
                Splitter => "|",
                Panel => {
                    if self.inspector_visible() {
                        "Hide inspector"
                    } else {
                        "Show inspector"
                    }
                }
                Theme => {
                    if self.light {
                        "Dark theme"
                    } else {
                        "Light theme"
                    }
                }
                Inspect => {
                    if self.inspect {
                        "Exit inspector"
                    } else {
                        "Inspect"
                    }
                }
                Tool => &format!("Tool   {:?}", self.mode),
            };
            self.ui.set_label(wid, title);
        }
        self.ui.set_label(
            self.angle_label,
            &if s.original_geometry().is_some() {
                format!(
                    "x {:.2}  y {:.2}  w {:.2}",
                    s.draft.pose.position[0],
                    s.draft.pose.position[1],
                    2. * s.draft.half[0]
                )
            } else if s.actual().angle != s.draft.pose.angle {
                "Committed angle".into()
            } else {
                if s.selection.is_empty() {
                    "Select an object".into()
                } else {
                    format!("Primary #{}   {} selected", s.selected, s.selection.len())
                }
            },
        );
        self.ui.set_label(
            self.status,
            &format!(
                "{} Hz  |  {:?}  |  tick {}  |  {}  |  History {}",
                s.doc.step.frequency_hz,
                s.mode,
                s.active().world.completed_ticks(),
                if self.error.is_empty() {
                    &s.status
                } else {
                    &self.error
                },
                s.history()
            ),
        );
        let desc = if self.inspect {
            self.inspected
                .or(self.ui.hover())
                .and_then(|id| {
                    self.ui.widget(id).map(|w| {
                        format!(
                            "{}  #{}\n{} rules | pad {:?} | border {}\n{:?}",
                            w.kind,
                            w.name,
                            self.ui.matched(id).unwrap().len(),
                            self.ui.computed(id).unwrap().padding,
                            self.ui.computed(id).unwrap().border,
                            self.ui.clipped(id).unwrap().bounds()
                        )
                    })
                })
                .unwrap_or_default()
        } else if !s.editing() {
            "Runtime - see Debug".into()
        } else if let Some(id) = s.target() {
            format!(
                "{}: {}\nv {:?}   {:.2} s",
                s.prediction_status(),
                s.doc.objects[&id].name,
                s.predicted_object(id).velocity.linear,
                s.horizon as f64 / s.doc.step.frequency_hz as f64
            )
        } else {
            "No dynamic target".into()
        };
        self.ui.set_label(self.detail, &desc);
        let label = if self.placement.is_some() {
            "Place with click   /   Esc cancels".into()
        } else if !s.editing() {
            format!(
                "Runtime   /   {} bodies   /   {} contacts",
                s.doc.objects.len(),
                s.stats.last.detected.physical_manifolds
            )
        } else if let Some(id) = s.target() {
            let o = s.predicted_object(id);
            format!(
                "Path #{id}  {:.16}   /   {:.2}, {:.2} m/s   /   {} ticks",
                o.name, o.velocity.linear[0], o.velocity.linear[1], s.horizon
            )
        } else {
            "No dynamic target".into()
        };
        self.ui.set_label(self.legend, &label);
    }
    fn canvas(&self, mut d: DrawLayer2d<'_>) {
        let cam = self.projection();
        let clip = cam.clip;
        let [x, y, w, h] = clip.bounds();
        if w <= 0. || h <= 0. {
            return;
        }
        d.set_transform(Transform2d::new([0.; 2], 0., self.ui_scale).unwrap());
        d.fill_rectangle(x, y, w, h, rgb(0.049, 0.072, 0.091));
        let min = cam.world([x, y + h]);
        let max = cam.world([x + w, y]);
        let unit = if self.snapping { self.grid } else { 1. };
        let step = unit
            * ((max[0] - min[0]).max(max[1] - min[1]) / (160. * unit))
                .ceil()
                .max(1.);
        for axis in 0..2 {
            let first = (min[axis] / step).ceil();
            let last = (max[axis] / step).floor();
            for i in 0..((last - first + 1.).clamp(0., 161.) as usize) {
                let world = (first + i as f64) * step;
                if axis == 0 {
                    let [sx, _] = cam.project([world, 0.]);
                    line(&mut d, clip, [sx, y], [sx, y + h], 1., slate());
                } else {
                    let [_, sy] = cam.project([0., world]);
                    line(&mut d, clip, [x, sy], [x + w, sy], 1., slate());
                }
            }
        }
        let s = &self.scene;
        for (&i, o) in &s.doc.objects {
            let state = s.state(i);
            let color = if s.selection.contains(&i) {
                paper()
            } else if o.sensor {
                rgb(0.28, 0.85, 0.53)
            } else if o.kind == physics::BodyKind::Dynamic {
                gold()
            } else {
                rgb(0.39, 0.58, 0.64)
            };
            if o.circle {
                disc(
                    &mut d,
                    clip,
                    cam.project(state.pose.position),
                    (o.half[0] * self.camera.zoom / self.ui_scale) as f32,
                    color,
                );
            } else {
                geom(&mut d, cam, state.pose, o.half, color, !o.sensor);
            }
        }
        for p in s.path.iter().step_by(7) {
            let [x, y] = cam.project(p.position);
            disc(&mut d, clip, [x, y], 1.7 / self.ui_scale as f32, gold());
        }
        self.draw_diagnostics(&mut d);
        let mut outline = |o: &scene::Object| {
            if o.circle {
                let r = o.half[0];
                let point = |n: usize| {
                    let (sy, cx) = (std::f64::consts::TAU * n as f64 / 32.).sin_cos();
                    cam.project([o.pose.position[0] + cx * r, o.pose.position[1] + sy * r])
                };
                for n in (0..32).step_by(2) {
                    line(&mut d, clip, point(n), point(n + 1), 2., gold());
                }
            } else {
                geom(&mut d, cam, o.pose, o.half, gold(), false);
            }
        };
        if let Some(o) = self.pending_object() {
            outline(&o);
        }
        if s.editing() && s.has_draft() {
            for &id in &s.selection {
                outline(&s.proposal(id));
            }
        }
        if let Some(Gesture::Marquee([a, b], [c, e], _)) = self.gesture {
            let pts = [[a, b], [a, e], [c, e], [c, b]];
            for i in 0..4 {
                line(&mut d, clip, pts[i], pts[(i + 1) % 4], 2., gold());
            }
        }
        if s.editing() && s.selection.contains(&s.selected) {
            let o = &s.doc.objects[&s.selected];
            let p = o.pose;
            let (sy, cx) = p.angle.sin_cos();
            let start = cam.project(p.position);
            let [u, v] = match self.mode {
                ToolMode::Translate => [0., 0.],
                ToolMode::Rotate => [o.half[0] * 0.85, 0.],
                ToolMode::Resize => [
                    o.half[0] * 0.95,
                    if o.circle { 0. } else { o.half[1] * 0.95 },
                ],
                ToolMode::Select => return,
            };
            let end = cam.project([
                p.position[0] + cx * u - sy * v,
                p.position[1] + sy * u + cx * v,
            ]);
            line(&mut d, clip, start, end, 2., slate());
            disc(&mut d, clip, end, 5., slate());
            disc(&mut d, clip, end, 3., gold());
        }
    }
}
pub fn launch(
    mut window: WindowConfig,
    args: impl Iterator<Item = std::ffi::OsString>,
    lab: bool,
) -> ExitCode {
    let mut trace = false;
    let mut watch = false;
    let mut prefs = preferences::Preferences::read();
    let mut window_start = if prefs.maximized {
        WindowStart::Maximized
    } else {
        WindowStart::Windowed
    };
    let mut ui_scale = prefs.scale;
    for arg in args {
        if arg == "--trace" {
            trace = true;
        } else if arg == "--watch" {
            watch = true;
        } else if arg == "--windowed" {
            window_start = WindowStart::Windowed;
        } else if let Some(scale) = arg.to_str().and_then(|arg| arg.strip_prefix("--ui-scale=")) {
            let Ok(value) = scale.parse::<f64>() else {
                eprintln!("UI scale must be in the range 0.75 to 2.0");
                return ExitCode::FAILURE;
            };
            if !(0.75..=2.).contains(&value) {
                eprintln!("UI scale must be in the range 0.75 to 2.0");
                return ExitCode::FAILURE;
            }
            ui_scale = value;
        } else {
            eprintln!(
                "Use --studio [--windowed] [--ui-scale=1.25] or --ui-lab, with optional --watch and --trace"
            );
            return ExitCode::FAILURE;
        }
    }
    if lab {
        return self::lab::run(window, watch, trace);
    }
    window.title = "Gamorama Studio".into();
    [window.width, window.height] = prefs.size;
    let mut a = Studio::new(trace, watch, ui_scale);
    prefs.apply(&mut a);
    a.browser.prefs(&prefs.path);
    let mut metrics_before = None;
    let mut presented_metrics = None;
    let mut experiment = experiment::Experiment::open();
    let mut previous = std::time::Instant::now();
    crate::exit_with(run_presented_interactive_with_start(
        window,
        Default::default(),
        window_start,
        move |elapsed, input, frame, control| {
            let start = std::time::Instant::now();
            let interval = start.duration_since(previous);
            previous = start;
            a.callback_ms = interval.as_secs_f64() * 1000.;
            if trace && let Some(presented) = frame.last_presented() {
                let metrics = presented.mapping.metrics();
                if presented_metrics != Some(metrics) {
                    presented_metrics = Some(metrics);
                    println!(
                        "studio-presented,{:?},{},{}",
                        metrics.physical_size(),
                        metrics.scale_factor(),
                        presented.identity.frame_id.0
                    );
                }
            }
            let scale = a.ui_scale;
            if let Some(metrics) = frame.metrics()
                && metrics_before != Some(metrics)
            {
                if a.cancel_gesture() {
                    control.cancel_pointer_drag();
                }
                a.tools.close(&mut a.ui);
                a.size = metrics.logical_size().map(|v| (v / scale) as f32);
                a.arrange();
                a.log_layout(metrics.physical_size(), metrics.scale_factor());
                metrics_before = Some(metrics);
            }
            if let Some(run) = &mut experiment
                && !run.advance(&mut a, control)
            {
                return;
            }
            let dpi = metrics_before.map_or(1., |m| m.scale_factor());
            if a.watch {
                match a.theme.reload(&mut a.ui, false) {
                    Ok(true) => {
                        if a.cancel_gesture() {
                            control.cancel_pointer_drag();
                        }
                        a.error.clear();
                        a.log("reload");
                    }
                    Err(e) if e != a.error => {
                        a.error = e;
                        a.log("invalid-stylesheet");
                    }
                    _ => {}
                }
            }
            a.layout_ui();
            let lost = input.diagnostics().dropped_events > 0;
            if lost {
                a.ui.cancel_capture();
                if a.cancel_gesture() {
                    control.cancel_pointer_drag();
                }
                a.error = "Input overflow".into();
            }
            let mut handled_close = None;
            for e in input.events() {
                if trace
                    && let InputEvent::Key {
                        key: Key::ArrowDown | Key::Enter,
                        transition,
                        ..
                    } = e
                {
                    println!("studio-navigation,{transition:?}");
                }
                if trace
                    && matches!(
                        e,
                        InputEvent::Button { .. }
                            | InputEvent::CaptureChanged(_)
                            | InputEvent::Window { .. }
                    )
                {
                    println!("studio,input,{e:?}");
                }
                if !lost
                    || matches!(
                        e,
                        InputEvent::CloseRequested(_) | InputEvent::FocusChanged(_)
                    )
                {
                    let inspector_before = (
                        a.inspector_width,
                        a.inspector_visible(),
                        a.ui.scroll_offset(a.inspector),
                        a.modal(),
                        a.tabs.selected(),
                    );
                    prefs.observe(e);
                    if let InputEvent::CloseRequested(request) = e {
                        a.dispatch_close(Some(request.id), &mut handled_close, control, &prefs);
                    } else {
                        a.input(e, scale, dpi, control);
                    }
                    if trace
                        && matches!(
                            e,
                            InputEvent::PointerMoved(_)
                                | InputEvent::Button { .. }
                                | InputEvent::Key { .. }
                                | InputEvent::Wheel(_)
                        )
                    {
                        let name = |id: Option<WidgetId>| {
                            id.and_then(|i| a.ui.widget(i))
                                .map(|w| w.name.as_str())
                                .unwrap_or("-")
                        };
                        println!(
                            "studio-route,hover={},focus={},capture={}",
                            name(a.ui.hover()),
                            name(a.ui.focus()),
                            name(a.ui.capture())
                        );
                    }
                    if trace
                        && let Some(metrics) = metrics_before
                        && inspector_before
                            != (
                                a.inspector_width,
                                a.inspector_visible(),
                                a.ui.scroll_offset(a.inspector),
                                a.modal(),
                                a.tabs.selected(),
                            )
                    {
                        a.log_layout(metrics.physical_size(), dpi);
                    }
                }
            }
            // The ordered notification can be lost while the runner still
            // holds the request and will act on it after this update.
            a.dispatch_close(None, &mut handled_close, control, &prefs);
            if a.gesture.is_some() && a.ui.capture().is_none() {
                a.cancel_gesture();
            }
            control.set_text_input_enabled(a.text_focus());
            let routed = std::time::Instant::now();
            if let Some(run) = &mut experiment {
                run.predict(&mut a)
            } else {
                a.scene.predict();
            }
            let predicted = std::time::Instant::now();
            a.clock.set_paused(a.scene.mode != Mode::Playing);
            let (report, failure) = a
                .clock
                .execute(elapsed, false, || a.scene.tick().map(|_| ()))
                .unwrap();
            let completed = usize::from(report.completed) + std::mem::take(&mut a.stepped);
            if trace
                && input
                    .events()
                    .iter()
                    .any(|e| matches!(e, InputEvent::Button { .. }))
            {
                println!(
                    "studio,schedule,ticks={},applies={},history={}",
                    completed,
                    a.scene.applies,
                    a.scene.history()
                );
            }
            if let Some(e) = failure {
                a.scene.mode = Mode::Paused;
                a.scene.status = format!("Tick rejected: {e}");
                if experiment.is_some() {
                    println!("rejection,{e}");
                }
                a.clock.set_paused(true);
            }
            let stepped = std::time::Instant::now();
            a.update_labels();
            let labeled = std::time::Instant::now();
            a.layout_ui();
            if a.browsing() {
                a.browser.restore_focus(&mut a.ui, &a.ids);
            }
            let tooltip_target = if a.gesture.is_none() && a.ui.modal().is_none() {
                a.ui.hover().and_then(|id| {
                    [
                        (
                            a.ids[&Tool],
                            "Select (0), Move (1), Rotate (2), Resize (3).",
                        ),
                        (a.ids[&Add], "Choose a preset, then click the viewport."),
                        (a.ids[&Play], "Run or pause a temporary simulation."),
                        (a.ids[&Save], "Save scene (Ctrl+S)."),
                        (a.ids[&Snap], "Snap (G). Hold Alt to bypass."),
                        (a.ids[&Duplicate], "Duplicate selected objects (Ctrl+D)."),
                        (a.ids[&Undo], "Undo the last scene edit (Ctrl+Z)."),
                        (a.ids[&Redo], "Redo the last undone edit (Ctrl+Y)."),
                    ]
                    .into_iter()
                    .find(|(target, _)| *target == id)
                })
            } else {
                None
            };
            if a.tooltip
                .update(&mut a.ui, std::time::Instant::now(), tooltip_target, a.size)
            {
                a.layout_ui();
            }
            let drawn = std::time::Instant::now();
            for &id in a.ui.order() {
                if id == a.ids[&Viewport] {
                    let before = std::time::Instant::now();
                    a.canvas(frame.overlay());
                    if let Some(run) = &mut experiment {
                        run.canvas = before.elapsed().as_nanos();
                    }
                    if trace {
                        println!(
                            "studio-canvas,{},{},{},{}",
                            a.scene.doc.objects.len(),
                            a.overlays.iter().filter(|&&v| v).count(),
                            before.elapsed().as_nanos(),
                            interval.as_nanos()
                        );
                    }
                } else {
                    let mut d = frame.overlay();
                    d.set_transform(Transform2d::new([0.; 2], 0., scale).unwrap());
                    if let Some((_, buf)) =
                        a.numbers.iter().find(|(p, _)| a.ids[&Number(**p)] == id)
                    {
                        a.painter.paint_field(&a.ui, id, &mut d, buf);
                    } else if id == a.ids[&Browse(browser::Command::Search)] {
                        a.painter.paint_field(&a.ui, id, &mut d, &a.browser.search);
                    } else if id == a.ids[&FilePath] {
                        a.painter.paint_field(&a.ui, id, &mut d, &a.path_field);
                    } else if id == a.ids[&Filter] {
                        a.painter.paint_field(&a.ui, id, &mut d, &a.filter);
                    } else if id == a.ids[&Name] {
                        a.painter.paint_field(&a.ui, id, &mut d, &a.field);
                    } else if id == a.ids[&NumericAngle] {
                        a.painter.paint_field(&a.ui, id, &mut d, &a.numeric_angle);
                    } else {
                        a.painter.paint_widget(&a.ui, id, &mut d);
                    }
                }
            }
            if a.inspect
                && a.ui.modal().is_none()
                && let Some(id) = a.inspected
            {
                let mut d = frame.overlay();
                d.set_transform(Transform2d::new([0.; 2], 0., scale).unwrap());
                for (bounds, color) in [
                    (a.ui.bounds(id), paper()),
                    (a.ui.content_bounds(id), gold()),
                    (a.ui.clipped(id), rgb(0.25, 0.83, 0.91)),
                ] {
                    if let Some(bounds) = bounds {
                        let [x, y, w, h] = bounds.bounds();
                        let edges = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
                        for i in 0..4 {
                            d.draw_line(edges[i], edges[(i + 1) % 4], 1.2, color);
                        }
                    }
                }
            }
            if let Some(run) = &experiment {
                run.record(
                    &a,
                    &report,
                    [
                        interval.as_nanos(),
                        routed.duration_since(start).as_nanos(),
                        predicted.duration_since(routed).as_nanos(),
                        stepped.duration_since(predicted).as_nanos(),
                        labeled.duration_since(stepped).as_nanos(),
                        drawn.duration_since(labeled).as_nanos(),
                        drawn.elapsed().as_nanos(),
                        start.elapsed().as_nanos(),
                    ],
                );
            }
            if trace {
                println!(
                    "studio-time,{},{},{},{},{},{},{}",
                    completed,
                    interval.as_nanos(),
                    routed.duration_since(start).as_nanos(),
                    predicted.duration_since(routed).as_nanos(),
                    stepped.duration_since(predicted).as_nanos(),
                    drawn.duration_since(stepped).as_nanos(),
                    drawn.elapsed().as_nanos()
                );
            }
        },
    ))
}

#[cfg(test)]
mod workspace_tests {
    use super::*;

    #[test]
    fn viewport_cancel_clears_capture_and_restores_prior_draft() {
        use gamorama5000_engine::{
            PointerLocation,
            viewport::{PhysicalPoint, WindowMetrics},
        };

        let mut studio = Studio::new(false, false, 1.);
        studio.size = [1200., 720.];
        studio.arrange();
        let viewport = studio.ids[&Viewport];
        let [x, y, width, height] = studio.ui.bounds(viewport).unwrap().bounds();
        let at = [x + width / 2., y + height / 2.];
        let position = PointerLocation::from_physical(
            PhysicalPoint(at.map(f64::from)),
            WindowMetrics::new([1200, 720], 1.).unwrap(),
        );
        assert!(matches!(
            studio.ui.route_scaled(
                &InputEvent::Button {
                    button: MouseButton::Left,
                    pressed: true,
                    position,
                    modifiers: Default::default(),
                    origin: InputOrigin::Native,
                },
                1.,
                1.,
            ),
            Some(Action::Press(id, _)) if id == viewport
        ));
        assert_eq!(studio.ui.capture(), Some(viewport));
        let document = studio.scene.doc.clone();
        studio.scene.draft.pose.angle = 0.3;
        let prior = studio.scene.draft.clone();
        studio.scene.begin_manipulation(ToolMode::Translate);
        studio.gesture = Some(Gesture::Viewport(at));
        assert!(matches!(
            studio.ui.route_scaled(&InputEvent::CaptureChanged(gamorama5000_engine::CaptureChange::Lost), 1., 1.),
            Some(Action::Cancel(id)) if id == viewport
        ));
        assert!(studio.cancel_gesture());
        assert!(studio.gesture.is_none());
        assert!(studio.ui.capture().is_none());
        assert_eq!(studio.scene.draft, prior);
        assert_eq!(studio.scene.doc, document);
        assert_eq!(studio.scene.history(), 0);
    }

    #[test]
    fn numeric_angle_stages_with_sensor_for_apply_cancel_and_save() {
        let mut studio = Studio::new(false, false, 1.);
        let original = studio.scene.doc.clone();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../target")
            .join(format!("studio-angle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for route in ["apply", "cancel", "save"] {
            studio.scene.draft.sensor = true;
            studio.numeric_angle.reset("12");
            studio.submit_numeric_angle();
            assert_eq!(studio.scene.doc, original);
            assert_eq!(studio.scene.history(), 0);
            assert_eq!(studio.numeric_angle.text(), "12.0");
            assert_eq!(studio.scene.draft.pose.angle, 12_f64.to_radians());
            assert!(studio.scene.draft.sensor);
            match route {
                "apply" => studio.scene.apply(),
                "cancel" => {
                    studio.scene.select(0);
                    assert_eq!(studio.scene.draft, original.objects[&0]);
                    assert_eq!(studio.scene.doc, original);
                    assert_eq!(studio.scene.history(), 0);
                    continue;
                }
                _ => {
                    let pending = studio.scene.draft.clone();
                    let invalid = dir.join("missing-parent/take.scene");
                    assert!(storage::save(&mut studio.scene, &invalid, false).is_err());
                    assert_eq!(studio.scene.draft, pending);
                    assert_eq!(studio.scene.doc, original);
                    assert_eq!(studio.scene.history(), 0);
                    let path = dir.join("take.scene");
                    storage::save(&mut studio.scene, &path, false).unwrap();
                    let mut loaded = Scene::new();
                    storage::load(&mut loaded, &path).unwrap();
                    assert_eq!(loaded.doc, studio.scene.doc);
                    std::fs::remove_file(&path).unwrap();
                }
            }
            assert!(studio.scene.doc.objects[&0].sensor);
            assert_eq!(studio.scene.doc.objects[&0].pose.angle, 12_f64.to_radians());
            assert_eq!(studio.scene.history(), 1);
            studio.scene.undo();
            assert_eq!(studio.scene.doc, original);
        }
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn clean_numeric_angle_keeps_group_pivot_and_rejects_invalid_changes() {
        let mut studio = Studio::new(false, false, 1.);
        let mut document = scene::Document::empty();
        for (id, position) in [[0., 0.], [3., 0.], [-3., 0.]].into_iter().enumerate() {
            let mut object = scene::Object::platform("Box", position);
            object.half = [0.1; 2];
            document.objects.insert(id, object);
        }
        studio.scene.replace(document.clone()).unwrap();
        studio.scene.choose([0, 1].into_iter().collect(), 0);
        for value in ["NaN", "181", "abc", "180"] {
            studio.numeric_angle.reset(value);
            studio.submit_numeric_angle();
            assert_eq!(studio.scene.doc, document, "{value}");
            assert_eq!(studio.scene.history(), 0);
        }
        studio.numeric_angle.reset("90");
        studio.submit_numeric_angle();
        assert_eq!(studio.scene.history(), 1);
        assert_eq!(studio.scene.actual().position, [0., 0.]);
        let [x, y] = studio.scene.state(1).pose.position;
        assert!(x.abs() < 1e-9 && (y - 3.).abs() < 1e-9);
        studio.scene.undo();
        assert_eq!(studio.scene.doc, document);
    }

    #[test]
    fn transport_runs_once_per_action() {
        let mut a = Studio::new(false, false, 1.);
        a.size = [1200., 720.];
        a.arrange();
        for count in [0, 1, 4, 5] {
            a.transport(Play);
            assert_eq!(a.scene.mode, Mode::Playing);
            let active = a.scene.state(0).collider;
            a.clock
                .execute(
                    std::time::Duration::from_secs_f64((count as f64 + 0.1) / 240.),
                    false,
                    || a.scene.tick().map(|_| ()),
                )
                .unwrap();
            assert_eq!(a.scene.active().world.completed_ticks(), count);
            assert_eq!(active, a.scene.state(0).collider);
            a.transport(Play);
            a.transport(Step);
            a.transport(Step);
            assert_eq!(a.scene.mode, Mode::Paused);
            assert_eq!(a.scene.active().world.completed_ticks(), count + 2);
            a.transport(Play);
            a.transport(Stop);
            assert_eq!(a.scene.mode, Mode::Edit);
            assert_eq!(a.scene.active().world.completed_ticks(), 0);
            assert!(!a.scene.dirty());
        }
    }
    #[test]
    fn inspector_controls_keep_their_height_and_scroll_at_small_sizes() {
        let mut studio = Studio::new(false, false, 1.);
        studio.update_labels();
        let mut heights = None;
        for (width, height) in [(800., 600.), (1280., 720.), (640., 900.), (3840., 2160.)] {
            studio.size = [width, height];
            studio.arrange();
            let rows = [Play, Row(0), Row(1), Name, NumericAngle, Apply]
                .map(|control| studio.ui.bounds(studio.ids[&control]).unwrap().bounds()[3]);
            if let Some(previous) = heights {
                assert_eq!(rows, previous);
            }
            heights = Some(rows);
            assert!(studio.ui.scroll_limit(studio.inspector).unwrap()[1] > 0. || height >= 720.);
        }
        studio.size = [800., 600.];
        studio.arrange();
        assert!(studio.ui.scroll_by(studio.inspector, [0., 50.]));
        studio.layout_ui();
        let offset = studio.ui.scroll_offset(studio.inspector);
        studio.toggle_inspector();
        studio.toggle_inspector();
        assert_eq!(studio.ui.scroll_offset(studio.inspector), offset);
    }
}
