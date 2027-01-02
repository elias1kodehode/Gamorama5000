use std::time::Duration;

use crate::ecs::CommandBuffer;
use crate::physics::{
    BodyMode2d, CollisionFilter2d, MassProperties2d, Material2d, PhysicsError, Pose2d, Shape2d,
    Velocity2d,
};
use crate::scene::ComponentRecord;

use super::*;

fn ball(p: [f64; 2]) -> AuthoredBody2d {
    AuthoredBody2d::new(
        BodyDesc2d {
            pose: Pose2d {
                position: p,
                angle: 0.0,
            },
            mode: BodyMode2d::Dynamic {
                velocity: Velocity2d::default(),
                mass: MassProperties2d {
                    mass: 1.0,
                    bare_inertia: 1.0,
                },
            },
        },
        Some(ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 })),
    )
}

fn floor() -> AuthoredBody2d {
    AuthoredBody2d::new(
        BodyDesc2d {
            pose: Pose2d {
                position: [0.0, -0.5],
                angle: 0.0,
            },
            mode: BodyMode2d::Static,
        },
        Some(ColliderDesc2d::new(Shape2d::Box {
            half_extents: [8.0, 0.5],
        })),
    )
}

fn component<P>(payload: P) -> ComponentRecord<P> {
    ComponentRecord {
        key: ComponentKey::new(BODY_KEY).unwrap(),
        version: BODY_VERSION,
        payload,
    }
}

fn typed_scene(
    objects: impl IntoIterator<Item = AuthoredBody2d>,
) -> (SceneDocument<AuthoredBody2d>, SceneCodecs<AuthoredBody2d>) {
    let mut doc = SceneDocument::new();
    let mut codecs = SceneCodecs::new();
    register_body_codec(&mut codecs, |body: &AuthoredBody2d, _| Ok(*body)).unwrap();
    for body in objects {
        let id = doc.create_entity().unwrap();
        doc.add_component(id, component(body)).unwrap();
    }
    (doc, codecs)
}

#[test]
fn resolved_references_keep_the_original_entities_and_only_one_physical_binding() {
    enum Value {
        Body(AuthoredBody2d),
        Target(SceneEntityId),
    }
    struct Target(Entity);
    let mut doc = SceneDocument::new();
    let controller = doc.create_entity().unwrap();
    let owned = doc.create_entity().unwrap();
    let key = ComponentKey::new("game.target").unwrap();
    doc.add_component(
        controller,
        ComponentRecord {
            key: key.clone(),
            version: 1,
            payload: Value::Target(owned),
        },
    )
    .unwrap();
    doc.add_component(owned, component(Value::Body(ball([0.0, 2.0]))))
        .unwrap();
    assert!(
        doc.add_component(owned, component(Value::Body(floor())))
            .is_err()
    );
    let mut codecs = SceneCodecs::<Value>::new();
    register_body_codec(&mut codecs, |value, _| match value {
        Value::Body(body) => Ok(*body),
        _ => Err(DecodeError::invalid_payload("body expected")),
    })
    .unwrap();
    assert!(register_body_codec(&mut codecs, |_, _| Ok(floor())).is_err());
    codecs
        .register::<Target>(key, 1, |value, resolve| match value {
            Value::Target(id) => Ok(Target(resolve.require(*id)?)),
            _ => Err(DecodeError::invalid_payload("target expected")),
        })
        .unwrap();
    let mut active = instantiate_physics(&doc, &codecs, PhysicsSceneConfig::default()).unwrap();
    assert_eq!(active.binding_count(), 2);
    let entity = active.resolve(owned).unwrap();
    let driver = active.resolve(controller).unwrap();
    let body = active.body_for(owned).unwrap();
    assert_eq!(
        active
            .runtime()
            .ecs()
            .get::<Target>(driver)
            .unwrap()
            .unwrap()
            .0,
        entity
    );
    assert!(
        active
            .runtime()
            .ecs()
            .get::<AuthoredBody2d>(entity)
            .unwrap()
            .is_none()
    );
    assert_eq!(active.runtime().physics().body_count(), 1);
    assert_eq!(active.runtime().entity_for(body), Some(entity));
    assert!(active.body_for(controller).is_none());
    assert!(matches!(
        active.runtime_mut().bind(driver, body),
        Err(RuntimeError::AlreadyBound)
    ));
    let mut queue = CommandBuffer::new();
    queue.despawn(entity).unwrap();
    active.runtime_mut().flush(&mut queue).unwrap();
    assert!(active.resolve(owned).is_none() && active.body_for(owned).is_none());
    assert_eq!(active.runtime().physics().collider_count(), 0);
    let replacement = instantiate_physics(&doc, &codecs, PhysicsSceneConfig::default()).unwrap();
    assert!(!replacement.runtime().ecs().is_alive(entity));
    assert!(matches!(
        replacement.runtime().physics().body(body),
        Err(PhysicsError::ForeignWorld)
    ));
    assert_ne!(replacement.body_for(owned), Some(body));
}

#[test]
fn invalid_late_body_leaves_live_state_and_authored_settings_unchanged() {
    use crate::physics::runtime::{PoseHistoryStatus, PoseSampling2d};

    let initial = ball([0.0, 3.0]);
    let (doc, codecs) = typed_scene([floor(), initial]);
    let mut live = instantiate_physics(&doc, &codecs, PhysicsSceneConfig::default()).unwrap();
    let id = SceneEntityId::new(2).unwrap();
    let handle = live.body_for(id).unwrap();
    let entity = live.resolve(id).unwrap();
    live.runtime_mut().set_pose_history_enabled(true).unwrap();
    assert_eq!(
        live.runtime_mut()
            .update(Duration::from_millis(50), false, |_| Ok(()))
            .unwrap()
            .schedule
            .completed,
        3
    );
    let before = live.runtime().physics().body(handle).unwrap();
    let history = live.runtime().pose_history_stats();
    let shown = live
        .runtime()
        .presentation_sampler(PoseSampling2d::Interpolated)
        .pose(entity);
    let mut invalid = initial;
    invalid.collider.as_mut().unwrap().shape = Shape2d::Circle { radius: f64::NAN };
    let (bad, _) = typed_scene([floor(), initial, initial, invalid]);
    let attempt = instantiate_physics(&bad, &codecs, PhysicsSceneConfig::default());
    assert!(
        matches!(attempt,Err(PhysicsSceneError::Body { entity, operation:"attach collider",source:RuntimeError::Physics(PhysicsError::InvalidNumber(_)) }) if entity.get()==4)
    );
    assert_eq!(live.body_for(id), Some(handle));
    assert_eq!(live.runtime().physics().body(handle).unwrap(), before);
    assert_eq!(live.runtime().physics().completed_ticks(), 3);
    assert_eq!(doc.entities()[1].components[0].payload, initial);
    assert_ne!(before.pose, initial.body.pose);
    assert_eq!(live.runtime().pose_history_stats(), history);
    assert_eq!(
        live.runtime()
            .presentation_sampler(PoseSampling2d::Interpolated)
            .pose(entity),
        shown
    );

    let mut config = PhysicsSceneConfig::default();
    config.step.frequency_hz = 30;
    let mut replacement = instantiate_physics(&doc, &codecs, config).unwrap();
    let next_entity = replacement.resolve(id).unwrap();
    let r = replacement.runtime_mut();
    assert_eq!(r.pose_history_stats().status, PoseHistoryStatus::Disabled);
    r.set_pose_history_enabled(true).unwrap();
    let sampler = r.presentation_sampler(PoseSampling2d::Interpolated);
    assert_eq!(sampler.pose(entity), None);
    assert_eq!(sampler.pose(next_entity), r.presentation(next_entity));
    assert_eq!(
        r.update(Duration::from_millis(50), false, |_| Ok(()))
            .unwrap()
            .schedule
            .completed,
        1
    );
}

#[test]
fn controlled_edits_recalculate_inertia_and_invalidate_the_existing_contact_cache() {
    let (doc, codecs) = typed_scene([floor(), ball([0.0, 0.499])]);
    let mut scene = instantiate_physics(&doc, &codecs, PhysicsSceneConfig::default()).unwrap();
    let id = SceneEntityId::new(2).unwrap();
    let body = scene.body_for(id).unwrap();
    let entity = scene.resolve(id).unwrap();
    let r = scene.runtime_mut();
    let advance = |r: &mut PhysicsRuntime2d| {
        r.update(Duration::from_nanos(16_666_667), false, |_| Ok(()))
            .unwrap()
            .last_step
            .unwrap()
    };
    assert_eq!(advance(r).prepared_points, 1);
    assert_eq!(advance(r).cache_hits, 1);
    r.set_mass(
        body,
        MassProperties2d {
            mass: 2.0,
            bare_inertia: 3.0,
        },
    )
    .unwrap();
    assert_eq!(r.physics().body(body).unwrap().inertia, 0.25);
    assert_eq!(advance(r).cache_rejected, 1);
    let collider = r.physics().body(body).unwrap().collider.unwrap();
    let stable = r.physics().collider(collider).unwrap().desc;
    let physical = r.physics().body(body).unwrap();
    assert!(
        r.set_mass(
            body,
            MassProperties2d {
                mass: 0.0,
                bare_inertia: 3.0
            }
        )
        .is_err()
    );
    let mut invalid = stable;
    invalid.material.restitution = 1.01;
    assert!(r.edit_collider(collider, invalid).is_err());
    assert_eq!(r.physics().collider(collider).unwrap().desc, stable);
    assert_eq!(r.physics().body(body).unwrap(), physical);
    let mut edited = stable;
    edited.shape = Shape2d::Box {
        half_extents: [0.75, 0.5],
    };
    edited.material = Material2d {
        friction: 1.0,
        restitution: 0.5,
    };
    edited.filter = CollisionFilter2d {
        category: 4,
        mask: 1,
    };
    edited.sensor = true;
    r.edit_collider(collider, edited).unwrap();
    assert_eq!(r.physics().collider(collider).unwrap().desc, edited);
    assert!(
        (r.physics().body(body).unwrap().inertia - 2.0 * (0.75 * 0.75 + 0.25) / 3.0).abs() < 1e-12
    );
    let sensor = advance(r);
    assert_eq!(
        (
            sensor.detected.sensor_manifolds,
            sensor.prepared_points,
            sensor.cache_invalidated
        ),
        (1, 0, 1)
    );
    edited.filter.mask = 0;
    r.edit_collider(collider, edited).unwrap();
    assert_eq!(advance(r).detected.sensor_manifolds, 0);
    r.detach_collider(collider).unwrap();
    assert!(r.physics().collider(collider).is_err());
    assert_eq!(r.physics().body(body).unwrap().inertia, 3.0);
    assert_ne!(r.attach_collider(body, stable).unwrap(), collider);
    r.teleport(
        body,
        Pose2d {
            position: [5.0, 3.0],
            angle: 0.1,
        },
    )
    .unwrap();
    r.update(Duration::ZERO, false, |_| Ok(())).unwrap();
    assert_eq!(r.presentation(entity).unwrap().position(), [5.0, -3.0]);
    assert_eq!(r.presentation(entity).unwrap().angle(), -0.1);
    r.despawn(entity).unwrap();
    assert!(scene.body_for(id).is_none());
}

#[cfg(feature = "scene-json")]
mod json {
    use super::*;
    use crate::physics::BodyKind;
    use crate::scene::json::{
        JsonSceneDocument, JsonSceneLimits, JsonValue, encode_json, parse_json, read_json,
        write_json_new,
    };

    fn one(data: &str, version: u32) -> JsonSceneDocument {
        parse_json(format!(r#"{{"format_version":1,"last_entity_id":1,"entities":[{{"id":1,"components":[{{"key":"{BODY_KEY}","version":{version},"data":{data}}}]}}]}}"#).as_bytes(),JsonSceneLimits::default()).unwrap()
    }

    fn codecs() -> SceneCodecs<JsonValue> {
        let mut codecs = SceneCodecs::new();
        register_json_body_codec(&mut codecs).unwrap();
        codecs
    }

    #[test]
    fn defaults_body_modes_shapes_and_filter_fields() {
        let cases = [
            (r#"{"mode":"static"}"#, BodyKind::Static, None),
            (
                r#"{"mode":"kinematic","linear_velocity":[2,1],"angular_velocity":0.25,"collider":{"shape":"box","half_extents":[1,0.25],"sensor":true,"category":4,"mask":3}}"#,
                BodyKind::Kinematic,
                Some(Shape2d::Box {
                    half_extents: [1.0, 0.25],
                }),
            ),
            (
                r#"{"mode":"dynamic","mass":2,"bare_inertia":3,"collider":{"shape":"circle","radius":0.5,"friction":0.3,"restitution":0.7}}"#,
                BodyKind::Dynamic,
                Some(Shape2d::Circle { radius: 0.5 }),
            ),
        ];
        for (text, mode, shape) in cases {
            let scene =
                instantiate_physics(&one(text, 1), &codecs(), PhysicsSceneConfig::default())
                    .unwrap();
            let world = scene.runtime().physics();
            let (_, body) = world.bodies().next().unwrap();
            assert_eq!((body.kind, body.pose), (mode, Pose2d::default()));
            let collider = body.collider.map(|id| world.collider(id).unwrap().desc);
            assert_eq!(collider.map(|c| c.shape), shape);
            match mode {
                BodyKind::Static => assert_eq!(body.velocity, Velocity2d::default()),
                BodyKind::Kinematic => {
                    assert_eq!(
                        body.velocity,
                        Velocity2d {
                            linear: [2.0, 1.0],
                            angular: 0.25
                        }
                    );
                    let c = collider.unwrap();
                    assert!(c.sensor);
                    assert_eq!(
                        c.filter,
                        CollisionFilter2d {
                            category: 4,
                            mask: 3
                        }
                    );
                    assert_eq!(c.material, Material2d::default());
                }
                BodyKind::Dynamic => {
                    assert_eq!(body.velocity, Velocity2d::default());
                    let c = collider.unwrap();
                    assert!(!c.sensor);
                    assert_eq!(c.filter, CollisionFilter2d::default());
                    assert_eq!(
                        c.material,
                        Material2d {
                            friction: 0.3,
                            restitution: 0.7
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn malformed_unsupported_and_invalid_fields_are_contextual_errors() {
        let invalid = [
            ("null", "payload"),
            (r#"{"mode":"static","speed":0}"#, "speed"),
            (
                r#"{"mode":"static","angular_velocity":0}"#,
                "angular_velocity",
            ),
            (r#"{"mode":"kinematic","mass":1}"#, "mass"),
            (r#"{"mode":"dynamic","mass":1}"#, "bare_inertia"),
            (r#"{"mode":"static","position":[1]}"#, "position"),
            (r#"{"mode":"static","angle":9}"#, "angle"),
            (r#"{"mode":"dynamic","mass":-1,"bare_inertia":1}"#, "mass"),
            (r#"{"mode":"dynamic","mass":1,"bare_inertia":0}"#, "inertia"),
            (r#"{"mode":"static","collider":null}"#, "collider"),
            (
                r#"{"mode":"static","collider":{"shape":"circle","radius":0}}"#,
                "radius",
            ),
            (
                r#"{"mode":"static","collider":{"shape":"box","half_extents":[0.5,0.5],"radius":1}}"#,
                "radius",
            ),
            (
                r#"{"mode":"static","collider":{"shape":"circle","radius":0.5,"sensor":1}}"#,
                "sensor",
            ),
            (
                r#"{"mode":"static","collider":{"shape":"circle","radius":0.5,"mask":2.0}}"#,
                "mask",
            ),
            (
                r#"{"mode":"static","collider":{"shape":"circle","radius":0.5,"category":65536}}"#,
                "category",
            ),
            (
                r#"{"mode":"static","collider":{"shape":"circle","radius":0.5,"friction":5}}"#,
                "friction",
            ),
        ];
        for (payload, field) in invalid {
            let problem =
                instantiate_physics(&one(payload, 1), &codecs(), PhysicsSceneConfig::default())
                    .err()
                    .unwrap()
                    .to_string();
            assert!(
                problem.contains("entity 1")
                    && problem.contains(BODY_KEY)
                    && problem.contains(field),
                "{problem}"
            );
        }
        assert!(matches!(
            instantiate_physics(
                &one(r#"{"mode":"static"}"#, 2),
                &codecs(),
                PhysicsSceneConfig::default()
            ),
            Err(PhysicsSceneError::Scene(_))
        ));
    }

    #[test]
    fn fresh_file_and_reloaded_authored_fixture_replay_without_runtime_ids() {
        let limits = JsonSceneLimits::default();
        let document = one(
            r#"{"mode":"dynamic","position":[0,3],"mass":2,"bare_inertia":1,"collider":{"shape":"circle","radius":0.6}}"#,
            1,
        );
        let registry = codecs();
        let original = encode_json(&document, limits).unwrap();
        let mut scene =
            instantiate_physics(&document, &registry, PhysicsSceneConfig::default()).unwrap();
        let temp =
            std::env::temp_dir().join(format!("gamorama-physics-save-{}", std::process::id()));
        std::fs::create_dir(&temp).unwrap();
        let path = temp.join("authored.json");
        fn advance(instance: &mut PhysicsSceneInstance) {
            for _ in 0..65 {
                assert!(
                    instance
                        .runtime_mut()
                        .update(Duration::from_millis(17), false, |_| Ok(()))
                        .unwrap()
                        .failure
                        .is_none()
                );
            }
        }
        advance(&mut scene);
        write_json_new(&path, &document, limits).unwrap();
        let mut unrelated = SceneDocument::new();
        unrelated.create_entity().unwrap();
        assert!(write_json_new(&path, &unrelated, limits).is_err());
        let saved = read_json(&path, limits).unwrap();
        assert_eq!(encode_json(&saved, limits).unwrap(), original);
        assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 1);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&temp).unwrap();
        let mut replay =
            instantiate_physics(&saved, &registry, PhysicsSceneConfig::default()).unwrap();
        advance(&mut replay);
        for row in document.entities() {
            let Some(a) = scene.body_for(row.id) else {
                assert!(replay.body_for(row.id).is_none());
                continue;
            };
            let b = replay.body_for(row.id).unwrap();
            assert_ne!(a, b);
            let state = |instance: &PhysicsSceneInstance, id| {
                let v = instance.runtime().physics().body(id).unwrap();
                (v.pose, v.velocity)
            };
            assert_eq!(state(&scene, a), state(&replay, b));
            assert_eq!(
                scene.runtime().presentation(scene.resolve(row.id).unwrap()),
                replay
                    .runtime()
                    .presentation(replay.resolve(row.id).unwrap())
            );
        }
    }

    #[test]
    fn json_user_data_defaults_validates_and_round_trips_through_physics_world() {
        use crate::scene::SceneLimits;
        use crate::scene::json::encode_json_compact;

        // Omitted user_data defaults to 0 on both body and collider.
        let omitted = one(
            r#"{"mode":"static","collider":{"shape":"circle","radius":0.5}}"#,
            1,
        );
        let omitted_scene =
            instantiate_physics(&omitted, &codecs(), PhysicsSceneConfig::default()).unwrap();
        let e1 = SceneEntityId::new(1).unwrap();
        let b1 = omitted_scene.body_for(e1).unwrap();
        let w1 = omitted_scene.runtime().physics();
        assert_eq!(w1.body_user_data(b1).unwrap(), 0);
        let c1 = w1.body(b1).unwrap().collider.unwrap();
        assert_eq!(w1.collider_user_data(c1).unwrap(), 0);

        // Invalid user_data values on body or collider fail with contextual errors.
        for bad in [
            r#"{"mode":"static","user_data":-1}"#,
            r#"{"mode":"static","user_data":"bumper"}"#,
            r#"{"mode":"static","user_data":1.5}"#,
            r#"{"mode":"static","collider":{"shape":"circle","radius":0.5,"user_data":-2}}"#,
            r#"{"mode":"static","collider":{"shape":"circle","radius":0.5,"user_data":true}}"#,
        ] {
            let msg = instantiate_physics(&one(bad, 1), &codecs(), PhysicsSceneConfig::default())
                .err()
                .unwrap()
                .to_string();
            assert!(msg.contains("user_data"), "{msg}");
        }

        // Tagged static bumper, kinematic flipper, and dynamic ball with custom ECS component.
        #[derive(Clone, Debug, PartialEq, Eq)]
        struct Label(String);

        let mut full_codecs = SceneCodecs::<JsonValue>::new();
        register_json_body_codec(&mut full_codecs).unwrap();
        let label_key = ComponentKey::new("demo.label").unwrap();
        full_codecs
            .register_bidirectional::<Label>(
                label_key.clone(),
                1,
                |value, _| {
                    value
                        .as_str()
                        .map(|s| Label(s.to_owned()))
                        .ok_or_else(|| DecodeError::invalid_payload("expected string label"))
                },
                |label, _| Ok(JsonValue::String(label.0.clone())),
            )
            .unwrap();

        let source = br#"{
            "format_version": 1,
            "last_entity_id": 5,
            "entities": [
                {
                    "id": 1,
                    "components": [
                        {"key": "demo.label", "version": 1, "data": "bumper"},
                        {"key": "gamorama5000.physics_body2d", "version": 1, "data": {
                            "mode": "static",
                            "position": [1.5, 2.0],
                            "user_data": 1001,
                            "collider": {
                                "shape": "circle",
                                "radius": 0.4,
                                "restitution": 0.95,
                                "user_data": 9001
                            }
                        }}
                    ]
                },
                {
                    "id": 2,
                    "components": [
                        {"key": "demo.label", "version": 1, "data": "drain_sensor"},
                        {"key": "gamorama5000.physics_body2d", "version": 1, "data": {
                            "mode": "kinematic",
                            "position": [0.0, -4.0],
                            "angle": 0.25,
                            "linear_velocity": [0.5, 0.0],
                            "angular_velocity": -0.25,
                            "user_data": 18446744073709551615,
                            "collider": {
                                "shape": "box",
                                "half_extents": [2.0, 0.25],
                                "sensor": true,
                                "category": 8,
                                "mask": 3,
                                "user_data": 42
                            }
                        }}
                    ]
                },
                {
                    "id": 4,
                    "components": [
                        {"key": "demo.label", "version": 1, "data": "ball"},
                        {"key": "gamorama5000.physics_body2d", "version": 1, "data": {
                            "mode": "dynamic",
                            "position": [0.0, 1.0],
                            "linear_velocity": [1.0, -2.0],
                            "mass": 0.5,
                            "bare_inertia": 0.25,
                            "user_data": 7,
                            "collider": {
                                "shape": "circle",
                                "radius": 0.25,
                                "friction": 0.1,
                                "restitution": 0.8,
                                "user_data": 77
                            }
                        }}
                    ]
                }
            ]
        }"#;

        let limits = JsonSceneLimits::default();
        let doc_in = parse_json(source, limits).unwrap();
        let inst =
            instantiate_physics(&doc_in, &full_codecs, PhysicsSceneConfig::default()).unwrap();
        let world = inst.runtime().physics();

        let id1 = SceneEntityId::new(1).unwrap();
        let id2 = SceneEntityId::new(2).unwrap();
        let id4 = SceneEntityId::new(4).unwrap();
        let body1 = inst.body_for(id1).unwrap();
        let body2 = inst.body_for(id2).unwrap();
        let body4 = inst.body_for(id4).unwrap();

        assert_eq!(world.body_user_data(body1).unwrap(), 1001);
        assert_eq!(
            world
                .collider_user_data(world.body(body1).unwrap().collider.unwrap())
                .unwrap(),
            9001
        );
        assert_eq!(world.body_user_data(body2).unwrap(), u64::MAX);
        assert_eq!(
            world
                .collider_user_data(world.body(body2).unwrap().collider.unwrap())
                .unwrap(),
            42
        );
        assert_eq!(world.body_user_data(body4).unwrap(), 7);
        assert_eq!(
            world
                .collider_user_data(world.body(body4).unwrap().collider.unwrap())
                .unwrap(),
            77
        );

        // Encode live PhysicsSceneInstance back to JsonSceneDocument, then encode -> decode -> encode.
        let captured = encode_physics_json_scene(&inst, &full_codecs, SceneLimits::default())
            .expect("capture physics scene to document");
        assert_eq!(captured.last_entity_id(), 5);

        let pretty1 = encode_json(&captured, limits).unwrap();
        let reparsed_pretty = parse_json(&pretty1, limits).unwrap();
        let pretty2 = encode_json(&reparsed_pretty, limits).unwrap();
        assert_eq!(pretty1, pretty2);

        let compact1 = encode_json_compact(&captured, limits).unwrap();
        let reparsed_compact = parse_json(&compact1, limits).unwrap();
        let compact2 = encode_json_compact(&reparsed_compact, limits).unwrap();
        assert_eq!(compact1, compact2);
        assert!(!compact1.contains(&b'\n'));

        // Re-instantiate from the round-tripped JSON and verify every body, collider, and user_data matches.
        let reinst = instantiate_physics(
            &reparsed_compact,
            &full_codecs,
            PhysicsSceneConfig::default(),
        )
        .unwrap();
        for id in [id1, id2, id4] {
            let e_a = inst.resolve(id).unwrap();
            let e_b = reinst.resolve(id).unwrap();
            assert_eq!(
                inst.runtime().ecs().get::<Label>(e_a).unwrap(),
                reinst.runtime().ecs().get::<Label>(e_b).unwrap()
            );
            let a =
                AuthoredBody2d::from_world(inst.runtime().physics(), inst.body_for(id).unwrap())
                    .unwrap();
            let b = AuthoredBody2d::from_world(
                reinst.runtime().physics(),
                reinst.body_for(id).unwrap(),
            )
            .unwrap();
            assert_eq!(a, b);
            let payload_a = encode_json_body(&a).unwrap();
            let decoded_a = decode_json_body(&payload_a).unwrap();
            assert_eq!(decoded_a, a);
            assert_eq!(encode_json_body(&decoded_a).unwrap(), payload_a);
        }
    }

    #[test]
    fn json_continuous_sensor_validates_instantiates_and_round_trips() {
        use crate::scene::SceneLimits;

        // continuous_sensor: true without sensor: true is rejected with contextual error.
        let invalid = one(
            r#"{"mode":"static","collider":{"shape":"box","half_extents":[1,1],"continuous_sensor":true}}"#,
            1,
        );
        let err = instantiate_physics(&invalid, &codecs(), PhysicsSceneConfig::default())
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains("continuous_sensor"), "{err}");

        // Valid continuous sensor enables sensor_continuous_enabled in PhysicsWorld2d.
        let valid = one(
            r#"{"mode":"static","position":[2,0],"user_data":50,"collider":{"shape":"box","half_extents":[1,0.5],"sensor":true,"continuous_sensor":true,"user_data":51}}"#,
            1,
        );
        let registry = codecs();
        let inst = instantiate_physics(&valid, &registry, PhysicsSceneConfig::default()).unwrap();
        let id = SceneEntityId::new(1).unwrap();
        let body = inst.body_for(id).unwrap();
        let collider = inst
            .runtime()
            .physics()
            .body(body)
            .unwrap()
            .collider
            .unwrap();
        assert!(
            inst.runtime()
                .physics()
                .sensor_continuous_enabled(collider)
                .unwrap()
        );

        // Round-trips cleanly through encode_physics_json_scene -> encode_json -> parse_json -> instantiate_physics.
        let captured = encode_physics_json_scene(&inst, &registry, SceneLimits::default()).unwrap();
        let limits = JsonSceneLimits::default();
        let bytes1 = encode_json(&captured, limits).unwrap();
        let text = std::str::from_utf8(&bytes1).unwrap();
        assert!(text.contains("\"continuous_sensor\": true"), "{text}");

        let reparsed = parse_json(&bytes1, limits).unwrap();
        assert_eq!(encode_json(&reparsed, limits).unwrap(), bytes1);
        let reinst =
            instantiate_physics(&reparsed, &registry, PhysicsSceneConfig::default()).unwrap();
        let rbody = reinst.body_for(id).unwrap();
        let rcol = reinst
            .runtime()
            .physics()
            .body(rbody)
            .unwrap()
            .collider
            .unwrap();
        assert!(
            reinst
                .runtime()
                .physics()
                .sensor_continuous_enabled(rcol)
                .unwrap()
        );

        // Regular sensor (continuous_sensor omitted/false) omits the field when encoded.
        let regular = one(
            r#"{"mode":"static","collider":{"shape":"circle","radius":0.5,"sensor":true}}"#,
            1,
        );
        let reg_inst =
            instantiate_physics(&regular, &registry, PhysicsSceneConfig::default()).unwrap();
        let reg_body = reg_inst.body_for(id).unwrap();
        let reg_col = reg_inst
            .runtime()
            .physics()
            .body(reg_body)
            .unwrap()
            .collider
            .unwrap();
        assert!(
            !reg_inst
                .runtime()
                .physics()
                .sensor_continuous_enabled(reg_col)
                .unwrap()
        );
        let reg_doc =
            encode_physics_json_scene(&reg_inst, &registry, SceneLimits::default()).unwrap();
        let reg_bytes = encode_json(&reg_doc, limits).unwrap();
        assert!(
            !std::str::from_utf8(&reg_bytes)
                .unwrap()
                .contains("continuous_sensor")
        );
    }

    #[test]
    fn inspector_sample_arena_json_instantiates_and_round_trips_cleanly() {
        use crate::scene::SceneLimits;

        const SAMPLE_ARENA_JSON: &str = include_str!("../../../../../tools/sample_arena.json");

        #[derive(Clone, Debug, PartialEq)]
        struct GameLabel(JsonValue);
        #[derive(Clone, Debug, PartialEq)]
        struct GameVisual(JsonValue);
        #[derive(Clone, Debug, PartialEq)]
        struct GameGoal(JsonValue);

        let mut registry = SceneCodecs::<JsonValue>::new();
        register_json_body_codec(&mut registry).unwrap();
        registry
            .register_bidirectional::<GameLabel>(
                ComponentKey::new("game.label").unwrap(),
                1,
                |value, _| Ok(GameLabel(value.clone())),
                |raw, _| Ok(raw.0.clone()),
            )
            .unwrap();
        registry
            .register_bidirectional::<GameVisual>(
                ComponentKey::new("game.visual").unwrap(),
                1,
                |value, _| Ok(GameVisual(value.clone())),
                |raw, _| Ok(raw.0.clone()),
            )
            .unwrap();
        registry
            .register_bidirectional::<GameGoal>(
                ComponentKey::new("game.goal").unwrap(),
                1,
                |value, _| Ok(GameGoal(value.clone())),
                |raw, _| Ok(raw.0.clone()),
            )
            .unwrap();

        let limits = JsonSceneLimits::default();
        let doc = parse_json(SAMPLE_ARENA_JSON.as_bytes(), limits)
            .expect("tools/sample_arena.json must parse as strict scene/json v1");
        assert_eq!(doc.entities().len(), 10);

        let inst = instantiate_physics(&doc, &registry, PhysicsSceneConfig::default())
            .expect("tools/sample_arena.json must instantiate via instantiate_physics");
        assert_eq!(inst.binding_count(), 10);

        // Verify continuous sensor on entity 10, discrete sensor on entity 9, and user_data tags.
        let world = inst.runtime().physics();
        let e9 = inst.body_for(SceneEntityId::new(9).unwrap()).unwrap();
        let c9 = world.body(e9).unwrap().collider.unwrap();
        assert!(world.collider(c9).unwrap().desc.sensor);
        assert!(!world.sensor_continuous_enabled(c9).unwrap());
        assert_eq!(world.body_user_data(e9).unwrap(), 500);
        assert_eq!(world.collider_user_data(c9).unwrap(), 5001);

        let e10 = inst.body_for(SceneEntityId::new(10).unwrap()).unwrap();
        let c10 = world.body(e10).unwrap().collider.unwrap();
        assert!(world.collider(c10).unwrap().desc.sensor);
        assert!(world.sensor_continuous_enabled(c10).unwrap());
        assert_eq!(world.body_user_data(e10).unwrap(), 600);
        assert_eq!(world.collider_user_data(c10).unwrap(), 6001);

        // Round-trip back through encode_physics_json_scene -> encode_json -> parse_json -> encode_json.
        let captured = encode_physics_json_scene(&inst, &registry, SceneLimits::default())
            .expect("sample arena must encode back into scene document");
        let bytes1 = encode_json(&captured, limits).unwrap();
        let reparsed = parse_json(&bytes1, limits).unwrap();
        let bytes2 = encode_json(&reparsed, limits).unwrap();
        assert_eq!(bytes1, bytes2);
    }
}
