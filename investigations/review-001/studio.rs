#![allow(dead_code)]
#[path = "../src/studio/scene.rs"]
mod scene;
#[path = "../src/studio/storage.rs"]
mod storage;

use gamorama5000_engine::physics::BodyKind;
use scene::{Document, Object, Scene};
use std::{collections::BTreeSet, fs, path::Path};

/* TOOL_MODE */

fn draft_paths() {
    for (route, preserve_non_geometry) in [
        ("cancel", false), ("noop", false), ("blocked", false), ("cancel-with-name", true),
    ] {
        let mut scene = Scene::new();
        let document = scene.doc.clone();
        let original = scene.actual();
        scene.draft.pose.angle = 0.3;
        scene.draft.half[0] *= 0.8;
        if preserve_non_geometry {
            scene.draft.name = "Preserve pending name".into();
        }
        scene.invalidate();
        assert!(scene.dirty());
        scene.begin_manipulation(ToolMode::Translate);
        match route {
            "noop" => assert_eq!(scene.finish_manipulation(), Some("unchanged-gesture")),
            "blocked" => {
                let mut pose = original;
                pose.position = document.objects[&1].pose.position;
                scene.preview(pose, scene.draft.half);
                assert_eq!(scene.finish_manipulation(), Some("reject-gesture"));
            }
            _ => assert!(scene.cancel_manipulation()),
        }
        assert_eq!(scene.doc, document);
        assert_eq!(scene.history(), 0);
        assert_eq!(scene.draft.half, document.objects[&0].half);
        assert_eq!(scene.draft.pose, original);
        assert_eq!(scene.dirty(), preserve_non_geometry);
        println!("draft {route}: original geometry restored, dirty={} name={}", scene.dirty(), scene.draft.name);
    }
}

fn numeric_angle() {
    for pending in [false, true] {
        let mut scene = Scene::new();
        let original = scene.doc.clone();
        scene.draft.sensor = pending;
        scene.invalidate();
        // Mirror the accepted Enter branch after text parsing.
        let mut pose = scene.actual();
        pose.angle = 12.0_f64.to_radians();
        scene.begin_manipulation(ToolMode::Rotate);
        scene.preview(pose, scene.draft.half);
        assert_eq!(scene.finish_manipulation(), Some("commit-gesture"));
        assert_eq!(scene.doc.objects[&0].pose.angle, pose.angle);
        assert_eq!(scene.history(), 1);
        assert!(!scene.doc.objects[&0].sensor);
        assert_eq!(scene.draft.sensor, pending);
        if pending {
            scene.apply();
            assert!(scene.doc.objects[&0].sensor);
            assert_eq!(scene.history(), 2);
            scene.undo();
            assert_eq!(scene.doc.objects[&0].pose.angle, pose.angle);
        }
        scene.undo();
        assert_eq!(scene.doc, original);
        println!("numeric angle pending={pending}: published immediately; grouped undo required {} entries",
            if pending { 2 } else { 1 });
    }
}

fn clearance_budget() {
    let mut grid = Document::empty();
    for index in 0..4096 {
        let mut object = Object::platform("Box", [(index % 64) as f64, (index / 64) as f64]);
        object.kind = BodyKind::Dynamic;
        object.half = [0.18; 2];
        grid.objects.insert(index, object);
    }
    for (count, first_sensor, expected) in [
        (244, false, "commit-gesture"),
        (245, false, "reject-gesture"),
        (245, true, "commit-gesture"),
    ] {
        let mut scene = Scene::new();
        let mut fixture = grid.clone();
        fixture.objects.get_mut(&0).unwrap().sensor = first_sensor;
        scene.replace(fixture.clone()).unwrap();
        scene.choose((0..count).collect::<BTreeSet<_>>(), 0);
        scene.begin_manipulation(ToolMode::Translate);
        let mut pose = scene.actual();
        pose.position[0] += 0.15;
        scene.preview(pose, scene.draft.half);
        let preview = scene.status.clone();
        let result = scene.finish_manipulation().unwrap();
        assert_eq!(result, expected);
        println!("group {count} first_sensor={first_sensor}: {preview} -> {}", scene.status);
        if result == "commit-gesture" {
            assert_eq!(scene.history(), 1);
            scene.undo();
        }
        assert_eq!(scene.history(), 0);
        assert_eq!(scene.doc, fixture);
    }
}

fn picker_interleaving() {
    let root = Path::new("test-tmp");
    for appeared_before_exists in [true, false] {
        let path = root.join(format!("race-{appeared_before_exists}.scene"));
        let mut scene = Scene::new();
        scene.draft.name = "Pending edit".into();
        let original = scene.doc.clone();
        let competing_bytes = b"competing writer fixture";
        // Start at the point where a picker has accepted a new path.
        assert!(!path.exists());
        if appeared_before_exists {
            fs::write(&path, competing_bytes).unwrap();
        }
        let overwrite = path.exists();
        if !appeared_before_exists {
            fs::write(&path, competing_bytes).unwrap();
        }
        let result = storage::save(&mut scene, &path, overwrite);
        let competitor_survives = fs::read(&path).unwrap() == competing_bytes;
        assert_eq!(result.is_ok(), appeared_before_exists);
        assert_ne!(competitor_survives, appeared_before_exists);
        assert_eq!(scene.history(), usize::from(appeared_before_exists));
        if !appeared_before_exists {
            assert_eq!(scene.doc, original);
            assert!(scene.dirty());
        }
        println!("picker competitor_before_exists={appeared_before_exists} overwrite={overwrite} result={result:?} competitor_survives={competitor_survives}");
    }
}

fn main() {
    draft_paths();
    numeric_angle();
    clearance_budget();
    picker_interleaving();
}
