use super::{edit::TextBuffer, gcss::Stylesheet, tree::*, view::ThemeFiles};
use crate::viewport::{PhysicalPoint, WindowMetrics};
use crate::{InputEvent, InputOrigin, Key, MouseButton, PointerLocation};

fn press(x: f64, y: f64, down: bool) -> InputEvent {
    let pos = PointerLocation::from_physical(
        PhysicalPoint([x, y]),
        WindowMetrics::new([400, 300], 1.).unwrap(),
    );
    InputEvent::Button {
        position: pos,
        button: MouseButton::Left,
        pressed: down,
        modifiers: Default::default(),
        origin: InputOrigin::Native,
    }
}
fn sheet(s: &str) -> Stylesheet {
    Stylesheet::parse("test.gcss", s.as_bytes()).unwrap()
}
#[test]
fn cascade_specificity_inheritance_reparent_and_live_states() {
    let mut ui = WidgetTree::new();
    let root = ui.root();
    let a = ui
        .add(root, Widget::new("panel", "one").class("group"))
        .unwrap();
    let b = ui.add(root, Widget::new("panel", "two")).unwrap();
    let w = ui
        .add(a, Widget::new("button", "save").class("primary"))
        .unwrap();
    let mut styles = sheet(
        ":root { --base: 14px; font-size: var(--base); } .group { --base: 18px; } panel .primary { font-size: var(--base); } .group > #save, #other { padding: 3px 7px; } button:focus { border-width: 2px; }",
    );
    styles
        .append(sheet(
            "button {font-size:11px;} .primary {width:var(--missing, 25%);}",
        ))
        .unwrap();
    ui.stylesheet(styles).unwrap();
    ui.layout([400., 300.]).unwrap();
    assert_eq!(ui.computed(w).unwrap().font_size, 18.);
    assert_eq!(ui.computed(w).unwrap().padding, [3., 7., 3., 7.]);
    ui.set_focus(Some(w), true);
    ui.layout([400., 300.]).unwrap();
    assert_eq!(ui.computed(w).unwrap().border, 2.);
    ui.reparent(w, b).unwrap();
    ui.layout([400., 300.]).unwrap();
    assert_eq!(ui.computed(w).unwrap().font_size, 14.);
    assert_eq!(ui.computed(w).unwrap().padding, [0.; 4]);
    ui.edit(w, |n| {
        n.overrides.insert("font-size".into(), "27px".into());
    });
    ui.layout([400., 300.]).unwrap();
    assert_eq!(ui.computed(w).unwrap().font_size, 27.);
    assert!(ui.reparent(b, w).is_err());
    ui.remove(b);
    assert_eq!(ui.focus(), None);
    assert!(ui.widget(w).is_none());
    assert_ne!(w, ui.add(root, Widget::new("button", "save")).unwrap());
}
#[test]
fn aligned_flex_layout_and_scrolled_hit_bounds() {
    let mut t = WidgetTree::new();
    let root = t.root();
    let a = t.add(root, Widget::new("button", "a")).unwrap();
    let b = t.add(root, Widget::new("button", "b")).unwrap();
    t.stylesheet(sheet(":root{flex-direction:row;padding:10px;gap:5px;align-items:center;} button{height:50%;} #a{width:40px;margin:0 2px;} #b{width:10px;flex-grow:1;}")).unwrap();
    t.layout([200., 100.]).unwrap();
    assert_eq!(t.bounds(a).unwrap().bounds(), [12., 30., 40., 40.]);
    assert_eq!(t.bounds(b).unwrap().bounds(), [59., 30., 131., 40.]);
    t.layout([300., 100.]).unwrap();
    assert_eq!(t.bounds(b).unwrap().bounds(), [59., 30., 231., 40.]);
    assert_eq!(t.hit([299., 32.]), Some(root));
    t.stylesheet(sheet(
        ":root{overflow:auto;} button{height:80px;flex-shrink:0;}",
    ))
    .unwrap();
    t.layout([100., 100.]).unwrap();
    assert!(t.scroll_by(root, [0., 60.]));
    t.layout([100., 100.]).unwrap();
    assert_eq!(t.clipped(a).unwrap().bounds(), [0., 0., 100., 20.]);
    assert_eq!(t.hit([20., 35.]), Some(b));
    assert_eq!(t.hit([20., 105.]), None);
}
#[test]
fn lifecycle_modal_and_capture_cleanup() {
    let mut t = WidgetTree::new();
    let r = t.root();
    let a = t.add(r, Widget::new("button", "a")).unwrap();
    let b = t.add(r, Widget::new("button", "b")).unwrap();
    t.layout([160., 160.]).unwrap();
    assert!(matches!(t.route(&press(10.,10.,true),1.),Some(Action::Press(i,_) ) if i==a));
    assert_eq!(
        t.route(&press(10., 10., false), 1.),
        Some(Action::Activate(a))
    );
    assert_eq!(t.route(&press(10., 10., false), 1.), None);
    t.set_modal(Some(b));
    t.layout([160., 160.]).unwrap();
    assert_eq!(t.route(&press(10., 10., true), 1.), None);
    t.set_modal(None);
    assert_eq!(t.focus(), Some(a));
    t.route(&press(10., 10., true), 1.);
    assert_eq!(
        t.route(&InputEvent::FocusChanged(false), 1.),
        Some(Action::Cancel(a))
    );
    assert_eq!(t.route(&press(10., 10., false), 1.), None);
    t.route(&press(10., 10., true), 1.);
    t.remove(a);
    assert!(t.capture().is_none() && t.focus().is_none());
}
#[test]
fn invalid_reload_retains_tree_focus_and_resolved_values() {
    let mut t = WidgetTree::new();
    let root = t.root();
    let id = t.add(root, Widget::new("field", "name")).unwrap();
    let dir = std::env::temp_dir().join(format!(
        "gcss-studio-test-{:?}-{}",
        std::thread::current().id(),
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("theme.gcss");
    let mut loader = ThemeFiles::new(vec![p.clone()]);
    std::fs::write(&p, "field {padding: 9px;}").unwrap();
    loader.reload(&mut t, true).unwrap();
    t.layout([100.; 2]).unwrap();
    t.set_focus(Some(id), true);
    for bad in [
        "field {",
        "field {padding:---;}",
        "field {--a:var(--b);--b:var(--a);padding:var(--a);}",
        "field {fake-property: 1px;}",
    ] {
        std::fs::write(&p, bad).unwrap();
        assert!(loader.reload(&mut t, true).is_err());
        assert_eq!(t.computed(id).unwrap().padding, [9.; 4]);
        assert_eq!(t.focus(), Some(id));
    }
    std::fs::remove_file(&p).unwrap();
    assert!(loader.reload(&mut t, true).is_err());
    std::fs::write(&p, "field {padding: 7px;}").unwrap();
    assert!(loader.reload(&mut t, true).unwrap());
    assert_eq!(t.computed(id).unwrap().padding, [7.; 4]);
    std::fs::remove_file(p).unwrap();
    std::fs::remove_dir(dir).unwrap();
    let d = Stylesheet::parse("source.gcss", b"/* comment */\nname {\n bogus:1px; }").unwrap_err();
    assert_eq!((d.line, d.column), (3, 2));
    assert!(Stylesheet::parse("x", &[0xff]).is_err());
    assert!(Stylesheet::parse("x", &vec![32; 262145]).is_err());
}
#[test]
fn scalar_editing_and_numeric_drafts_are_bounded() {
    let mut b = TextBuffer::new(false, 24);
    b.reset("Æ😀ø");
    assert!(!b.select_to(1, false));
    b.key(Key::ArrowLeft, false, false);
    b.key(Key::ArrowLeft, true, false);
    assert_eq!(&b.text()[b.selection()], "😀");
    b.replace("å");
    assert_eq!(b.text(), "Æåø");
    b.undo();
    assert_eq!(b.text(), "Æ😀ø");
    b.redo();
    assert_eq!(b.text(), "Æåø");
    assert!(!b.replace("\n"));
    assert!(!b.replace(&"a".repeat(25)));
    b.reset("-");
    assert!(b.number(-4.0..=4.0).is_err());
    b.replace("2.5");
    assert_eq!(b.number(-4.0..=4.0), Ok(-2.5));
    b.reset("NaN");
    assert!(b.number(-4.0..=4.0).is_err());
    assert_eq!(visible_rows(100000, 1600000., 320., 32., 2), 49998..50012);
}
#[test]
fn style_and_layout_release_measurements() {
    if std::env::var_os("GAMORAMA_UI_MEASURE").is_none() {
        return;
    }
    use std::time::Instant;
    for count in [100usize, 1000, 10000] {
        let mut t = WidgetTree::new();
        let r = t.root();
        let start = Instant::now();
        let mut last = r;
        for i in 0..count {
            last = t
                .add(
                    r,
                    Widget::new("button", &i.to_string())
                        .class("item")
                        .style("height", "20px"),
                )
                .unwrap();
        }
        println!(
            "ui-bench,{count},construct,0,{}",
            start.elapsed().as_nanos()
        );
        let rules = ":root{overflow:auto;} .item{padding:2px;flex-shrink:0;} button:focus{border-width:1px;}";
        for trial in 0..21 {
            let start = Instant::now();
            t.stylesheet(sheet(rules)).unwrap();
            println!(
                "ui-bench,{count},cascade,{trial},{}",
                start.elapsed().as_nanos()
            );
            let start = Instant::now();
            t.layout([768., 600.]).unwrap();
            println!(
                "ui-bench,{count},layout,{trial},{}",
                start.elapsed().as_nanos()
            );
            let start = Instant::now();
            std::hint::black_box(t.hit([10., 10.]));
            println!(
                "ui-bench,{count},hit,{trial},{}",
                start.elapsed().as_nanos()
            );
            t.set_focus(if trial % 2 == 0 { Some(last) } else { None }, true);
            let start = Instant::now();
            t.layout([768., 600.]).unwrap();
            println!(
                "ui-bench,{count},focus-layout,{trial},{}",
                start.elapsed().as_nanos()
            );
            let start = Instant::now();
            t.layout([768., 600.]).unwrap();
            println!(
                "ui-bench,{count},idle,{trial},{}",
                start.elapsed().as_nanos()
            );
        }
    }
    let mut deep = WidgetTree::new();
    let mut parent = deep.root();
    for _ in 0..256 {
        parent = deep
            .add(
                parent,
                Widget::new("panel", "level").style("height", "100%"),
            )
            .unwrap();
    }
    deep.stylesheet(sheet("panel panel > panel {padding:0px;}"))
        .unwrap();
    let (fonts, font) = crate::text::tests::catalog();
    let mut painter = super::view::WidgetPainter::new(font, fonts);
    let mut frame = crate::presentation::PresentationFrame::new(Default::default());
    let mut samples = WidgetTree::new();
    for n in 0..100 {
        samples
            .add(
                samples.root(),
                Widget::new("label", &n.to_string())
                    .label(format!("Property {n}"))
                    .style("height", "18px"),
            )
            .unwrap();
    }
    samples.layout([400., 1800.]).unwrap();
    let mut buffer = TextBuffer::new(true, 65536);
    buffer.reset(&"e\u{301}".repeat(21000));
    for trial in 0..21 {
        let mut now = Instant::now();
        let mut sample = |count, stage: &str| {
            println!(
                "ui-bench,{count},{stage},{trial},{}",
                now.elapsed().as_nanos()
            );
            now = Instant::now();
        };
        deep.layout([700. + trial as f32, 600.]).unwrap();
        sample(256, "deep-resize");
        std::hint::black_box(visible_rows(100000, trial as f32 * 9000., 600., 32., 2));
        sample(100000, "virtual-range");
        buffer.key(Key::Backspace, false, false);
        buffer.undo();
        sample(63000, "unicode-delete-undo");
        let text = format!("Magnitude {trial}");
        painter.measure(&text, 16.).unwrap();
        sample(1, "text-cold");
        painter.measure(&text, 16.).unwrap();
        sample(1, "text-cached");
        frame.begin_frame(None);
        painter.paint(&samples, &mut frame.overlay());
        sample(100, "draw-list");
        let mut churn = WidgetTree::new();
        let parent = churn
            .add(churn.root(), Widget::new("panel", "collection"))
            .unwrap();
        for _ in 0..1000 {
            churn.add(parent, Widget::new("label", "item")).unwrap();
        }
        churn.remove(parent);
        sample(1000, "create-destroy");
    }
    let mut wide = WidgetTree::new();
    for n in 0..10000 {
        wide.add(
            wide.root(),
            Widget::new("button", &n.to_string())
                .label("Open")
                .style("height", "22px"),
        )
        .unwrap();
    }
    wide.layout([640., 220000.]).unwrap();
    for trial in 0..21 {
        let start = Instant::now();
        std::hint::black_box(wide.hit([5., 5.]));
        println!(
            "ui-bench,10000,all-visible-hit,{trial},{}",
            start.elapsed().as_nanos()
        );
    }
    let mut measured = WidgetTree::new();
    measured
        .stylesheet(sheet(
            "button{padding:5px;flex-shrink:0;} button:focus{background:#ffffff;}",
        ))
        .unwrap();
    let mut last = measured.root();
    for n in 0..1000 {
        last = measured
            .add(
                measured.root(),
                Widget::new("button", &n.to_string()).label(format!("Row {n}")),
            )
            .unwrap();
    }
    for trial in 0..21 {
        let start = Instant::now();
        measured
            .layout_measured([640. + trial as f32, 600.], &mut painter)
            .unwrap();
        println!(
            "ui-bench,1000,intrinsic-layout,{trial},{}",
            start.elapsed().as_nanos()
        );
        measured.set_focus(if trial % 2 == 0 { Some(last) } else { None }, true);
        let start = Instant::now();
        measured
            .layout_measured([640. + trial as f32, 600.], &mut painter)
            .unwrap();
        println!(
            "ui-bench,1000,paint-dirty,{trial},{}",
            start.elapsed().as_nanos()
        );
        assert_eq!(measured.layout_nodes, 0);
    }
}

#[test]
fn grapheme_navigation_and_deletion_survive_joining_clusters() {
    let mut b = TextBuffer::new(false, 128);
    for unit in ["e\u{301}", "👩‍🚀", "🇳🇴"] {
        b.reset(&format!("a{unit}z"));
        b.select_to(1, false);
        b.key(Key::ArrowRight, true, false);
        assert_eq!(&b.text()[b.selection()], unit);
        b.key(Key::Delete, false, false);
        assert_eq!(b.text(), "az");
        b.undo();
        assert_eq!(&b.text()[b.selection()], unit);
        b.key(Key::ArrowRight, false, false);
        b.key(Key::Backspace, false, false);
        assert_eq!(b.text(), "az");
    }
    b.reset("🇳x🇴");
    b.select_to(4, false);
    b.key(Key::Delete, false, false);
    assert_eq!(b.text(), "🇳🇴");
    assert_eq!(b.caret(), 8);
    assert!(!b.select_to(4, false));
}
#[test]
fn typed_overrides_focus_reveal_and_rounded_hits() {
    use super::gcss::{Length, Property};
    let mut t = WidgetTree::new();
    let root = t.root();
    let mut last = root;
    for _ in 0..4 {
        last = t
            .add(
                root,
                Widget::new("button", "row")
                    .property(Property::Height(Length::Px(40.)))
                    .unwrap(),
            )
            .unwrap();
    }
    t.stylesheet(sheet(
        ":root { overflow:auto; } button {height:80px; flex-shrink:0; border-radius:10px;}",
    ))
    .unwrap();
    t.layout([100., 80.]).unwrap();
    t.scroll_into_view(last);
    t.layout([100., 80.]).unwrap();
    assert_eq!(t.scroll_offset(root), Some([0., 80.]));
    assert_eq!(t.bounds(last).unwrap().bounds(), [0., 40., 100., 40.]);
    assert_ne!(t.hit([0., 40.]), Some(last));
    assert_eq!(t.hit([20., 45.]), Some(last));
    assert_eq!(
        t.cascade_trace(last, "height").last().unwrap(),
        "inline  40px"
    );
    assert!(
        Widget::new("label", "bad")
            .property(Property::Gap(f32::NAN))
            .is_err()
    );
    assert!(!t.scroll_by(root, [0., f32::NAN]));
}

#[test]
fn stylesheet_positions_control_geometry_and_visibility() {
    let mut t = WidgetTree::new();
    let id = t.add(t.root(), Widget::new("label", "pin")).unwrap();
    t.stylesheet(sheet(
        "#pin {position:absolute; left:50%; top:8px; width:25%; height:20px;}",
    ))
    .unwrap();
    t.layout([200., 100.]).unwrap();
    assert_eq!(t.bounds(id).unwrap().bounds(), [100., 8., 50., 20.]);
    super::controls::show(&mut t, id, false);
    t.layout([200., 100.]).unwrap();
    assert_ne!(t.hit([105., 10.]), Some(id));
}
#[test]
fn numeric_steps_and_radio_selection() {
    let mut n = super::controls::NumericControl::new(-1.0..=4., 0.25, 0.).unwrap();
    n.position(0.51);
    assert_eq!(n.value(), 1.5);
    n.nudge(-1);
    assert_eq!(n.value(), 1.25);
    assert!(!n.commit(f64::NAN));
    n.position(20.);
    assert_eq!(n.value(), 4.);
    let mut t = WidgetTree::new();
    let ids = ["a", "b"].map(|v| t.add(t.root(), Widget::new("radio", v)).unwrap());
    assert!(super::controls::select_one(&mut t, &ids, ids[1]));
    assert!(t.widget(ids[1]).unwrap().checked);
    t.edit(ids[0], |w| w.disabled = true);
    assert!(!super::controls::select_one(&mut t, &ids, ids[0]));
}

#[test]
fn incremental_hit_order_tracks_clipping_and_modal_state() {
    use super::UiRect;
    let mut tree = WidgetTree::new();
    let root = tree.root();
    let panel = tree
        .add(
            root,
            Widget::new("panel", "panel").at(UiRect::new([0., 0., 80., 80.]).unwrap()),
        )
        .unwrap();
    let back = tree
        .add(
            panel,
            Widget::new("button", "back").at(UiRect::new([20., 20., 90., 60.]).unwrap()),
        )
        .unwrap();
    let front = tree
        .add(
            panel,
            Widget::new("button", "front").at(UiRect::new([30., 25., 80., 50.]).unwrap()),
        )
        .unwrap();
    tree.stylesheet(sheet(
        "button:focus {background:#ff0000;} button:focus-visible {color:#0000ff;}",
    ))
    .unwrap();
    tree.layout([120., 100.]).unwrap();
    assert_eq!(tree.order(), &[root, panel, back, front]);
    assert_eq!(tree.clipped(front).unwrap().bounds(), [30., 25., 50., 50.]);
    assert_eq!(tree.hit([40., 40.]), Some(front));
    assert_eq!(tree.hit([81., 40.]), Some(root));

    tree.set_focus(Some(front), true);
    tree.layout([120., 100.]).unwrap();
    assert_eq!((tree.resolved, tree.layout_nodes), (1, 0));
    assert_eq!(tree.hit([40., 40.]), Some(front));
    assert!(tree.computed(front).unwrap().background.components()[0] > 0.9);
    assert!(matches!(tree.route(&press(40.,40.,true),1.),Some(Action::Press(id,_)) if id==front));
    assert_eq!(
        tree.route(&InputEvent::CaptureChanged(crate::CaptureChange::Lost), 1.),
        Some(Action::Cancel(front))
    );
    assert_eq!(tree.route(&press(40., 40., false), 1.), None);
    tree.set_modal(Some(back));
    assert_eq!(tree.hit([40., 40.]), Some(back));
    tree.remove(back);
    assert_eq!(tree.hit([40., 40.]), Some(front));

    super::controls::show(&mut tree, root, false);
    tree.layout([120., 100.]).unwrap();
    assert_eq!(tree.hit([40., 40.]), None);
}

#[test]
fn intrinsic_button_includes_measured_ink_padding_and_border() {
    let (fonts, font) = crate::text::tests::catalog();
    let mut painter = super::view::WidgetPainter::new(font, fonts);
    for (size, padding, border) in [(12, 2, 1), (16, 5, 2), (20, 8, 3), (25, 6, 4)] {
        let mut t = WidgetTree::new();
        let b = t
            .add(t.root(), Widget::new("button", "action").label("Remove"))
            .unwrap();
        t.stylesheet(sheet(&format!("button {{ position:absolute; width:100px; left:10px; top:20px;
            font-size:{size}px; padding:{padding}px; border-width:{border}px; border-radius:16px; }}"))).unwrap();
        t.layout_measured([400., 300.], &mut painter).unwrap();
        let measured = painter.measure("Remove", size as f32).unwrap().metrics();
        let [x, y, w, h] = t.bounds(b).unwrap().bounds();
        assert_eq!([x, y, w], [10., 20., 100.]);
        let style = t.computed(b).unwrap();
        assert_eq!(h, painter.intrinsic_size("Remove", style).unwrap()[1]);
        assert!(h - 2. * (padding + border) as f32 >= measured.size()[1] - 0.0001);
        // An explicit outer height keeps its value even if it is too short.
        t.edit(b, |w| {
            w.overrides.insert("height".into(), "12px".into());
        });
        t.layout_measured([400., 300.], &mut painter).unwrap();
        assert_eq!(t.bounds(b).unwrap().bounds()[3], 12.);
    }
}
#[test]
fn invalid_interaction_style_keeps_other_computed_widgets_and_geometry_intact() {
    let mut t = WidgetTree::new();
    let a = t.add(t.root(), Widget::new("button", "a")).unwrap();
    let b = t.add(t.root(), Widget::new("button", "b")).unwrap();
    t.stylesheet(sheet("#b:focus { width: var(--outside-scope); }"))
        .unwrap();
    t.layout([200., 150.]).unwrap();
    t.edit(a, |w| {
        w.overrides.insert("height".into(), "92px".into());
    });
    t.set_focus(Some(b), true);
    let original = t.bounds(a).unwrap();
    assert!(t.layout([200., 150.]).is_err());
    assert_eq!(t.computed(a).unwrap().height, super::gcss::Length::Auto);
    assert_eq!(t.bounds(a), Some(original));
    t.set_focus(None, true);
    t.layout([200., 150.]).unwrap();
    assert_eq!(t.bounds(a).unwrap().bounds()[3], 92.);
}

#[test]
fn keyboard_word_edits_preserve_graphemes_and_undo() {
    let mut buffer = TextBuffer::new(false, 100);
    let text = "blå cafe\u{301}  tom";
    assert!(buffer.reset(text));
    buffer.key(Key::ArrowLeft, false, true);
    assert_eq!(&buffer.text()[buffer.caret()..], "tom");
    buffer.key(Key::ArrowLeft, true, true);
    assert_eq!(&buffer.text()[buffer.selection()], "cafe\u{301}  ");
    buffer.key(Key::Backspace, false, true);
    assert_eq!(buffer.text(), "blå tom");
    buffer.undo();
    assert_eq!(buffer.text(), text);
    buffer.key(Key::Home, false, true);
    buffer.key(Key::Delete, false, true);
    assert_eq!(buffer.text(), "cafe\u{301}  tom");
}
#[test]
fn scrollbar_thumb_and_tabs_retain_state() {
    use super::{
        UiRect,
        components::{Axis, Scrollbar, Tabs},
    };
    let mut t = WidgetTree::new();
    let root = t.root();
    let header1 = t
        .add(
            root,
            Widget::new("tab", "first").at(UiRect::new([0., 105., 40., 20.]).unwrap()),
        )
        .unwrap();
    let header2 = t
        .add(
            root,
            Widget::new("tab", "second").at(UiRect::new([50., 105., 40., 20.]).unwrap()),
        )
        .unwrap();
    let panel = t
        .add(
            root,
            Widget::new("list", "scroll")
                .style("overflow", "auto")
                .at(UiRect::new([0., 0., 80., 100.]).unwrap()),
        )
        .unwrap();
    t.add(
        panel,
        Widget::new("label", "extent").at(UiRect::new([0., 0., 60., 500.]).unwrap()),
    )
    .unwrap();
    let other = t.add(root, Widget::new("panel", "layout")).unwrap();
    let mut scroll = Scrollbar::attach(
        &mut t,
        root,
        panel,
        Axis::Vertical,
        Widget::new("slider", "bar").at(UiRect::new([80., 0., 15., 100.]).unwrap()),
    )
    .unwrap();
    let mut tabs = Tabs::new(vec![(header1, panel), (header2, other)]);
    tabs.select(&mut t, header1);
    t.layout([100., 130.]).unwrap();
    scroll.refresh(&mut t);
    t.layout([100., 130.]).unwrap();
    assert_eq!(t.hit([85., 10.]), Some(scroll.track()));
    assert!(scroll.route(&mut t, Action::Press(scroll.track(), [85., 10.])));
    assert!(scroll.route(&mut t, Action::Drag(scroll.track(), [85., 51.])));
    assert!((t.scroll_offset(panel).unwrap()[1] - 205.).abs() < 1e-4);
    tabs.select(&mut t, header2);
    t.layout([100., 130.]).unwrap();
    assert_eq!(t.clipped(panel).unwrap().bounds()[3], 0.);
    tabs.select(&mut t, header1);
    t.layout([100., 130.]).unwrap();
    assert!((t.scroll_offset(panel).unwrap()[1] - 205.).abs() < 1e-4);
    assert!(scroll.route(&mut t, Action::Drag(scroll.track(), [85., 150.])));
    assert_eq!(t.scroll_offset(panel), Some([0., 400.]));
}

#[test]
fn popup_placement_dismissal_and_tooltip_delay() {
    use super::{
        UiRect,
        components::{Popup, Tooltip},
        controls::show,
    };
    use std::time::{Duration, Instant};
    let mut t = WidgetTree::new();
    let root = t.root();
    let owner = t
        .add(
            root,
            Widget::new("button", "owner").at(UiRect::new([0., 0., 40., 24.]).unwrap()),
        )
        .unwrap();
    let panel = t
        .add(
            root,
            Widget::new("panel", "menu").style("visibility", "hidden"),
        )
        .unwrap();
    let item = t.add(panel, Widget::new("button", "choice")).unwrap();
    let tip = t
        .add(
            root,
            Widget::new("label", "tip")
                .style("visibility", "hidden")
                .style("pointer-events", "none"),
        )
        .unwrap();
    t.layout([320., 150.]).unwrap();
    let menu = Popup::new(owner, panel, vec![item]);
    t.set_focus(Some(owner), true);
    assert!(menu.open(&mut t, [310., 145.], [80., 60.], [320., 150.]));
    t.layout([320., 150.]).unwrap();
    assert_eq!(t.bounds(panel).unwrap().bounds(), [240., 90., 80., 60.]);
    assert_eq!(menu.input(&mut t, &press(10., 10., true), 1., 1.), None);
    assert!(!menu.is_open(&t));
    assert_eq!(t.focus(), Some(owner));
    t.layout([320., 150.]).unwrap();
    let mut tooltip = Tooltip::new(tip, Duration::from_millis(100));
    let start = Instant::now();
    assert!(!tooltip.update(&mut t, start, Some((owner, "Help")), [320., 150.]));
    assert!(tooltip.update(
        &mut t,
        start + Duration::from_millis(100),
        Some((owner, "Help")),
        [320., 150.]
    ));
    t.layout([320., 150.]).unwrap();
    assert_ne!(t.hit([10., 31.]), Some(tip));
    show(&mut t, root, false);
    assert!(tooltip.update(
        &mut t,
        start + Duration::from_millis(120),
        None,
        [320., 150.]
    ));
}

#[test]
fn flex_redistributes_clamped_growth_and_shrink() {
    let mut t = WidgetTree::new();
    let r = t.root();
    let a = t.add(r, Widget::new("button", "first")).unwrap();
    let b = t.add(r, Widget::new("button", "second")).unwrap();
    t.stylesheet(sheet(
        ":root{flex-direction:row;} button{width:40px;flex-grow:1;}
        #first{min-width:35px;max-width:45px;}",
    ))
    .unwrap();
    t.layout([120., 32.]).unwrap();
    assert_eq!(t.bounds(a).unwrap().bounds(), [0., 0., 45., 32.]);
    assert_eq!(t.bounds(b).unwrap().bounds(), [45., 0., 75., 32.]);
    t.layout([60., 32.]).unwrap();
    assert_eq!(t.bounds(a).unwrap().bounds()[2], 35.);
    assert_eq!(t.bounds(b).unwrap().bounds()[2], 25.);
}

#[test]
fn gcss_checks_unmatched_fallbacks_and_cascades_overflow_aliases() {
    let invalid =
        Stylesheet::parse("rules.gcss", b"#not-here:hover {height:var(--x, red);}").unwrap_err();
    assert_eq!(invalid.line, 1);
    assert!(Stylesheet::parse("rules.gcss", b"#not-here{padding:var(bad);}").is_err());
    let mut t = WidgetTree::new();
    let id = t.add(t.root(), Widget::new("panel", "item")).unwrap();
    t.stylesheet(sheet(
        "panel{overflow-y:auto;} #item {overflow:hidden; height:var(--x, var(--y, 38px));}",
    ))
    .unwrap();
    t.layout([100., 100.]).unwrap();
    assert!(!t.computed(id).unwrap().scroll);
    assert_eq!(t.bounds(id).unwrap().bounds()[3], 38.);
    assert!(
        t.cascade_trace(id, "overflow-y")
            .last()
            .unwrap()
            .ends_with("hidden")
    );
}

#[test]
fn recycled_rows_only_activate_the_original_logical_key() {
    let mut selection = super::components::RowSelection::default();
    selection.press(Some(50000));
    assert!(!selection.activate(220, false));
    assert_eq!(selection.selected(), None);
    assert!(selection.activate(50000, true));
    assert_eq!(selection.selected(), Some(50000));
    selection.press(Some(22));
    selection.retain(|key| key != 22);
    assert!(!selection.activate(22, false));
    assert_eq!(selection.selected(), Some(50000));
    selection.retain(|key| key != 50000);
    assert_eq!(selection.selected(), None);
}

fn location(x: f64, y: f64) -> PointerLocation {
    PointerLocation::from_physical(
        PhysicalPoint([x, y]),
        WindowMetrics::new([400, 300], 1.).unwrap(),
    )
    .unwrap()
}

#[test]
fn passive_geometry_preserves_drafts_and_routes_to_children() {
    let mut t = WidgetTree::new();
    let panel = t.add(t.root(), Widget::new("panel", "p")).unwrap();
    let child = t.add(panel, Widget::new("button", "child")).unwrap();
    let field = t.add(panel, Widget::new("field", "draft")).unwrap();
    let viewport = t.add(panel, Widget::new("viewport", "world")).unwrap();
    t.stylesheet(sheet(
        "panel{height:190px;} button,field,viewport{height:40px;}
    panel:hover, panel:focus, panel:hover button {font-size:35px;}
    button:hover{font-size:23px;} button:active{font-size:24px;}
    field:focus{font-size:19px;} field:focus-visible{font-size:21px;}
    button:disabled{font-size:25px;}",
    ))
    .unwrap();
    let layout = |t: &mut WidgetTree| t.layout([200., 200.]).unwrap();
    layout(&mut t);
    let base = t.computed(panel).unwrap().font_size;
    t.route(&press(8., 60., true), 1.);
    t.route(&press(8., 60., false), 1.);
    layout(&mut t);
    assert_eq!(t.computed(field).unwrap().font_size, 19.);
    t.route(&InputEvent::PointerMoved(location(8., 160.)), 1.);
    assert_eq!(t.hit([8., 160.]), Some(panel));
    for down in [true, false] {
        assert_eq!(t.route(&press(8., 160., down), 1.), None);
    }
    layout(&mut t);
    assert_eq!(
        (t.hover(), t.capture(), t.focus()),
        (None, None, Some(field))
    );
    assert_eq!(t.computed(panel).unwrap().font_size, base);
    t.route(&InputEvent::PointerMoved(location(8., 20.)), 1.);
    layout(&mut t);
    assert_eq!(t.hover(), Some(child));
    assert_eq!(t.computed(child).unwrap().font_size, 23.);
    t.route(&press(8., 20., true), 1.);
    layout(&mut t);
    assert_eq!(t.computed(child).unwrap().font_size, 24.);
    assert_eq!(
        t.route(&press(8., 20., false), 1.),
        Some(Action::Activate(child))
    );
    let tab = InputEvent::Key {
        key: Key::Tab,
        modifiers: Default::default(),
        transition: crate::KeyTransition::Pressed,
        origin: InputOrigin::Native,
    };
    assert_eq!(t.route(&tab, 1.), Some(Action::Focus(Some(field))));
    layout(&mut t);
    assert_eq!(t.computed(field).unwrap().font_size, 21.);
    t.edit(child, |w| w.disabled = true);
    layout(&mut t);
    assert_eq!(t.hover(), None);
    assert_eq!(t.computed(child).unwrap().font_size, 25.);
    t.route(&press(8., 100., true), 1.);
    assert_eq!(t.capture(), Some(viewport));
    t.edit(viewport, |w| {
        w.overrides.insert("visibility".into(), "hidden".into());
    });
    layout(&mut t);
    assert_eq!((t.capture(), t.focus()), (None, None));
    assert_eq!(t.route(&tab, 1.), Some(Action::Focus(Some(field))));
}

#[test]
fn wheel_chains_through_passive_surfaces_and_custom_policy_is_independent() {
    let mut t = WidgetTree::new();
    let root = t.root();
    let inner = t.add(root, Widget::new("panel", "inner")).unwrap();
    t.add(inner, Widget::new("label", "text")).unwrap();
    let custom = t.add(root, Widget::new("panel", "custom")).unwrap();
    t.edit(custom, |w| {
        w.focusable = true;
        w.interaction.activate = true;
    });
    t.stylesheet(sheet(":root,#inner{overflow:auto;} panel{height:80px;flex-shrink:0;} label{height:110px;flex-shrink:0;}")).unwrap();
    let wheel = InputEvent::Wheel(crate::WheelEvent {
        delta: crate::WheelDelta::Lines([0., -1.]),
        position: Some(crate::WheelPosition::AtMessage(location(8., 8.))),
        modifiers: Default::default(),
        phase: crate::ScrollPhase::Moved,
    });
    for target in [inner, root] {
        t.layout([120., 100.]).unwrap();
        assert_eq!(t.route(&wheel, 1.), Some(Action::Scroll(target)));
    }
    t.layout([120., 100.]).unwrap();
    t.route(&press(8., 70., true), 1.);
    assert_eq!((t.focus(), t.capture()), (None, None));
    assert_eq!(
        t.route(&press(8., 70., false), 1.),
        Some(Action::Activate(custom))
    );
    t.set_focus(Some(custom), true);
    assert_eq!(t.focus(), Some(custom));
}

#[test]
fn incremental_matches_full_cascade_and_clipped_hit_order() {
    let mut tree = WidgetTree::new();
    let panel = tree
        .add(tree.root(), Widget::new("panel", "parent"))
        .unwrap();
    let rules = sheet(
        "#parent{height:160px;overflow:auto;} #parent:selected{font-size:21px;--indent:8px;} #parent button{padding:var(--indent, 2px); border-radius:6px; height:35px;flex-shrink:0;} #parent:selected button:focus{font-size:24px;}",
    );
    let ids: Vec<_> = (0..30)
        .map(|i| {
            tree.add(panel, Widget::new("button", &format!("a{i}")))
                .unwrap()
        })
        .collect();
    tree.stylesheet(rules.clone()).unwrap();
    let mut seed = 17_u32;
    for i in 0..60 {
        tree.edit(panel, |w| w.selected = i % 2 == 0);
        tree.edit(ids[4], |w| w.disabled = i % 3 == 0);
        tree.set_modal((i % 4 == 0).then_some(panel));
        tree.set_focus(Some(ids[i % ids.len()]), true);
        tree.scroll_by(panel, [0., if i % 7 == 0 { -30. } else { 12. }]);
        let size = [180. + i as f32, 175.];
        tree.layout(size).unwrap();
        let snapshot = |t: &WidgetTree| {
            ids.iter()
                .map(|&id| (t.computed(id).unwrap().clone(), t.bounds(id), t.clipped(id)))
                .collect::<Vec<_>>()
        };
        let before = snapshot(&tree);
        for _ in 0..100 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let p = [(seed % 255) as f32, ((seed >> 12) % 200) as f32];
            assert_eq!(tree.hit(p), tree.reference_hit(p));
        }
        tree.stylesheet(rules.clone()).unwrap();
        tree.layout(size).unwrap();
        assert_eq!(before, snapshot(&tree));
    }
}

#[test]
#[ignore = "release hit measurements"]
fn studio_hit_matrix() {
    use std::{hint::black_box, time::Instant};
    let mut tree = WidgetTree::new();
    let panel = tree
        .add(
            tree.root(),
            Widget::new("panel", "surface")
                .style("height", "100%")
                .style("overflow", "auto"),
        )
        .unwrap();
    let mut last = panel;
    for i in 0..10000 {
        last = tree
            .add(
                panel,
                Widget::new("button", &format!("r{i}"))
                    .style("height", "10px")
                    .style("flex-shrink", "0"),
            )
            .unwrap();
    }
    let size = [400., 100000.];
    tree.layout(size).unwrap();
    for (kind, p) in [
        ("best", [5., 99995.]),
        ("worst", [5., 5.]),
        ("miss", [415., 0.]),
        ("moving-overlap", [5., 5.]),
        ("modal", [5., 5.]),
        ("scrolled", [5., 50.]),
    ] {
        if kind == "modal" {
            tree.set_modal(Some(last));
        }
        if kind == "scrolled" {
            tree.set_modal(None);
            tree.layout([400., 480.]).unwrap();
            tree.scroll_by(panel, [0., 1230.]);
            tree.layout([400., 480.]).unwrap();
        }
        for trial in 0..31 {
            if kind == "moving-overlap" {
                let start = Instant::now();
                tree.edit(last, |w| {
                    w.absolute = super::UiRect::new([(trial % 3) as f32, 0., 50., 10.])
                });
                tree.layout(size).unwrap();
                println!(
                    "ui-bench,10000,move-layout,{trial},{}",
                    start.elapsed().as_nanos()
                );
            }
            assert_eq!(tree.hit(p), tree.reference_hit(p));
            for (label, hit) in [
                (
                    "cached",
                    WidgetTree::hit as fn(&WidgetTree, [f32; 2]) -> Option<WidgetId>,
                ),
                ("reference", WidgetTree::reference_hit),
            ] {
                let start = Instant::now();
                for _ in 0..10 {
                    black_box(hit(&tree, black_box(p)));
                }
                println!(
                    "ui-bench,10000,{kind}-{label},{trial},{}",
                    start.elapsed().as_nanos() / 10
                );
            }
        }
    }
}

#[test]
fn field_byte_at_handles_stale_ids_and_unrepresentable_clip_bounds_without_panicking() {
    let (fonts, face) = crate::text::tests::catalog();
    let mut painter = super::view::WidgetPainter::new(face, fonts);
    let mut tree = WidgetTree::new();
    let root = tree.root();
    let removed = tree.add(root, Widget::new("field", "gone")).unwrap();
    let extreme = tree
        .add(
            root,
            Widget::new("field", "extreme")
                .at(super::UiRect::new([-2e38, 0.0, 2e38, 20.0]).unwrap()),
        )
        .unwrap();
    tree.layout([400., 300.]).unwrap();
    assert!(tree.remove(removed));

    let mut buf = TextBuffer::new(false, 64);
    buf.reset("hello world");
    // Stale/removed WidgetId must not panic and returns 0.
    assert_eq!(painter.field_byte_at(&tree, removed, &buf, [10., 10.]), 0);
    // Extreme/unrepresentable clip arithmetic must fall back to an empty clip safely.
    let idx = painter.field_byte_at(&tree, extreme, &buf, [0., 0.]);
    assert!(idx <= buf.text().len());
}

#[test]
fn layout_clears_stale_pseudo_class_styles_in_the_same_pass() {
    let mut t = WidgetTree::new();
    let panel = t.add(t.root(), Widget::new("panel", "container")).unwrap();
    let btn = t.add(panel, Widget::new("button", "action")).unwrap();
    // Pseudo-class rules affect properties that `:disabled` does NOT override,
    // so stale pseudo-class state is immediately observable in `computed()`.
    t.stylesheet(sheet(
        "panel{height:120px;} button{height:40px; border-width:0px; opacity:1; padding:0px;}
        button:focus{border-width:4px;}
        button:hover{opacity:0.5;}
        button:active{padding:9px;}
        button:disabled{color:#112233;}",
    ))
    .unwrap();
    t.layout([200., 200.]).unwrap();

    // Hover, press, and focus the button.
    let pos = PointerLocation::from_physical(
        PhysicalPoint([10., 10.]),
        WindowMetrics::new([200, 200], 1.).unwrap(),
    )
    .unwrap();
    t.route(&InputEvent::PointerMoved(pos), 1.);
    t.route(&press(10., 10., true), 1.);
    t.layout([200., 200.]).unwrap();
    assert_eq!(t.focus(), Some(btn));
    assert_eq!(t.hover(), Some(btn));
    assert_eq!(t.capture(), Some(btn));
    assert_eq!(t.computed(btn).unwrap().border, 4.);
    assert_eq!(t.computed(btn).unwrap().opacity, 0.5);
    assert_eq!(t.computed(btn).unwrap().padding, [9.; 4]);

    // Disabling the button must clear focus/hover/active AND re-resolve its styles
    // in the very same `layout()` pass (no 1-frame stale pseudo-classes).
    t.edit(btn, |w| w.disabled = true);
    t.layout([200., 200.]).unwrap();
    assert_eq!((t.focus(), t.hover(), t.capture()), (None, None, None));
    assert_eq!(t.computed(btn).unwrap().border, 0.);
    assert_eq!(t.computed(btn).unwrap().opacity, 1.);
    assert_eq!(t.computed(btn).unwrap().padding, [0.; 4]);

    // Re-enable, focus again, then hide the parent container: focus and `:focus`
    // border must clear in the same `layout()` pass.
    t.edit(btn, |w| w.disabled = false);
    t.layout([200., 200.]).unwrap();
    t.set_focus(Some(btn), true);
    t.layout([200., 200.]).unwrap();
    assert_eq!(t.computed(btn).unwrap().border, 4.);
    t.edit(panel, |w| {
        w.overrides.insert("visibility".into(), "hidden".into());
    });
    t.layout([200., 200.]).unwrap();
    assert_eq!(t.focus(), None);
    assert_eq!(t.computed(btn).unwrap().border, 0.);
}

#[test]
fn keyboard_activation_respects_widget_eligibility() {
    let mut t = WidgetTree::new();
    let btn = t.add(t.root(), Widget::new("button", "go")).unwrap();
    let modal_box = t.add(t.root(), Widget::new("panel", "modal")).unwrap();
    t.layout([200., 200.]).unwrap();
    t.set_focus(Some(btn), true);

    let key = |k| InputEvent::Key {
        key: k,
        modifiers: Default::default(),
        transition: crate::KeyTransition::Pressed,
        origin: InputOrigin::Native,
    };
    assert_eq!(t.route(&key(Key::Space), 1.), Some(Action::Activate(btn)));
    assert_eq!(t.route(&key(Key::Enter), 1.), Some(Action::Activate(btn)));

    // Disabling between layouts must immediately block Space/Enter activation.
    t.edit(btn, |w| w.disabled = true);
    assert_eq!(t.route(&key(Key::Space), 1.), None);
    assert_eq!(t.route(&key(Key::Enter), 1.), None);

    // After layout, focus is cleared and activation stays blocked.
    t.layout([200., 200.]).unwrap();
    assert_eq!(t.route(&key(Key::Space), 1.), None);

    // Re-enable and verify modal scoping also blocks activation of outside widgets.
    t.edit(btn, |w| w.disabled = false);
    t.layout([200., 200.]).unwrap();
    t.set_focus(Some(btn), true);
    t.set_modal(Some(modal_box));
    assert_eq!(t.route(&key(Key::Enter), 1.), None);
}

#[test]
fn gcss_rejects_invalid_font_sizes_and_accepts_text_layout_bounds() {
    for bad in [
        "button { font-size: 0; }",
        "button { font-size: 0px; }",
        "button { font-size: 0.5px; }",
        "button { font-size: -12px; }",
        "button { font-size: 256.5px; }",
        "button { font-size: 300px; }",
    ] {
        assert!(
            Stylesheet::parse("bad.gcss", bad.as_bytes()).is_err(),
            "expected GCSS to reject `{bad}`"
        );
    }

    for good in [
        "button { font-size: 1px; }",
        "button { font-size: 16px; }",
        "button { font-size: 256px; }",
    ] {
        assert!(
            Stylesheet::parse("good.gcss", good.as_bytes()).is_ok(),
            "expected GCSS to accept `{good}`"
        );
    }

    // Variable-resolved out-of-range font-size must also fail stylesheet application.
    let mut t = WidgetTree::new();
    let _btn = t.add(t.root(), Widget::new("button", "b")).unwrap();
    for bad_var in [
        ":root { --sz: 0px; } button { font-size: var(--sz); }",
        ":root { --sz: 512px; } button { font-size: var(--sz); }",
    ] {
        let parsed = Stylesheet::parse("var.gcss", bad_var.as_bytes()).unwrap();
        assert!(
            t.stylesheet(parsed).is_err(),
            "expected resolved `{bad_var}` to fail"
        );
    }
}
