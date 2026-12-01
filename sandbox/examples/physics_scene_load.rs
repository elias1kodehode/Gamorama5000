//! Release baseline for parsing and staging authored physics scenes.

#[cfg(feature = "profiling")]
#[path = "../src/physics_scene_demo/codecs.rs"]
mod codecs;

#[cfg(not(feature = "profiling"))]
fn main() -> std::process::ExitCode {
    eprintln!("physics_scene_load requires --features profiling");
    std::process::ExitCode::FAILURE
}

#[cfg(feature = "profiling")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::fmt::Write;
    use std::hint::black_box;
    use std::time::Instant;

    use gamorama5000_engine::scene::SceneEntityId;
    use gamorama5000_engine::scene::json::{JsonSceneLimits, parse_json};
    use gamorama5000_engine::scene::physics::{
        AuthoredBody2d, BODY_KEY, PhysicsSceneConfig, instantiate_physics_profiled,
    };

    let mut args = std::env::args().skip(1);
    let (Some(size), None) = (args.next(), args.next()) else {
        return Err("usage: physics_scene_load 18|1000|10000".into());
    };
    let size: u32 = size.parse()?;
    let bytes: Vec<u8> = match size {
        18 => include_bytes!("../scenes/physics.json").to_vec(),
        1000 | 10000 => {
            let mut text = format!(r#"{{"format_version":1,"last_entity_id":{size},"entities":["#);
            for id in 1..=size {
                if id > 1 {
                    text.push(',');
                }
                write!(
                    text,
                    r#"{{"id":{id},"components":[{{"key":"{BODY_KEY}","version":1,"data":{{"mode":"dynamic","position":[{},{}],"mass":1,"bare_inertia":1,"collider":{{"shape":"circle","radius":0.44}}}}}}]}}"#,
                    (id - 1) % 100 * 3,
                    (id - 1) / 100 * 3
                )?;
            }
            text.push_str("]}");
            text.into_bytes()
        }
        _ => return Err("supported populations are 18, 1000 and 10000".into()),
    };
    let registry = codecs::codecs()?;
    let limits = JsonSceneLimits::default();
    println!("case,{size},{}", bytes.len());
    println!(
        "columns,trial,phase,parse_ns,schema_probe_ns,ecs_ns,physics_ns,association_ns,staged_ns,entities,bodies,colliders,associations,ecs_reserved,body_reserved,collider_reserved,binding_reserved"
    );
    for trial in 1..=10 {
        let timer = Instant::now();
        let document = parse_json(black_box(&bytes), limits)?;
        let parse = timer.elapsed();
        let timer = Instant::now();
        registry.validate_document(black_box(&document))?;
        let schema = timer.elapsed();
        let (scene, timing) =
            instantiate_physics_profiled(&document, &registry, PhysicsSceneConfig::default())?;
        let runtime = scene.runtime();
        let ecs = runtime.ecs().diagnostics();
        let body = runtime.physics().body_storage();
        let collider = runtime.physics().collider_storage();
        let binding = runtime.binding_storage();
        let (expected_bodies, expected_colliders) = if size == 18 {
            (17, 16)
        } else {
            (size as usize, size as usize)
        };
        assert_eq!(ecs.live_entities, size as usize);
        assert_eq!(scene.binding_count(), ecs.live_entities);
        assert_eq!(
            (body.live, collider.live, binding.live),
            (expected_bodies, expected_colliders, expected_bodies)
        );
        for row in document.entities() {
            let entity = scene
                .resolve(row.id)
                .expect("all authored IDs resolve in the adopted world");
            assert!(runtime.ecs().get::<AuthoredBody2d>(entity)?.is_none());
            if let Some(body) = scene.body_for(row.id) {
                assert_eq!(runtime.entity_for(body), Some(entity));
                let state = runtime.physics().body(body)?;
                assert_eq!(
                    runtime.presentation(entity).unwrap().position(),
                    [state.pose.position[0], -state.pose.position[1]]
                );
            }
        }
        if size == 18 {
            let controller = scene.resolve(SceneEntityId::new(30)?).unwrap();
            let driver = runtime.ecs().get::<codecs::Driver>(controller)?.unwrap();
            assert_eq!(Some(driver.target), scene.resolve(SceneEntityId::new(4)?));
            assert_eq!((driver.speed, driver.half_period), (2.0, 150));
            let appearance = runtime
                .ecs()
                .get::<codecs::Appearance>(scene.resolve(SceneEntityId::new(5)?).unwrap())?
                .unwrap();
            assert!(appearance.marker);
            black_box(appearance.color);
        }
        let phase = match trial {
            1 => "cold",
            2..=4 => "warmup",
            _ => "measured",
        };
        println!(
            "sample,{trial},{phase},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            parse.as_nanos(),
            schema.as_nanos(),
            timing.ecs_staging.as_nanos(),
            timing.physics_construction.as_nanos(),
            timing.association.as_nanos(),
            timing.total.as_nanos(),
            ecs.live_entities,
            body.live,
            collider.live,
            binding.live,
            ecs.reserved.total(),
            body.reserved_bytes,
            collider.reserved_bytes,
            binding.reserved_payload_bytes
        );
    }
    println!("complete");
    Ok(())
}
