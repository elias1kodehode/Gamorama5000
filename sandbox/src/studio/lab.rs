use super::*;
use gamorama5000_engine::ui::components::{Axis, RowSelection, Scrollbar, Tabs};
use gamorama5000_engine::ui::controls::{NumericControl, select_one, show};
use gamorama5000_engine::ui::tree::visible_rows;
struct Lab {
    ui: WidgetTree,
    painter: WidgetPainter,
    theme: ThemeFiles,
    light: bool,
    watch: bool,
    toggle: WidgetId,
    theme_button: WidgetId,
    amount: WidgetId,
    number: TextBuffer,
    value: NumericControl,
    sort: WidgetId,
    descending: bool,
    notes_toggle: WidgetId,
    notes_open: bool,
    splitter: WidgetId,
    left: WidgetId,
    commit: WidgetId,
    notes: WidgetId,
    text: TextBuffer,
    choice: [WidgetId; 2],
    slider: WidgetId,
    progress: WidgetId,
    details: WidgetId,
    scroller: WidgetId,
    scrollbar: Scrollbar,
    tabs: Tabs,
    rows: Vec<WidgetId>,
    first: usize,
    selection: RowSelection<usize>,
    inspector_info: WidgetId,
    shown: WidgetId,
    inspected_widgets: BTreeMap<WidgetId, WidgetId>,
    message: String,
}
fn child(
    ui: &mut WidgetTree,
    p: WidgetId,
    kind: &str,
    name: &str,
    title: &str,
    height: f32,
) -> WidgetId {
    ui.add(
        p,
        Widget::new(kind, name)
            .label(title)
            .style("height", &format!("{height}px"))
            .style("flex-shrink", "0"),
    )
    .unwrap()
}
impl Lab {
    fn new(watch: bool) -> Self {
        let mut ui = WidgetTree::new();
        let root = ui.root();
        ui.edit(root, |w| {
            w.overrides.insert("padding".into(), "24px".into());
            w.overrides.insert("gap".into(), "12px".into());
        });
        let header = ui
            .add(
                root,
                Widget::new("panel", "header")
                    .class("toolbar")
                    .style("height", "45px"),
            )
            .unwrap();
        ui.add(
            header,
            Widget::new("label", "title")
                .class("heading")
                .label("Component laboratory")
                .style("flex-grow", "1"),
        )
        .unwrap();
        let controls_tab = ui
            .add(
                header,
                Widget::new("tab", "controls-tab")
                    .label("Controls")
                    .style("width", "94px"),
            )
            .unwrap();
        let styles_tab = ui
            .add(
                header,
                Widget::new("tab", "styles-tab")
                    .label("Layout")
                    .style("width", "86px"),
            )
            .unwrap();
        let body = ui
            .add(
                root,
                Widget::new("panel", "workspace")
                    .style("flex-direction", "row")
                    .style("gap", "16px")
                    .style("flex-grow", "1"),
            )
            .unwrap();
        let left = ui
            .add(
                body,
                Widget::new("panel", "properties")
                    .class("panel")
                    .style("width", "38%")
                    .style("overflow", "auto"),
            )
            .unwrap();
        let splitter = ui
            .add(
                body,
                Widget::new("slider", "splitter")
                    .label("|")
                    .style("width", "16px")
                    .style("padding", "0"),
            )
            .unwrap();
        let right = ui
            .add(
                body,
                Widget::new("panel", "collection")
                    .class("panel")
                    .style("flex-grow", "1"),
            )
            .unwrap();
        child(&mut ui, left, "label", "appearance", "Appearance", 25.);
        let theme_button = child(&mut ui, left, "button", "theme", "Switch theme", 36.);
        let toggle = child(&mut ui, left, "checkbox", "snap", "[ ] Snap to grid", 34.);
        let group = ui
            .add(
                left,
                Widget::new("panel", "mode")
                    .class("toolbar")
                    .style("height", "36px"),
            )
            .unwrap();
        let choice = ["Rotation", "Position"].map(|t| {
            ui.add(
                group,
                Widget::new("radio", t).label(t).style("flex-grow", "1"),
            )
            .unwrap()
        });
        ui.edit(choice[0], |w| {
            w.checked = true;
            w.label = "(*) Rotation".into();
        });
        child(
            &mut ui,
            left,
            "label",
            "number-title",
            "Magnitude  ·  0 to 100",
            25.,
        );
        let amount = child(&mut ui, left, "field", "magnitude", "50", 35.);
        let commit = child(&mut ui, left, "button", "commit", "Apply magnitude", 35.);
        let slider = child(&mut ui, left, "slider", "adjust", "Drag to adjust", 36.);
        let progress = child(&mut ui, left, "label", "progress", "", 27.);
        let notes_toggle = child(&mut ui, left, "button", "notes-title", "Notes   [-]", 28.);
        let notes = child(&mut ui, left, "field", "notes", "", 86.);
        let sort = child(
            &mut ui,
            right,
            "button",
            "entries",
            "Object library   /   100,000 entries   [ascending]",
            30.,
        );
        let collection = ui
            .add(
                right,
                Widget::new("panel", "rows")
                    .style("flex-direction", "row")
                    .style("gap", "2px")
                    .style("flex-grow", "1"),
            )
            .unwrap();
        let scroller = ui
            .add(
                collection,
                Widget::new("list", "objects")
                    .style("overflow", "auto")
                    .style("flex-grow", "1")
                    .style("padding", "0"),
            )
            .unwrap();
        ui.add(
            scroller,
            Widget::new("panel", "extent").at(UiRect::new([0., 0., 1., 3_200_000.]).unwrap()),
        )
        .unwrap();
        let rows = (0..64)
            .map(|i| {
                ui.add(
                    scroller,
                    Widget::new("button", &format!("row-{i}")).at(UiRect::new([0.; 4]).unwrap()),
                )
                .unwrap()
            })
            .collect();
        let scrollbar = Scrollbar::attach(
            &mut ui,
            collection,
            scroller,
            Axis::Vertical,
            Widget::new("slider", "object-scrollbar")
                .style("width", "16px")
                .style("padding", "0")
                .style("flex-shrink", "0"),
        )
        .unwrap();
        let details = child(&mut ui, right, "label", "inspector", "", 105.);
        let gallery = ui
            .add(
                root,
                Widget::new("panel", "layout-gallery")
                    .class("panel")
                    .style("flex-grow", "1"),
            )
            .unwrap();
        child(
            &mut ui,
            gallery,
            "label",
            "instruction",
            "Measured and constrained border boxes",
            29.,
        );
        let examples = ui
            .add(
                gallery,
                Widget::new("panel", "sizing-examples")
                    .class("toolbar")
                    .style("height", "78px")
                    .style("align-items", "center"),
            )
            .unwrap();
        for (name, caption, style) in [
            ("measured", "Auto height", "auto"),
            ("constrained", "Clipped at 21px", "21px"),
            ("roomy", "Border and padding", "48px"),
        ] {
            ui.add(
                examples,
                Widget::new("button", name)
                    .label(caption)
                    .style("width", "auto")
                    .style("height", style)
                    .style("border-width", "2px")
                    .style("border-radius", "14px"),
            )
            .unwrap();
        }
        child(
            &mut ui,
            gallery,
            "label",
            "tree-caption",
            "Production widget hierarchy",
            27.,
        );
        let split = ui
            .add(
                gallery,
                Widget::new("panel", "inspector-split")
                    .class("toolbar")
                    .style("flex-grow", "1"),
            )
            .unwrap();
        let hierarchy = ui
            .add(
                split,
                Widget::new("list", "widget-hierarchy")
                    .style("overflow", "auto")
                    .style("width", "38%"),
            )
            .unwrap();
        let inspector_info = ui
            .add(
                split,
                Widget::new("label", "computed-properties")
                    .style("white-space", "normal")
                    .style("line-height", "19px")
                    .style("flex-grow", "1")
                    .style("padding", "8px"),
            )
            .unwrap();
        ui.layout([1180., 700.]).unwrap();
        let source_ids = ui.order().to_vec();
        let mut inspected_widgets = BTreeMap::new();
        for source in source_ids {
            let widget = ui.widget(source).unwrap();
            if widget.name.starts_with("row-") {
                continue;
            }
            let mut ancestor = ui.parent(source);
            let mut depth = 0;
            while let Some(id) = ancestor {
                depth += 1;
                ancestor = ui.parent(id);
            }
            let title = format!("{}{}  #{}", "  ".repeat(depth), widget.kind, widget.name);
            let row = ui
                .add(
                    hierarchy,
                    Widget::new("button", "inspection-row")
                        .label(title)
                        .style("height", "30px")
                        .style("flex-shrink", "0"),
                )
                .unwrap();
            inspected_widgets.insert(row, source);
        }
        let mut tabs = Tabs::new(vec![(controls_tab, body), (styles_tab, gallery)]);
        tabs.select(&mut ui, controls_tab);
        let mut theme = themes(false);
        let message = theme.reload(&mut ui, true).err().unwrap_or_default();
        let mut number = TextBuffer::new(false, 32);
        number.reset("50");
        let mut text = TextBuffer::new(true, 8192);
        text.reset("Assembly notes");
        Self {
            ui,
            painter: painter(),
            theme,
            light: false,
            watch,
            toggle,
            theme_button,
            amount,
            number,
            value: NumericControl::new(0.0..=100., 1., 50.).unwrap(),
            sort,
            descending: false,
            notes_toggle,
            notes_open: true,
            splitter,
            left,
            commit,
            notes,
            text,
            choice,
            slider,
            progress,
            details,
            scroller,
            scrollbar,
            tabs,
            rows,
            first: usize::MAX,
            selection: RowSelection::default(),
            inspector_info,
            shown: root,
            inspected_widgets,
            message,
        }
    }
    fn rows(&mut self) {
        let [_, _, width, height] = self.ui.bounds(self.scroller).unwrap().bounds();
        let offset = self.ui.scroll_offset(self.scroller).unwrap()[1];
        let range = visible_rows(100000, offset, height, 32., 1);
        self.first = range.start;
        for (i, &id) in self.rows.iter().enumerate() {
            let index = self.first + i;
            let r = if index < range.end {
                [0., index as f32 * 32., width, 31.]
            } else {
                [0.; 4]
            };
            let enabled = index < range.end;
            let key = if self.descending {
                99999usize.saturating_sub(index)
            } else {
                index
            };
            let selected = enabled && self.selection.selected() == Some(key);
            let w = self.ui.widget(id).unwrap();
            if w.absolute.unwrap().bounds() != r || w.selected != selected || w.focusable != enabled
            {
                self.ui.edit(id, |w| {
                    w.absolute = UiRect::new(r);
                    w.selected = selected;
                    w.focusable = enabled;
                });
            }
            self.ui.set_label(
                id,
                &format!(
                    "{}  Object {:05}",
                    if Some(key) == self.selection.selected() {
                        "Selected"
                    } else {
                        "*"
                    },
                    key + 1
                ),
            );
        }
    }
    fn adjust(&mut self, p: [f32; 2]) {
        let [x, _, w, _] = self.ui.bounds(self.slider).unwrap().bounds();
        self.value.position(f64::from((p[0] - x) / w));
        self.number.reset(&self.value.value().to_string());
    }
    fn event(&mut self, e: &InputEvent, dpi: f64, window: &mut WindowControl<'_>) {
        if self.tabs.keyboard(&mut self.ui, e) || self.scrollbar.keyboard(&mut self.ui, e) {
            return;
        }
        let focus = self.ui.focus();
        if let Some(buf) = if focus == Some(self.notes) {
            Some(&mut self.text)
        } else if focus == Some(self.amount) {
            Some(&mut self.number)
        } else {
            None
        } {
            match buf.handle(e, window) {
                Ok(true) => return,
                Err(e) => {
                    self.message = e.to_string();
                    return;
                }
                _ => {}
            }
        }
        if let InputEvent::Key {
            key, transition, ..
        } = e
            && *transition != KeyTransition::Released
        {
            if focus == Some(self.amount) && *key == Key::Enter {
                self.commit_number();
                return;
            }
            if focus == Some(self.slider) && matches!(key, Key::ArrowLeft | Key::ArrowRight) {
                self.value
                    .nudge(if *key == Key::ArrowLeft { -1 } else { 1 });
                self.number.reset(&self.value.value().to_string());
                return;
            }
            if focus == Some(self.scroller) && matches!(key, Key::ArrowDown | Key::ArrowUp) {
                self.ui.scroll_by(
                    self.scroller,
                    [0., if *key == Key::ArrowDown { 32. } else { -32. }],
                );
                return;
            }
        }
        let routed = self.ui.route_scaled(e, 1., dpi);
        if let Some(action) = routed
            && self.scrollbar.route(&mut self.ui, action)
        {
            return;
        }
        match routed {
            Some(Action::Activate(id)) if self.tabs.select(&mut self.ui, id) => {}
            Some(Action::Press(id, p) | Action::Drag(id, p)) if id == self.slider => self.adjust(p),
            Some(Action::Press(id, p) | Action::Drag(id, p))
                if id == self.notes || id == self.amount =>
            {
                let buf = if id == self.notes {
                    &mut self.text
                } else {
                    &mut self.number
                };
                let byte = self.painter.field_byte_at(&self.ui, id, buf, p);
                buf.select_to(byte, matches!(e, InputEvent::PointerMoved(_)));
            }

            Some(Action::Cancel(_) | Action::Release(_)) => self.selection.press(None),
            Some(Action::Press(id, p) | Action::Drag(id, p)) if id == self.splitter => {
                let bounds = self
                    .ui
                    .bounds(self.ui.parent(id).unwrap())
                    .unwrap()
                    .bounds();
                let fraction = ((p[0] - bounds[0]) / bounds[2]).clamp(0.22, 0.65);
                self.ui.edit(self.left, |w| {
                    w.overrides
                        .insert("width".into(), format!("{}%", fraction * 100.));
                });
            }
            Some(Action::Press(id, _)) => {
                self.selection
                    .press(self.rows.iter().position(|r| *r == id).map(|i| {
                        if self.descending {
                            99999 - (self.first + i)
                        } else {
                            self.first + i
                        }
                    }));
            }
            Some(Action::Activate(id)) if id == self.sort => {
                self.descending = !self.descending;
                self.selection.press(None);
                self.ui.set_label(
                    id,
                    if self.descending {
                        "Object library   /   100,000 entries   [descending]"
                    } else {
                        "Object library   /   100,000 entries   [ascending]"
                    },
                );
            }
            Some(Action::Activate(id)) if id == self.notes_toggle => {
                self.notes_open = !self.notes_open;
                show(&mut self.ui, self.notes, self.notes_open);
                self.ui.set_label(
                    id,
                    if self.notes_open {
                        "Notes   [-]"
                    } else {
                        "Notes   [+]"
                    },
                );
            }
            Some(Action::Activate(id)) if id == self.theme_button => {
                let mut f = themes(!self.light);
                match f.reload(&mut self.ui, true) {
                    Ok(_) => {
                        self.theme = f;
                        self.light = !self.light;
                    }
                    Err(e) => self.message = e,
                }
            }
            Some(Action::Activate(id)) if id == self.toggle => {
                self.ui.edit(id, |w| {
                    w.checked = !w.checked;
                    w.label = if w.checked {
                        "[x] Snap to grid"
                    } else {
                        "[ ] Snap to grid"
                    }
                    .into();
                });
            }
            Some(Action::Activate(id)) if self.choice.contains(&id) => {
                select_one(&mut self.ui, &self.choice, id);
                for &i in &self.choice {
                    self.ui.edit(i, |w| {
                        w.label = format!("({}) {}", if w.checked { "*" } else { " " }, w.name);
                    });
                }
            }
            Some(Action::Activate(id)) if id == self.commit => self.commit_number(),
            Some(Action::Activate(id)) if self.inspected_widgets.contains_key(&id) => {
                self.shown = self.inspected_widgets[&id];
            }
            Some(Action::Activate(id)) => {
                if let Some(i) = self.rows.iter().position(|r| *r == id) {
                    let row = self.first + i;
                    let index = if self.descending { 99999 - row } else { row };
                    self.selection
                        .activate(index, matches!(e, InputEvent::Key { .. }));
                }
            }
            _ => {}
        }
    }
    fn commit_number(&mut self) {
        match self.number.number(0.0..=100.0) {
            Ok(v) => {
                self.value.commit(v);
                self.message.clear();
            }
            Err(e) => self.message = e.into(),
        }
    }
}
pub(super) fn run(mut window: WindowConfig, watch: bool, trace: bool) -> ExitCode {
    window.title = "Gamorama Studio | Component laboratory".into();
    let mut a = Lab::new(watch);
    crate::exit_with(run_presented_interactive(
        window,
        Default::default(),
        move |_, input, frame, control| {
            let size = frame
                .metrics()
                .map_or([1100., 680.], |m| m.logical_size().map(|x| x as f32));
            if a.watch {
                match a.theme.reload(&mut a.ui, false) {
                    Ok(true) => a.message.clear(),
                    Err(e) => a.message = e,
                    _ => {}
                }
            }
            if let Err(e) = a.ui.layout_measured(size, &mut a.painter) {
                a.message = e.to_string();
            }
            a.rows();
            let _ = a.ui.layout_measured(size, &mut a.painter);
            if input.diagnostics().dropped_events == 0 {
                for e in input.events() {
                    let offset = a.ui.scroll_offset(a.scroller);
                    let tab = a.tabs.selected();
                    a.event(e, frame.metrics().map_or(1., |m| m.scale_factor()), control);
                    if a.ui.scroll_offset(a.scroller) != offset || a.tabs.selected() != tab {
                        let _ = a.ui.layout_measured(size, &mut a.painter);
                        a.rows();
                        let _ = a.ui.layout_measured(size, &mut a.painter);
                    }
                    if trace
                        && matches!(
                            e,
                            InputEvent::Button { .. }
                                | InputEvent::Key { .. }
                                | InputEvent::Wheel(_)
                        )
                    {
                        let focus =
                            a.ui.focus()
                                .and_then(|id| a.ui.widget(id))
                                .map_or("-", |w| &w.name);
                        println!(
                            "lab,input,selected={:?},scroll={},focus={},value={},checked={},rows={}",
                            a.selection.selected(),
                            a.ui.scroll_offset(a.scroller).unwrap()[1],
                            focus,
                            a.value.value(),
                            a.ui.widget(a.toggle).unwrap().checked,
                            a.rows
                                .iter()
                                .filter(|id| a.ui.clipped(**id).is_some_and(|r| r.bounds()[3] > 0.))
                                .count()
                        );
                    }
                }
            } else {
                a.ui.cancel_capture();
                a.message = "Input overflow".into();
            }
            control
                .set_text_input_enabled(matches!(a.ui.focus(),Some(i) if i==a.notes||i==a.amount));
            a.ui.set_label(a.notes, a.text.text());
            a.ui.set_label(a.amount, a.number.text());
            a.ui.set_label(
                a.progress,
                &format!("Magnitude   {:5.1} / 100", a.value.value()),
            );
            let inspect =
                a.ui.focus()
                    .or(a.ui.hover())
                    .and_then(|id| {
                        a.ui.widget(id).map(|w| {
                            format!(
                                "{}   #{}   {:?}\nFont {}px   Padding {:?}\n{}\n{}",
                                w.kind,
                                w.name,
                                a.ui.bounds(id).unwrap().bounds(),
                                a.ui.computed(id).unwrap().font_size,
                                a.ui.computed(id).unwrap().padding,
                                a.ui.matched(id).unwrap().join(", "),
                                a.ui.cascade_trace(id, "background")
                                    .last()
                                    .map_or("", String::as_str)
                            )
                        })
                    })
                    .unwrap_or_else(|| "Select a control to inspect its layout and rules".into());
            a.ui.set_label(a.details, &format!("{inspect}\n{}", a.message));
            if a.ui
                .computed(a.inspector_info)
                .is_some_and(|style| style.visible)
                && a.ui
                    .clipped(a.inspector_info)
                    .is_some_and(|rect| rect.bounds()[3] > 0.)
                && let Some(widget) = a.ui.widget(a.shown)
            {
                let style = a.ui.computed(a.shown).unwrap();
                let source = a.ui.cascade_trace(a.shown, "background").join("\n");
                let vars = style
                    .custom_properties()
                    .iter()
                    .map(|(name, value)| format!("{name} = {value}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                let text = format!(
                    "{:?}  {}  #{}\nParent {:?}   {:?}\nDisabled {}   Visible {}   Focus {}   Capture {}\nBorder box {:?}\nContent {:?}\nClip {:?}\nFont {}px   Pad {:?}   Border {}px\nBackground cascade (last wins)\n{}\nInherited and local variables\n{}",
                    a.shown,
                    widget.kind,
                    widget.name,
                    a.ui.parent(a.shown),
                    widget.classes,
                    widget.disabled,
                    style.visible,
                    a.ui.focus() == Some(a.shown),
                    a.ui.capture() == Some(a.shown),
                    a.ui.bounds(a.shown).unwrap().bounds(),
                    a.ui.content_bounds(a.shown).unwrap().bounds(),
                    a.ui.clipped(a.shown).unwrap().bounds(),
                    style.font_size,
                    style.padding,
                    style.border,
                    source,
                    vars
                );
                a.ui.set_label(a.inspector_info, &text);
            }
            let _ = a.ui.layout_measured(size, &mut a.painter);
            a.rows();
            let _ = a.ui.layout_measured(size, &mut a.painter);
            if a.scrollbar.refresh(&mut a.ui) {
                let _ = a.ui.layout_measured(size, &mut a.painter);
            }
            for &id in a.ui.order() {
                let mut d = frame.overlay();
                if id == a.notes {
                    a.painter.paint_field(&a.ui, id, &mut d, &a.text);
                } else if id == a.amount {
                    a.painter.paint_field(&a.ui, id, &mut d, &a.number);
                } else {
                    a.painter.paint_widget(&a.ui, id, &mut d);
                }
            }
        },
    ))
}
