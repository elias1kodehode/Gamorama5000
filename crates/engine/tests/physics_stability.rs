use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, ColliderDesc2d, ColliderId, ContactKind,
    MassProperties2d, PhysicsWorld2d, Pose2d, Shape2d, StepConfig2d, Velocity2d,
};

const BOX: Shape2d = Shape2d::Box {
    half_extents: [0.5; 2],
};
const DISK: Shape2d = Shape2d::Circle { radius: 0.5 };

fn create(
    w: &mut PhysicsWorld2d,
    position: [f64; 2],
    angle: f64,
    mode: BodyMode2d,
    shape: Shape2d,
) -> (BodyId, ColliderId) {
    let body = w
        .create_body(BodyDesc2d {
            pose: Pose2d { position, angle },
            mode,
        })
        .unwrap();
    (
        body,
        w.attach_collider(body, ColliderDesc2d::new(shape)).unwrap(),
    )
}

fn dynamic(mass: f64, v: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear: v,
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass,
            bare_inertia: 1.0,
        },
    }
}

fn ground(w: &mut PhysicsWorld2d, mode: BodyMode2d, angle: f64) -> (BodyId, ColliderId) {
    create(
        w,
        [0.0, -0.5],
        angle,
        mode,
        Shape2d::Box {
            half_extents: [24.0, 0.5],
        },
    )
}

fn friction(w: &mut PhysicsWorld2d, id: ColliderId, mu: f64) {
    let mut desc = w.collider(id).unwrap().desc;
    desc.material.friction = mu;
    w.edit_collider(id, desc).unwrap();
}

fn stack(w: &mut PhysicsWorld2d, n: usize, shape: Shape2d, top_mass: f64) -> Vec<BodyId> {
    ground(w, BodyMode2d::Static, 0.0);
    (0..n)
        .map(|i| {
            create(
                w,
                [0.0, 0.499 + 0.999 * i as f64],
                0.0,
                dynamic(if i + 1 == n { top_mass } else { 1.0 }, [0.0; 2]),
                shape,
            )
            .0
        })
        .collect()
}

#[derive(Default)]
struct Trace {
    rms_linear: f64,
    rms_angular: f64,
    settled_max_depth: f64,
    peak_depth: f64,
    lost_layers: usize,
    max_points: usize,
    cache_hits: usize,
}

fn observe(w: &mut PhysicsWorld2d, seconds: usize, label: &str, layers: bool) -> Trace {
    let hz = w.step_config().frequency_hz as usize;
    let steps = seconds * hz;
    let window = (5 * hz).min(steps);
    let starts: Vec<_> = w
        .bodies()
        .filter(|(_, b)| b.kind == BodyKind::Dynamic)
        .map(|(id, b)| (id, b.pose.position[1]))
        .collect();
    let mut trace = Trace::default();
    let mut v2 = 0.0;
    let mut w2 = 0.0;
    for i in 0..steps {
        let result = w.step().unwrap_or_else(|e| panic!("{label} step {i}: {e}"));
        trace.max_points = trace.max_points.max(result.prepared_points);
        trace.cache_hits += result.cache_hits;
        let lost = if layers {
            starts
                .iter()
                .filter(|(id, y)| w.body(*id).unwrap().pose.position[1] < y - 0.5)
                .count()
        } else {
            0
        };
        trace.lost_layers = trace.lost_layers.max(lost);
        let depth = w
            .detect_collisions()
            .unwrap()
            .contacts
            .iter()
            .filter(|m| m.kind == ContactKind::Physical)
            .flat_map(|m| m.points())
            .map(|p| -p.separation)
            .fold(0.0, f64::max);
        trace.peak_depth = trace.peak_depth.max(depth);
        if i >= steps - window {
            trace.settled_max_depth = trace.settled_max_depth.max(depth);
            for (id, _) in &starts {
                let v = w.body(*id).unwrap().velocity;
                v2 += v.linear[0] * v.linear[0] + v.linear[1] * v.linear[1];
                w2 += v.angular * v.angular;
            }
        }
    }
    let divisor = (starts.len() * window) as f64;
    trace.rms_linear = (v2 / divisor).sqrt();
    trace.rms_angular = (w2 / divisor).sqrt();
    println!(
        "stability,{label},{steps},{},{},{},{},{},{},{}",
        trace.rms_linear,
        trace.rms_angular,
        trace.settled_max_depth,
        trace.peak_depth,
        trace.lost_layers,
        trace.max_points,
        trace.cache_hits
    );
    trace
}

#[test]
fn ordinary_floor_and_stacks_meet_research_criteria() {
    for (name, n, shape) in [
        ("circle-floor", 1, DISK),
        ("box-floor", 1, BOX),
        ("stack2", 2, BOX),
        ("stack5", 5, BOX),
        ("stack10", 10, BOX),
    ] {
        let mut w = PhysicsWorld2d::new().unwrap();
        stack(&mut w, n, shape, 1.0);
        let t = observe(&mut w, 30, name, n > 1);
        let (v, a, p) = if n == 10 {
            (0.10, 0.15, 0.040)
        } else {
            (0.05, 0.08, 0.025)
        };
        assert!(
            t.rms_linear <= v
                && t.rms_angular <= a
                && t.settled_max_depth <= p
                && t.lost_layers == 0,
            "{name} exceeds the preregistered limits"
        );
        assert!(t.cache_hits > 0);
        if name == "box-floor" {
            assert_eq!(t.max_points, 2);
        }
    }
}

#[test]
fn matched_budget_variants_and_stress_preserve_recorded_outcomes() {
    for (name, n, iterations, warm, mass) in [
        ("stack5-warm4", 5, 4, true, 1.0),
        ("stack5-cold8", 5, 8, false, 1.0),
        ("stack10-cold8", 10, 8, false, 1.0),
        ("stack20-warm16", 20, 16, true, 1.0),
        ("ratio100-warm8", 2, 8, true, 100.0),
        ("ratio500k-warm8", 2, 8, true, 10_000.0),
    ] {
        let mut w = PhysicsWorld2d::with_step_config(StepConfig2d {
            velocity_iterations: iterations,
            warm_start: warm,
            ..StepConfig2d::default()
        })
        .unwrap();
        let ids = stack(&mut w, n, BOX, mass);
        if name == "ratio500k-warm8" {
            w.set_mass(
                ids[0],
                MassProperties2d {
                    mass: 0.02,
                    bare_inertia: 1.0,
                },
            )
            .unwrap();
        }
        let t = observe(&mut w, if mass > 1.0 { 10 } else { 30 }, name, true);
        if name == "stack5-warm4" {
            assert!(
                t.rms_linear <= 0.05
                    && t.rms_angular <= 0.08
                    && t.settled_max_depth <= 0.025
                    && t.lost_layers == 0
            );
        }
        if !warm {
            assert_eq!(t.cache_hits, 0);
        }
    }
}

#[test]
fn seeded_mixed_shape_holdout() {
    let mut w = PhysicsWorld2d::new().unwrap();
    ground(&mut w, BodyMode2d::Static, 0.0);
    let mut seed = 20813_u64;
    let mut small = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        f64::from((seed >> 32) as u32) / f64::from(u32::MAX) * 2.0 - 1.0
    };
    for y in 0..5 {
        for x in 0..5 {
            let rect = (x + y) % 2 == 0;
            let position = [
                0.85 * (f64::from(x) - 2.0) + small() * 0.055,
                0.448 + 0.85 * f64::from(y),
            ];
            let vx = small() * 0.2;
            let angle = if rect { small() * 0.12 } else { 0.0 };
            create(
                &mut w,
                position,
                angle,
                dynamic(0.6 + 0.3 * f64::from(x), [vx, 0.0]),
                if rect {
                    BOX
                } else {
                    Shape2d::Circle { radius: 0.46 }
                },
            );
        }
    }
    assert!(observe(&mut w, 12, "mixed-holdout-20813", false).max_points > 25);
}

#[test]
fn bouncing_matches_isolated_targets_and_discrete_tunneling_is_visible() {
    for hz in [30, 60, 120] {
        let mut w = PhysicsWorld2d::with_step_config(StepConfig2d {
            frequency_hz: hz,
            ..StepConfig2d::default()
        })
        .unwrap();
        ground(&mut w, BodyMode2d::Static, 0.0);
        let (ball, c) = create(&mut w, [0.0, 3.0], 0.0, dynamic(1.0, [0.0; 2]), DISK);
        let mut desc = w.collider(c).unwrap().desc;
        desc.material.restitution = 0.8;
        w.edit_collider(c, desc).unwrap();
        let mut positive = 0;
        for _ in 0..hz * 8 {
            let before = w.body(ball).unwrap().velocity.linear[1] - 9.81 / f64::from(hz);
            let r = w.step().unwrap();
            if r.prepared_points > 0 && before < -1.0 {
                let after = w.body(ball).unwrap().velocity.linear[1];
                assert!((after + before * 0.8).abs() < 2e-10);
                positive += 1;
            }
        }
        assert!(positive > 3);
        println!("bounce,{hz},{positive}");
    }
    let mut w = PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: [0.0; 2],
        ..StepConfig2d::default()
    })
    .unwrap();
    ground(&mut w, BodyMode2d::Static, 0.0);
    let (ball, _) = create(&mut w, [0.0, 1.5], 0.0, dynamic(1.0, [0.0, -180.0]), DISK);
    assert_eq!(w.step().unwrap().prepared_points, 0);
    assert_eq!(w.body(ball).unwrap().pose.position[1], -1.5);
}

#[test]
fn gravity_slide_and_incline_have_expected_friction_response() {
    let mut flat = PhysicsWorld2d::new().unwrap();
    let (_, floor) = ground(&mut flat, BodyMode2d::Static, 0.0);
    let (b, c) = create(&mut flat, [0.0, 0.499], 0.0, dynamic(1.0, [4.0, 0.0]), BOX);
    friction(&mut flat, floor, 0.5);
    friction(&mut flat, c, 0.5);
    for _ in 0..12 {
        flat.step().unwrap();
    }
    assert!((flat.body(b).unwrap().velocity.linear[0] - (4.0 - 0.5 * 9.81 * 0.2)).abs() < 0.02);
    let angle = 0.3_f64.atan();
    let (s, c) = angle.sin_cos();
    for mu in [0.6, 0.1] {
        let mut w = PhysicsWorld2d::new().unwrap();
        let (_, floor) = ground(&mut w, BodyMode2d::Static, angle);
        let (b, top) = create(
            &mut w,
            [-s * 0.999, -0.5 + c * 0.999],
            angle,
            dynamic(1.0, [0.0; 2]),
            BOX,
        );
        friction(&mut w, floor, mu);
        friction(&mut w, top, mu);
        for _ in 0..30 {
            w.step().unwrap();
        }
        let [vx, vy] = w.body(b).unwrap().velocity.linear;
        let along = vx * c + vy * s;
        let expected = if mu == 0.6 {
            0.0
        } else {
            -9.81 * (s - 0.1 * c) * 0.5
        };
        assert!((along - expected).abs() < 0.03);
        println!("incline,{mu},{along},{expected}");
    }
}

#[test]
fn penetration_correction_refreshes_current_witnesses_without_velocity_changes() {
    let mut positions = Vec::new();
    for sweeps in [0, 1, 3] {
        let mut w = PhysicsWorld2d::with_step_config(StepConfig2d {
            position_iterations: sweeps,
            gravity: [0.0; 2],
            ..StepConfig2d::default()
        })
        .unwrap();
        let (ball, _) = create(&mut w, [0.0, 0.0], 0.0, dynamic(1.0, [0.0; 2]), DISK);
        create(&mut w, [0.8, 0.0], 0.0, BodyMode2d::Static, DISK);
        let r = w.step().unwrap();
        let state = w.body(ball).unwrap();
        assert_eq!(state.velocity, Velocity2d::default());
        assert_eq!(r.position_geometry_checks, sweeps);
        assert_eq!(r.correction_points, sweeps);
        positions.push(state.pose.position[0]);
    }
    for (actual, expected) in positions.into_iter().zip([0.0, -0.0495, -0.11446875]) {
        assert!((actual - expected).abs() < 2e-12);
    }
}

#[test]
fn repeated_steps_match_after_valid_dense_removal_and_alternate_index_history() {
    let world = || {
        let mut w = PhysicsWorld2d::new().unwrap();
        let (dummy, _) = create(&mut w, [1000.0; 2], 0.0, BodyMode2d::Static, BOX);
        let stack = stack(&mut w, 5, BOX, 1.0);
        (w, dummy, stack)
    };
    let (mut a, ad, aa) = world();
    let (mut b, bd, ba) = world();
    b.detect_collisions().unwrap();
    b.destroy_body(bd).unwrap();
    for i in 0..240 {
        let x = a.step().unwrap();
        let y = b.step().unwrap();
        assert_eq!(x.prepared_points, y.prepared_points);
        for (&id_a, &id_b) in aa.iter().zip(&ba) {
            let a_state = a.body(id_a).unwrap();
            let b_state = b.body(id_b).unwrap();
            assert_eq!(a_state.pose, b_state.pose);
            assert_eq!(a_state.velocity, b_state.velocity);
        }
        if i == 0 {
            a.destroy_body(ad).unwrap();
        }
    }
}
