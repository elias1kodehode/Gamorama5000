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
