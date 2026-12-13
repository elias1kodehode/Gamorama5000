mod camera;
mod lab;
mod scene;
mod workspace;
use camera::{Camera, Projection, disc, geom, line};
use gamorama5000_engine::{
    physics::{Pose2d, runtime::FixedStepScheduler},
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
use scene::{Scene, WALLS};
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
    Surface,
    Sensor,
    Add,
    Delete,
    Page,
    Tool,
    Theme,
    Inspect,
    Play,
    Step,
    Launch,
    Undo,
    Redo,
    Upper,
    Lower,
    Name,
    Angle,
    NumericAngle,
    Apply,
    Revert,
    Keep,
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
    Rotate,
    Translate,
    Resize,
}
enum Gesture {
    Viewport([f32; 2]),
    Angle(f64),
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
    title: WidgetId,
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
    tool_items: [WidgetId; 3],
    field: TextBuffer,
    numeric_angle: TextBuffer,
    inspected: Option<WidgetId>,
    gesture: Option<Gesture>,
    manual: bool,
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
                Widget::new("list", "inspector-scroll")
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
        let tools_row = flow_row(&mut ui, inspector, "inspector-actions", 39.);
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
        caption(&mut ui, inspector, "scene-objects", "Scene objects", 22.);
        for control in [Upper, Lower] {
            let item = button(&mut ui, inspector, control, 36.);
            ui.edit(item, |w| {
                w.overrides.insert("flex-grow".into(), "0".into());
            });
            ids.insert(control, item);
        }
        let action_row = flow_row(&mut ui, inspector, "object-actions", 44.);
        ui.edit(action_row, |w| {
            w.classes.insert("object-actions".into());
        });
        for (control, text) in [(Add, "Add"), (Delete, "Remove"), (Page, "Next pair")] {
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
        caption(&mut ui, inspector, "peg-name", "Peg name", 22.);
        ids.insert(
            Name,
            ui.add(
                inspector,
                Widget::new("field", "Name")
                    .style("height", "36px")
                    .style("flex-shrink", "0"),
            )
            .unwrap(),
        );
        caption(&mut ui, inspector, "rotation", "Rotation", 22.);
        let rotation = flow_row(&mut ui, inspector, "rotation-values", 36.);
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
        let angle_label = caption(&mut ui, inspector, "angle-readout", "", 22.);
        let edits = flow_row(&mut ui, inspector, "edit-actions", 38.);
        ids.insert(Apply, button(&mut ui, edits, Apply, 38.));
        ids.insert(Revert, button(&mut ui, edits, Revert, 38.));
        ui.edit(ids[&Apply], |w| {
            w.classes.insert("primary".into());
        });
        let detail = caption(&mut ui, inspector, "detail", "", 50.);
        let material = flow_row(&mut ui, inspector, "material-actions", 38.);
        for control in [Surface, Sensor] {
            ids.insert(control, button(&mut ui, material, control, 38.));
        }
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
        let tool_items = ["Move (1)", "Rotate (2)", "Resize (3)"].map(|label| {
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
        ui.add(
            dialog,
            Widget::new("label", "question")
                .label("Discard unsaved changes?")
                .style("font-size", "22px")
                .style("white-space", "normal")
                .style("height", "56px")
                .style("flex-shrink", "0"),
        )
        .unwrap();
        let actions = flow_row(&mut ui, dialog, "close-actions", 40.);
        for control in [Keep, Leave] {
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
            title,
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
            mode: ToolMode::Rotate,
            tools,
            tooltip,
            tool_items,
            field,
            numeric_angle: TextBuffer::new(false, 16),
            inspected: None,
            gesture: None,
            manual: false,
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
        place(&mut self.ui, self.title, w.title);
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
            let track = workspace::SCROLLBAR.min(width);
            place(
                &mut self.ui,
                self.inspector,
                rect(0., 0., width - track, height),
            );
            place(
                &mut self.ui,
                self.scrollbar.track(),
                rect(width - track, 0., track, height),
            );
        }
        place(
            &mut self.ui,
            self.group,
            rect(0., 0., self.size[0], self.size[1]),
        );
        place(&mut self.ui, self.dialog, w.dialog);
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
                self.scene.world.completed_ticks(),
                self.scene.history(),
                self.scene
                    .world
                    .body(self.scene.marble)
                    .unwrap()
                    .pose
                    .position,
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
                "studio,{action},selected={},actual={:.5},draft={:.5},applies={},undos={},history={},name={:?},modal={},tick={},trajectory={},rev={},draft_rev={},status={:?},zoom={:.2},camera={:?},committed_at={:?},draft_at={:?}",
                s.selected,
                s.actual().angle,
                s.draft.pose.angle,
                s.applies,
                s.undos,
                s.history(),
                s.draft.name,
                self.modal(),
                s.world.completed_ticks(),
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
        self.layout_ui();
        self.ui.set_modal(on.then_some(self.group));
        if on {
            self.ui.set_focus(Some(self.ids[&Keep]), true);
        }
    }
    fn activate(&mut self, id: Control, window: &mut WindowControl<'_>) {
        match id {
            Surface => {
                self.scene.draft.material.restitution =
                    if self.scene.draft.material.restitution == 0. {
                        0.8
                    } else {
                        0.
                    };
                self.scene.invalidate();
            }
            Sensor => {
                self.scene.draft.sensor = !self.scene.draft.sensor;
                self.scene.invalidate();
            }
            Play => {
                self.manual = false;
                self.clock.set_paused(!self.clock.is_paused())
            }
            Step => {
                self.clock.set_paused(true);
                self.manual = true;
            }
            Launch => self.scene.reset_ball(),
            Undo => self.scene.undo(),
            Redo => self.scene.redo(),
            Apply => self.scene.apply(),
            Revert => self.scene.select(self.scene.selected),
            Upper => {
                if let Some(id) = self.scene.page()[0] {
                    self.scene.select(id);
                }
            }
            Lower => {
                if let Some(id) = self.scene.page()[1] {
                    self.scene.select(id);
                }
            }
            Add => self.scene.create(),
            Delete => self.scene.remove(),
            Page => self.scene.next_page(),
            Keep => {
                window.cancel_close();
                self.modal_change(false);
            }
            Leave => window.request_exit(),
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
                            half[0] = (half[0] + (nx * cos + ny * sin).abs()
                                - (gx * cos + gy * sin).abs())
                            .clamp(0.12, 3.);
                        }
                        _ => {}
                    }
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
            Some(Gesture::Splitter { .. }) => {}
            None => return false,
        }
        self.ui.cancel_capture();
        self.log("cancel-gesture");
        true
    }

    fn open_tools(&mut self, at: [f32; 2]) {
        self.tools.open(&mut self.ui, at, [190., 109.], self.size);
        let _ = self.ui.layout_measured([1110., 640.], &mut self.painter);
        self.ui.set_focus(
            Some(
                self.tool_items[match self.mode {
                    ToolMode::Translate => 0,
                    ToolMode::Rotate => 1,
                    ToolMode::Resize => 2,
                }],
            ),
            true,
        );
        self.log("menu-open");
    }

    fn input(&mut self, e: &InputEvent, scale: f64, dpi: f64, window: &mut WindowControl<'_>) {
        if matches!(e, InputEvent::CloseRequested(_)) {
            self.tools.close(&mut self.ui);
            if self.cancel_gesture() {
                window.cancel_pointer_drag();
            }
            if self.scene.dirty() {
                window.defer_close();
                if !self.modal() {
                    self.modal_change(true);
                }
                self.log("close");
            }
            return;
        }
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
                self.mode = if item == self.tool_items[0] {
                    ToolMode::Translate
                } else if item == self.tool_items[1] {
                    ToolMode::Rotate
                } else {
                    ToolMode::Resize
                };
                self.log("menu-select");
            }
            if !self.tools.is_open(&self.ui) {
                let _ = self.ui.layout_measured([1110., 640.], &mut self.painter);
                self.log("menu-close");
            }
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
            if self.ui.hit(at) == Some(self.ids[&Viewport])
                && let Some(id) = self.scene.pick(self.projection().world(at))
            {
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

        if self.ui.focus() == Some(self.ids[&NumericAngle]) && !self.modal() {
            if let InputEvent::Key {
                key,
                transition: KeyTransition::Pressed,
                ..
            } = e
            {
                match key {
                    Key::Enter => {
                        match self.numeric_angle.number(-180.0..=180.0) {
                            Ok(angle) => {
                                let mut pose = self.scene.actual();
                                pose.angle = angle.to_radians();
                                self.scene.begin_manipulation(ToolMode::Rotate);
                                self.scene.preview(pose, self.scene.draft.half);
                                if let Some(outcome) = self.scene.finish_manipulation() {
                                    self.log(outcome);
                                }
                                self.reset_numeric();
                            }
                            Err(error) => self.scene.status = format!("Rotation draft: {error}"),
                        }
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
        if self.ui.focus() == Some(self.ids[&Name]) && !self.modal() {
            match self.field.handle(e, window) {
                Ok(true) => {
                    self.scene.draft.name = self.field.text().into();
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
            && !matches!(self.ui.focus(),Some(id) if id==self.ids[&Name] || id==self.ids[&NumericAngle])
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
        if self.ui.focus() == Some(self.ids[&Angle])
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
            Action::Press(_, p) if id == Splitter => {
                if let Some(panel) = self.workspace().inspector {
                    self.gesture = Some(Gesture::Splitter {
                        start: p[0],
                        width: panel.bounds()[2],
                    });
                }
            }
            Action::Press(_, p) if id == Viewport => {
                if let Some(i) = self.scene.pick(self.projection().world(p)) {
                    if i != self.scene.selected {
                        self.scene.select(i);
                        self.field.reset(&self.scene.draft.name);
                    }
                    self.scene.begin_manipulation(self.mode);
                    self.gesture = Some(Gesture::Viewport(p));
                    self.log("pick");
                }
            }
            Action::Press(_, p) if id == Angle => {
                self.gesture = Some(Gesture::Angle(self.scene.draft.pose.angle));
                self.change(p);
            }
            Action::Press(_, p) | Action::Drag(_, p) if matches!(id, Name | NumericAngle) => {
                let buffer = if id == Name {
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
                    self.gesture = None;
                    if let Some(outcome) = self.scene.finish_manipulation() {
                        self.log(outcome);
                    }
                }
            }
            Action::Activate(_) => {
                self.gesture = None;
                self.activate(id, window);
            }
            Action::Release(_) | Action::Cancel(_) => {
                self.cancel_gesture();
            }
            _ => {}
        }
    }
    fn reset_numeric(&mut self) {
        let text = format!("{:.1}", self.scene.actual().angle.to_degrees());
        if self.numeric_angle.text() != text {
            self.numeric_angle.reset(&text);
        }
    }
    fn update_labels(&mut self) {
        if self.ui.focus() != Some(self.ids[&NumericAngle]) {
            self.reset_numeric();
        }
        let s = &self.scene;
        for (&id, &wid) in &self.ids {
            let title = match id {
                Play => {
                    if self.clock.is_paused() {
                        "Play"
                    } else {
                        "Pause"
                    }
                }
                Step => "Step",
                Launch => "Relaunch",
                Undo => "Undo",
                Redo => "Redo",
                Upper | Lower => &s.page()[usize::from(id == Lower)]
                    .map(|key| {
                        format!(
                            "{}{}",
                            if key == s.selected { "[x]  " } else { "[ ]  " },
                            s.pegs[&key].name
                        )
                    })
                    .unwrap_or_default(),
                Surface => {
                    if s.draft.material.restitution > 0. {
                        "Bounce   0.8"
                    } else {
                        "Bounce   0.0"
                    }
                }
                Sensor => {
                    if s.draft.sensor {
                        "Sensor   on"
                    } else {
                        "Sensor   off"
                    }
                }
                Add => "Add",
                Delete => "Remove",
                Page => "Next pair",
                Name => &s.draft.name,
                NumericAngle => self.numeric_angle.text(),
                Angle => &format!("{:.1} deg", s.draft.pose.angle.to_degrees()),
                Apply => "Apply",
                Revert => "Cancel edit",
                Keep => "Keep editing",
                Leave => "Discard and exit",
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
                String::new()
            },
        );
        self.ui.set_label(
            self.status,
            &format!(
                "240 Hz    |    {}    |    {}    |    History {}",
                if self.clock.is_paused() {
                    "Paused"
                } else {
                    "Running"
                },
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
        } else {
            format!(
                "{}\n{} samples   |   2.5 s",
                s.prediction_status(),
                s.path.len()
            )
        };
        self.ui.set_label(self.detail, &desc);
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
        let step = ((max[0] - min[0]).max(max[1] - min[1]) / 160.)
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
        for (p, half) in WALLS {
            geom(
                &mut d,
                cam,
                Pose2d {
                    position: p,
                    angle: 0.,
                },
                half,
                slate(),
                true,
            );
        }
        for (&i, peg) in &self.scene.pegs {
            geom(
                &mut d,
                cam,
                peg.pose,
                peg.half,
                if i == self.scene.selected {
                    paper()
                } else {
                    rgb(0.39, 0.58, 0.64)
                },
                true,
            );
        }
        let s = &self.scene;
        for p in s.path.iter().step_by(7) {
            let [x, y] = cam.project(p.position);
            disc(&mut d, clip, [x, y], 1.7 / self.ui_scale as f32, gold());
        }
        geom(&mut d, cam, s.draft.pose, s.draft.half, gold(), false);
        let point = cam.project(s.world.body(s.marble).unwrap().pose.position);
        disc(
            &mut d,
            clip,
            point,
            (0.13 * self.camera.zoom / self.ui_scale) as f32,
            paper(),
        );
    }
}
pub fn launch(
    mut window: WindowConfig,
    args: impl Iterator<Item = std::ffi::OsString>,
    lab: bool,
) -> ExitCode {
    let mut trace = false;
    let mut watch = false;
    let mut window_start = WindowStart::Maximized;
    let mut ui_scale = 1.;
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
    window.width = 1280;
    window.height = 720;
    let mut a = Studio::new(trace, watch, ui_scale);
    let mut metrics_before = None;
    let mut presented_metrics = None;
    let mut previous = std::time::Instant::now();
    crate::exit_with(run_presented_interactive_with_start(
        window,
        Default::default(),
        window_start,
        move |elapsed, input, frame, control| {
            let start = std::time::Instant::now();
            let interval = start.duration_since(previous);
            previous = start;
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
            for e in input.events() {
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
                    );
                    a.input(e, scale, dpi, control);
                    if trace
                        && let Some(metrics) = metrics_before
                        && inspector_before
                            != (
                                a.inspector_width,
                                a.inspector_visible(),
                                a.ui.scroll_offset(a.inspector),
                                a.modal(),
                            )
                    {
                        a.log_layout(metrics.physical_size(), dpi);
                    }
                }
            }
            if a.gesture.is_some() && a.ui.capture().is_none() {
                a.cancel_gesture();
            }
            control.set_text_input_enabled(
                matches!(a.ui.focus(),Some(id) if id==a.ids[&Name] || id==a.ids[&NumericAngle])
                    && a.ui.modal().is_none(),
            );
            let routed = std::time::Instant::now();
            a.scene.predict();
            let predicted = std::time::Instant::now();
            let (report, failure) = a
                .clock
                .execute(elapsed, std::mem::take(&mut a.manual), || {
                    a.scene.world.step().map(|_| ())
                })
                .unwrap();
            if trace
                && input
                    .events()
                    .iter()
                    .any(|e| matches!(e, InputEvent::Button { .. }))
            {
                println!(
                    "studio,schedule,ticks={},applies={},history={}",
                    report.completed,
                    a.scene.applies,
                    a.scene.history()
                );
            }
            if let Some(e) = failure {
                a.scene.status = e.to_string();
                a.clock.set_paused(true);
            }
            let stepped = std::time::Instant::now();
            a.update_labels();
            a.layout_ui();
            let tooltip_target = if a.gesture.is_none() && a.ui.modal().is_none() {
                a.ui.hover().and_then(|id| {
                    [
                        (a.ids[&Tool], "Choose Move (1), Rotate (2), or Resize (3)."),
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
                    a.canvas(frame.overlay());
                } else {
                    let mut d = frame.overlay();
                    d.set_transform(Transform2d::new([0.; 2], 0., scale).unwrap());
                    if id == a.ids[&Name] {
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
            if trace {
                println!(
                    "studio-time,{},{},{},{},{},{},{}",
                    report.completed,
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
    fn inspector_controls_keep_their_height_and_scroll_at_small_sizes() {
        let mut studio = Studio::new(false, false, 1.);
        studio.update_labels();
        let mut heights = None;
        for (width, height) in [(800., 600.), (1280., 720.), (640., 900.), (3840., 2160.)] {
            studio.size = [width, height];
            studio.arrange();
            let rows = [Play, Upper, Lower, Name, NumericAngle, Apply]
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
