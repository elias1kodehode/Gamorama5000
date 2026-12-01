//! Bounded release comparison of tracked ticks and authoritative tree queries.

use std::error::Error;
use std::hint::black_box;
use std::time::{Duration, Instant};

use gamorama5000_engine::physics::query::{QueryFilter, RayMode, SpatialQuery};
use gamorama5000_engine::physics::runtime::{PhysicsRuntime2d, PresentationScale2d};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, ColliderId, MassProperties2d, PhysicsWorld2d,
    Pose2d, Shape2d, StepConfig2d, Velocity2d,
};

#[derive(Default)]
struct Sample {
    total: Duration,
    reference: Duration,
    preparation: Duration,
    publication: Duration,
    synchronization: Duration,
    traversal: Duration,
    ordering: Duration,
    pairs: usize,
    events: usize,
    batches: usize,
    live: usize,
    reserved: usize,
    grew: bool,
    visits: usize,
    leaves: usize,
    hits: usize,
}

impl Sample {
    fn write(&self, trial: usize, stage: &str) {
        let phase = match trial {
            1 => "cold",
            2..=4 => "warmup",
            _ => "measured",
        };
        println!(
            "sample,{trial},{phase},{stage},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            self.total.as_nanos(),
            self.reference.as_nanos(),
            self.preparation.as_nanos(),
            self.publication.as_nanos(),
            self.synchronization.as_nanos(),
            self.traversal.as_nanos(),
            self.ordering.as_nanos(),
            self.pairs,
            self.events,
            self.batches,
            self.live,
            self.reserved,
            usize::from(self.grew),
            self.visits,
            self.leaves,
            self.hits
        );
    }
}

fn dynamic() -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d::default(),
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 1.0,
        },
    }
}

fn descriptor(p: [f64; 2], mode: BodyMode2d) -> BodyDesc2d {
    BodyDesc2d {
        pose: Pose2d {
            position: p,
            angle: 0.0,
        },
        mode,
    }
}

fn event_fixture(
    runtime: &mut PhysicsRuntime2d,
    kind: &str,
    n: usize,
) -> Result<Vec<BodyId>, Box<dyn Error>> {
    let mut bodies = Vec::with_capacity(n);
    for i in 0..n {
        let pair = i / 2;
        let origin = [((pair % 100) * 5) as f64, ((pair / 100) * 5) as f64];
        let mover = i % 2 == 1;
        let mut desc = ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 });
        let (p, mode) = if kind == "interactive" {
            if i == 0 {
                desc.shape = Shape2d::Box {
                    half_extents: [8.0, 0.5],
                };
                ([0.0, -0.5], BodyMode2d::Static)
            } else if i <= 5 {
                desc.shape = Shape2d::Box {
                    half_extents: [0.5; 2],
                };
                ([2.0, 0.499 + 0.999 * (i - 1) as f64], dynamic())
            } else if i == 6 {
                desc.sensor = true;
                desc.shape = Shape2d::Box {
                    half_extents: [1.0, 0.15],
                };
                ([-2.0, 2.0], BodyMode2d::Static)
            } else {
                ([-2.0, 2.25], dynamic())
            }
        } else {
            desc.sensor = kind == "churn" && !mover;
            let offset = if kind == "sparse" { 2.0 } else { 1.0 };
            (
                [origin[0] + if mover { offset } else { 0.0 }, origin[1]],
                if mover { dynamic() } else { BodyMode2d::Static },
            )
        };
        bodies.push(runtime.spawn_bound(descriptor(p, mode), Some(desc))?.1);
    }
    Ok(bodies)
}

fn events(kind: &str, n: usize) -> Result<(), Box<dyn Error>> {
    let config = StepConfig2d {
        gravity: if kind == "interactive" {
            [0.0, -9.81]
        } else {
            [0.0; 2]
        },
        ..StepConfig2d::default()
    };
    let mut tracked = PhysicsRuntime2d::new(config, PresentationScale2d::default(), 4)?;
    let mut plain = PhysicsRuntime2d::new(config, PresentationScale2d::default(), 4)?;
    let a = event_fixture(&mut tracked, kind, n)?;
    let b = event_fixture(&mut plain, kind, n)?;
    tracked.set_contact_tracking(true);
    let mut retained = 0;
    let dt = Duration::from_millis(50);
    for trial in 1..=10 {
        if kind == "churn" {
            for (pair, (left, right)) in a
                .iter()
                .skip(1)
                .step_by(2)
                .zip(b.iter().skip(1).step_by(2))
                .enumerate()
            {
                let offset = if trial % 2 == 1 { 0.25 } else { 2.0 };
                let pose = Pose2d {
                    position: [
                        ((pair % 100) * 5) as f64 + offset,
                        ((pair / 100) * 5) as f64,
                    ],
                    angle: 0.0,
                };
                tracked.teleport(*left, pose)?;
                plain.teleport(*right, pose)?;
            }
        }
        let (profiled, (untracked, reference)) = if trial % 2 == 0 {
            let tracked = tracked.update_profiled(dt, false, |_| Ok(()))?;
            (tracked, plain.update_profiled(dt, false, |_| Ok(()))?)
        } else {
            let plain = plain.update_profiled(dt, false, |_| Ok(()))?;
            (tracked.update_profiled(dt, false, |_| Ok(()))?, plain)
        };
        let (report, timing) = profiled;
        assert!(report.failure.is_none() && untracked.failure.is_none());
        assert_eq!(
            (
                report.schedule.completed,
                report.event_batches,
                untracked.schedule.completed
            ),
            (3, 3, 3)
        );
        for (&a, &b) in a.iter().zip(&b) {
            assert_eq!(
                tracked.physics().body(a)?.pose,
                plain.physics().body(b)?.pose
            );
            assert_eq!(
                tracked.physics().body(a)?.velocity,
                plain.physics().body(b)?.velocity
            );
        }
        let storage = tracked.physics().contact_event_storage().unwrap();
        assert_eq!(
            tracked
                .contact_batches()
                .map(|batch| batch.events.len())
                .sum::<usize>(),
            storage.delivered_events
        );
        match kind {
            "sparse" => assert_eq!((storage.active_pairs, storage.delivered_events), (0, 0)),
            "persistent" => assert_eq!(
                (storage.active_pairs, storage.delivered_events),
                (n / 2, if trial == 1 { n / 2 } else { 0 })
            ),
            "churn" => assert_eq!(
                (storage.active_pairs, storage.delivered_events),
                (if trial % 2 == 1 { n / 2 } else { 0 }, n / 2)
            ),
            _ => {}
        }
        Sample {
            total: timing.total,
            reference: reference.total,
            preparation: timing.event_preparation,
            publication: timing.event_publication,
            pairs: storage.active_pairs,
            events: storage.delivered_events,
            batches: storage.batches,
            live: storage.live_bytes,
            reserved: storage.reserved_bytes,
            grew: storage.reserved_bytes > retained,
            ..Sample::default()
        }
        .write(trial, "events");
        retained = storage.reserved_bytes;
    }
    Ok(())
}

fn queries(n: usize) -> Result<(), Box<dyn Error>> {
    let mut world = PhysicsWorld2d::new()?;
    let mut fixture = Vec::with_capacity(n);
    let radius = 0.5;
    for i in 0..n {
        let center = [((i % 100) * 3) as f64, ((i / 100) * 3) as f64];
        let body = world.create_body(descriptor(center, BodyMode2d::Static))?;
        let collider =
            world.attach_collider(body, ColliderDesc2d::new(Shape2d::Circle { radius }))?;
        fixture.push((body, collider, center));
    }
    let mut retained = 0;
    for trial in 1..=10 {
        world.teleport(fixture[0].0, Pose2d::default())?;
        let point = SpatialQuery::Point([0.0; 2]);
        let region = SpatialQuery::Region {
            min: [-1.0; 2],
            max: [300.0; 2],
        };
        let near = SpatialQuery::Segment {
            from: [-1.0, 0.0],
            to: [301.0, 0.0],
            mode: RayMode::Closest,
        };
        let ray = SpatialQuery::Segment {
            from: [-1.0, 0.0],
            to: [301.0, 0.0],
            mode: RayMode::All,
        };
        let miss = SpatialQuery::Segment {
            from: [-1.0, -2.0],
            to: [301.0, -2.0],
            mode: RayMode::Closest,
        };
        let cases = [
            ("dirty-point", point),
            ("point-hit", point),
            ("point-miss", SpatialQuery::Point([-1.0; 2])),
            ("region-all", region),
            ("ray-closest", near),
            ("ray-all", ray),
            ("ray-miss", miss),
        ];
        for (stage, query) in cases {
            let (found, timing) = world.query_profiled(query, QueryFilter::default())?;
            let start = Instant::now();
            let expected = reference_query(black_box(&fixture), query, radius);
            let reference = start.elapsed();
            assert_eq!(found.stats.synchronized, stage == "dirty-point");
            assert_eq!(found.hits.len(), expected.len());
            for (hit, (id, distance)) in found.hits.iter().zip(expected) {
                assert_eq!(hit.collider, id);
                if let Some(ray) = hit.ray {
                    assert!((ray.distance - distance).abs() < 1e-9);
                }
            }
            let reserved = found.stats.reserved_result_bytes;
            Sample {
                total: timing.total,
                reference,
                synchronization: timing.synchronization,
                traversal: timing.traversal_and_geometry,
                ordering: timing.ordering,
                hits: found.hits.len(),
                visits: found.stats.node_visits,
                leaves: found.stats.leaf_examinations,
                live: std::mem::size_of_val(found.hits),
                reserved,
                grew: reserved > retained,
                ..Sample::default()
            }
            .write(trial, stage);
            retained = reserved;
        }
    }
    Ok(())
}

fn reference_query(
    fixture: &[(BodyId, ColliderId, [f64; 2])],
    query: SpatialQuery,
    radius: f64,
) -> Vec<(ColliderId, f64)> {
    // The generated benchmark casts are horizontal and only contain circles.
    let mut result = Vec::new();
    for &(_, id, [x, y]) in fixture {
        let value = match query {
            SpatialQuery::Point([a, b]) => ((x - a).hypot(y - b) <= radius).then_some(0.0),
            SpatialQuery::Region { min, max } => {
                ((x - x.clamp(min[0], max[0])).hypot(y - y.clamp(min[1], max[1])) <= radius)
                    .then_some(0.0)
            }
            SpatialQuery::Segment { from, to, .. } => {
                let dy = y - from[1];
                let d = x - from[0] - (radius * radius - dy * dy).sqrt();
                (dy.abs() <= radius && (0.0..=to[0] - from[0]).contains(&d)).then_some(d)
            }
        };
        if let Some(value) = value {
            result.push((id, value));
        }
    }
    if let SpatialQuery::Segment { mode, .. } = query {
        result.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        if mode == RayMode::Closest {
            result.truncate(1);
        }
    }
    result
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(kind), Some(count), None) = (args.next(), args.next(), args.next()) else {
        return Err(
            "usage: physics_interaction interactive|sparse|persistent|churn|queries COUNT".into(),
        );
    };
    let n: usize = count.parse()?;
    let allowed = match kind.as_str() {
        "interactive" => n == 8,
        "queries" => [8, 1000, 10000].contains(&n),
        "sparse" | "persistent" | "churn" => [1000, 10000].contains(&n),
        _ => false,
    };
    if !allowed {
        return Err("unsupported benchmark case or size".into());
    }
    println!("case,{kind},{n}");
    println!(
        "columns,trial,phase,stage,total_ns,reference_ns,preparation_ns,publication_ns,synchronization_ns,traversal_ns,ordering_ns,pairs,events,batches,live,reserved,grew,visits,leaves,hits"
    );
    if kind == "queries" {
        queries(n)?;
    } else {
        events(&kind, n)?;
    }
    println!("complete");
    Ok(())
}
