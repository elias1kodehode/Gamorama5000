//! Release-only observation, opt in with the ignored test named below.
use super::*;
use scene::{Document, Object, Representation};
use std::{hint::black_box, time::Instant};

fn workload(n: usize) -> Document {
    let mut d = Document::empty();
    d.step.gravity = [0.; 2];
    let cols = (n as f64).sqrt().ceil() as usize;
    for i in 0..n {
        let mut o = Object::platform(&format!("Tile {i}"), [(i % cols) as f64, (i / cols) as f64]);
        o.half = [0.2; 2];
        o.kind = physics::BodyKind::Dynamic;
        d.objects.insert(i, o);
    }
    d
}

#[test]
#[ignore = "release performance observation"]
fn studio_release_workloads() {
    let mut a = Studio::new(false, false, 1.);
    a.size = [1280., 720.];
    a.arrange();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/studio-003");
    std::fs::create_dir_all(&root).unwrap();
    for n in [10, 100, 1000] {
        let file = root.join(format!("grid-{n}.scene"));
        for i in 0..=25 {
            macro_rules! time {
                ($name:literal,$expr:expr) => {{
                    let start = Instant::now();
                    let value = black_box($expr);
                    let ns = start.elapsed().as_nanos();
                    if i > 0 {
                        println!("bench,{n},{i},{},{ns}", $name);
                    }
                    value
                }};
            }
            let doc = time!("document", workload(n));
            time!("validate_build", Representation::build(&doc).unwrap());
            time!("replace", a.scene.replace(doc).unwrap());
            time!(
                "save_sync",
                storage::save(&mut a.scene, &file, true).unwrap()
            );
            time!("load", storage::load(&mut a.scene, &file).unwrap());
            time!("play", a.scene.play());
            assert_eq!(a.scene.mode, Mode::Playing);
            time!("tick", a.scene.tick().unwrap());
            assert_eq!(time!("runtime_pick", a.scene.pick([0.; 2])), Some(0));
            time!("stop", a.scene.stop());
            time!("marquee", a.scene.marquee([-1.; 2], [2000.; 2], false));
            assert_eq!(a.scene.selection.len(), n);
            time!("hierarchy_layout", {
                a.update_labels();
                a.layout_ui()
            });
            time!("history_clone", a.scene.doc.clone());
            time!("group_commit", {
                a.scene.begin_manipulation(ToolMode::Translate);
                let mut pose = a.scene.actual();
                pose.position[0] += 0.25;
                a.scene.preview(pose, a.scene.draft.half);
                assert_eq!(
                    a.scene.finish_manipulation(),
                    Some("commit-gesture"),
                    "{}",
                    a.scene.status
                );
            });
            time!("undo", a.scene.undo());
            let ticket = time!("prediction_submit", a.scene.submit(|| {}).unwrap());
            let result = time!("prediction_wait", ticket.wait().unwrap());
            assert_eq!(result.outcome.unwrap().trajectory.len(), 601);
            if i == 1 {
                println!("payload,{n},{}", storage::encode(&a.scene.doc).len());
            }
        }
    }
}

#[test]
#[ignore = "release group and hierarchy measurements"]
fn studio_group_matrix() {
    let mut a = Studio::new(false, false, 1.);
    a.size = [1280., 720.];
    a.arrange();
    for n in [1, 10, 100, 256, 512, 1000, 4096] {
        for family in ["sparse", "dense", "mixed", "rejected", "small"] {
            for tool in [ToolMode::Translate, ToolMode::Rotate] {
                let size = if family == "small" { 4096 } else { n };
                let mut doc = workload(size);
                if family == "dense" || family == "mixed" {
                    for (&i, o) in &mut doc.objects {
                        o.half = [0.499; 2];
                        o.circle = family == "mixed" && i % 2 == 0;
                    }
                }
                if family == "small" && n > 10 {
                    continue;
                }
                if family == "rejected" {
                    doc.objects.get_mut(&0).unwrap().half = [0.3, 0.15];
                    if n == 4096 {
                        doc.objects.remove(&(n - 1));
                    }
                    let offset = if matches!(tool, ToolMode::Translate) {
                        0.54
                    } else {
                        0.31
                    };
                    doc.objects
                        .insert(5000, Object::platform("Blocker", [offset, 0.]));
                    doc.objects.get_mut(&5000).unwrap().half = [0.04; 2];
                    if matches!(tool, ToolMode::Rotate) {
                        doc.objects.get_mut(&5000).unwrap().pose.position = [0.0, 0.31];
                    }
                }
                let keys: std::collections::BTreeSet<_> = doc
                    .objects
                    .keys()
                    .copied()
                    .filter(|&id| id != 5000)
                    .take(if family == "small" { n.min(10) } else { n })
                    .collect();
                for trial in 0..=25 {
                    macro_rules! stage {
                        ($label:literal,$op:expr) => {{
                            let start = Instant::now();
                            let value = black_box($op);
                            let elapsed = start.elapsed().as_nanos();
                            if trial > 0 {
                                println!(
                                    "matrix,{n},{size},{},{family},{tool:?},{trial},{},{elapsed}",
                                    keys.len(),
                                    $label
                                );
                            }
                            value
                        }};
                    }
                    a.scene.replace(doc.clone()).unwrap();
                    a.filter.reset("");
                    a.page = 0;
                    if family == "sparse" && matches!(tool, ToolMode::Translate) {
                        stage!("hierarchy", {
                            a.update_labels();
                            a.layout_ui();
                        });
                        if trial == 1 {
                            println!(
                                "widgets,{n},{},{}",
                                a.ui.order().len(),
                                a.ui.order()
                                    .iter()
                                    .filter(|&&id| {
                                        let [_, _, w, h] = a.ui.clipped(id).unwrap().bounds();
                                        w * h > 0.
                                    })
                                    .count()
                            );
                        }
                        stage!("focus", a.focus_row(n - 1, false));
                        stage!("filter", {
                            a.filter.reset("tile 1");
                            a.update_labels();
                            a.layout_ui();
                        });
                        stage!("page", {
                            a.filter.reset("");
                            a.page = n / 8;
                            a.update_labels();
                            a.layout_ui();
                        });
                        if n < 4096 {
                            stage!(
                                "insert",
                                a.scene.insert(vec![Object::platform("New", [-8., -8.])])
                            );
                            stage!("remove", a.scene.remove());
                            a.scene.replace(doc.clone()).unwrap();
                        }
                    }
                    stage!("select", a.scene.choose(keys.clone(), 0));
                    let before = a.scene.state(0);
                    a.scene.begin_manipulation(tool);
                    let mut pose = a.scene.actual();
                    match tool {
                        ToolMode::Translate => pose.position[0] += 0.25,
                        _ => {
                            pose.angle = if family == "small" {
                                -std::f64::consts::FRAC_PI_2
                            } else {
                                std::f64::consts::FRAC_PI_2
                            }
                        }
                    }
                    stage!("preview", a.scene.preview(pose, a.scene.draft.half));
                    let status = stage!("release", a.scene.finish_manipulation());
                    let rejected = family == "rejected" || keys.len() > 1000;
                    assert_eq!(
                        status,
                        Some(if rejected {
                            "reject-gesture"
                        } else {
                            "commit-gesture"
                        }),
                        "{n} {tool:?} {family} {}",
                        a.scene.status
                    );
                    assert_eq!(a.scene.selection, keys);
                    assert_eq!(a.scene.history(), usize::from(!rejected));
                    assert!(a.scene.finish_manipulation().is_none());
                    if trial == 1 {
                        println!(
                            "outcome,{n},{family},{tool:?},{:?},{},{},{},{}",
                            status,
                            a.scene.doc.digest(),
                            a.scene.history(),
                            a.scene.selection.len(),
                            a.scene.status
                        );
                    }
                    if rejected {
                        assert_eq!(a.scene.doc, doc);
                        assert_eq!(a.scene.state(0), before);
                    } else {
                        for &id in &keys {
                            assert_eq!(a.scene.doc.objects[&id].pose, a.scene.state(id).pose);
                        }
                        a.scene.undo();
                        assert_eq!(a.scene.doc, doc);
                        assert_eq!(a.scene.selection, keys);
                    }
                }
            }
        }
    }
}

#[test]
fn runtime_rejection_rolls_back_and_can_restart() {
    let mut a = Studio::new(false, false, 1.);
    a.size = [1280., 720.];
    a.arrange();
    let mut doc = Document::empty();
    doc.step.gravity = [0.; 2];
    doc.ccd.max_advances = 1;
    let mut barrier = Object::platform("Wall", [0.; 2]);
    barrier.half = [0.04, 4.];
    doc.objects.insert(0, barrier);
    for i in 0..10 {
        let mut o = Object::platform("Fast", [-0.25 - i as f64 * 0.035, -2. + i as f64 * 0.45]);
        o.kind = physics::BodyKind::Dynamic;
        o.half = [0.05; 2];
        o.circle = true;
        o.ccd = true;
        o.velocity.linear[0] = 225.;
        doc.objects.insert(i + 1, o);
    }
    a.scene.replace(doc.clone()).unwrap();
    for action in [Play, Launch] {
        a.transport(action);
        let states = |a: &Studio| (0..=10).map(|id| a.scene.state(id)).collect::<Vec<_>>();
        let before = states(&a);
        a.transport(Step);
        assert_eq!(a.scene.mode, Mode::Paused);
        assert_eq!(a.scene.stats.rejected, 1);
        assert_eq!(states(&a), before);
        assert!(a.scene.status.contains("CCD"));
        assert_eq!(a.scene.active().world.completed_ticks(), 0);
        a.tab(0);
        a.update_labels();
        a.layout_ui();
        assert_eq!(a.scene.doc, doc);
    }
    a.transport(Stop);
    assert!(a.scene.editing() && !a.scene.dirty());
}

#[test]
#[ignore = "release resource and lifecycle evidence"]
fn lifecycle_004() {
    let mut a = Studio::new(false, false, 1.);
    a.size = [1280., 720.];
    a.arrange();
    let initial_count = a.ui.order().len();
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/studio/stacks.scene");
    let mut batch = Instant::now();
    let group = workload(1000);
    for i in 0..1000 {
        let mut stage = Instant::now();
        macro_rules! sample {
            ($name:literal) => {{
                let ns = stage.elapsed().as_nanos();
                println!("cycle,{i},{},{ns}", $name);
                stage = Instant::now();
            }};
        }
        a.size = [
            [800., 600.],
            [1280., 720.],
            [1920., 1080.],
            [2560., 1440.],
            [3840., 2160.],
            [768., 1300.],
            [2600., 670.],
        ][i % 7];
        a.inspector_width = 280. + (i % 120) as f32;
        a.arrange();
        a.toggle_inspector();
        a.toggle_inspector();
        sample!("resize");
        a.tab(i % 4);
        a.update_labels();
        a.layout_ui();
        sample!("tab");
        assert!(themes(i % 2 == 0).reload(&mut a.ui, true).unwrap());
        a.layout_ui();
        let play = a.ui.computed(a.ids[&Play]).unwrap().clone();
        assert!(ui::gcss::Stylesheet::parse("bad.gcss", b"button{width:bogus;}").is_err());
        assert_eq!(a.ui.computed(a.ids[&Play]).unwrap(), &play);
        sample!("theme");
        a.prompt(files::Prompt::Unsaved);
        assert_eq!(a.ui.modal(), Some(a.group));
        a.cancel_file_action();
        assert!(a.ui.modal().is_none());
        sample!("modal");
        a.scene.replace(Document::empty()).unwrap();
        a.scene.insert(vec![Object::platform("One", [0.; 2])]);
        let old = a.scene.state(a.scene.selected);
        a.scene.remove();
        assert!(a.scene.doc.objects.is_empty());
        a.scene.undo();
        assert_eq!(a.scene.state(a.scene.selected).pose, old.pose);
        assert_ne!(a.scene.state(a.scene.selected).collider, old.collider);
        a.scene.redo();
        assert!(a.scene.doc.objects.is_empty());
        storage::load(&mut a.scene, &sample).unwrap();
        sample!("edit-load");
        let doc = a.scene.doc.clone();
        let author = a.scene.state(0);
        a.scene.predict();
        a.scene.invalidate();
        a.transport(Play);
        assert_ne!(a.scene.state(0).collider, author.collider);
        a.scene.tick().unwrap();
        a.transport(Play);
        assert_eq!(a.scene.mode, Mode::Paused);
        a.transport(Play);
        a.transport(Launch);
        assert_eq!(a.scene.active().world.completed_ticks(), 0);
        a.transport(Stop);
        assert_eq!(a.scene.state(0), author);
        assert_eq!(a.scene.doc, doc);
        assert_eq!(a.scene.history(), 0);
        sample!("transport");
        if i % 4 == 0 {
            a.scene.replace(group.clone()).unwrap();
            a.scene.marquee([-1.; 2], [100.; 2], false);
            a.scene.begin_manipulation(ToolMode::Translate);
            let mut pose = a.scene.actual();
            pose.position[0] += 0.25;
            a.scene.preview(pose, a.scene.draft.half);
            assert_eq!(a.scene.finish_manipulation(), Some("commit-gesture"));
            a.scene.undo();
            assert_eq!(a.scene.doc, group);
            assert_eq!(a.scene.selection.len(), 1000);
        }
        assert_eq!(a.ui.order().len(), initial_count);
        let queue = a.scene.queue();
        assert!(queue.0 <= 2 && queue.1 <= 2);
        if i % 25 == 24 {
            println!(
                "lifetime,{i},{},{},{},{},{},{}",
                batch.elapsed().as_nanos(),
                a.ui.order().len(),
                queue.0,
                queue.1,
                a.scene.history(),
                stage.elapsed().as_nanos()
            );
            batch = Instant::now();
        }
    }
}

#[test]
fn browser_at_responsive_sizes_and_inspector_draft_isolation() {
    let mut a = Studio::new(false, false, 1.);
    for size in [
        [800., 600.],
        [1280., 720.],
        [1920., 1080.],
        [2560., 1440.],
        [3840., 2160.],
        [660., 1040.],
        [2600., 660.],
    ] {
        a.size = size;
        a.arrange();
        let camera = a.camera;
        let pose = a.scene.actual();
        let projection = a.projection();
        let point = projection.world(projection.project(pose.position));
        assert_eq!(a.scene.pick(point), Some(a.scene.selected));
        a.scene.begin_manipulation(ToolMode::Translate);
        a.gesture = Some(Gesture::Viewport([0.; 2]));
        let mut changed = pose;
        changed.position[0] += 0.5;
        a.scene.preview(changed, a.scene.draft.half);
        a.numbers
            .get_mut(&inspector::Property::X)
            .unwrap()
            .reset("1e--");
        a.prompt(files::Prompt::OpenPath);
        a.update_labels();
        a.layout_ui();
        for id in [
            FilePath,
            Keep,
            Confirm,
            Browse(browser::Command::Native),
            Browse(browser::Command::Search),
        ] {
            let w = a.ids[&id];
            let [_, _, width, height] = a.ui.clipped(w).unwrap().bounds();
            assert!(
                height > 20. && width > 35.,
                "{id:?} {size:?} {width} {height}"
            );
        }
        a.cancel_file_action();
        assert_eq!(a.scene.history(), 0);
        assert_eq!(a.scene.actual(), pose);
        assert_eq!(a.scene.draft.pose, pose);
        assert_eq!(a.camera.center, camera.center);
        assert_eq!(a.camera.zoom, camera.zoom);
    }
}
