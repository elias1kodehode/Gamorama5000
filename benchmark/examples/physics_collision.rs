//! Controlled headless measurements of the production detection path.

use std::error::Error;
use std::hint::black_box;
use std::io::{self, Write};

use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, ColliderDesc2d, ColliderId, ColliderPair,
    CollisionFilter2d, MassProperties2d, PhysicsWorld2d, Pose2d, Shape2d, Velocity2d,
};

const CASES: &[&str] = &[
    "sparse",
    "mostly-static",
    "mixed",
    "moderate",
    "coherent",
    "teleports",
    "churn",
    "growth",
];
const SAMPLE_IDS: usize = 32;

#[derive(Clone, Copy)]
struct Row {
    body: BodyId,
    collider: ColliderId,
    seed_index: usize,
    pose: Pose2d,
}

fn add(
    world: &mut PhysicsWorld2d,
    fixture: &str,
    count: usize,
    i: usize,
) -> Result<Row, Box<dyn Error>> {
    let side = count.isqrt() + 1;
    let spacing = if fixture == "moderate" { 0.823 } else { 2.51 };
    let jitter = (i % 19) as f64 * 0.0071;
    let pose = Pose2d {
        position: [
            (i % side) as f64 * spacing + jitter,
            (i / side) as f64 * spacing + jitter * 0.73,
        ],
        angle: if fixture == "mixed" {
            (i % 31) as f64 * 0.027
        } else {
            0.0
        },
    };
    let velocity = Velocity2d::default();
    let mode = match fixture {
        "mostly-static" if !i.is_multiple_of(10) => BodyMode2d::Static,
        "mixed" if i.is_multiple_of(5) => BodyMode2d::Static,
        "mixed" if i.is_multiple_of(7) => BodyMode2d::Kinematic { velocity },
        _ => BodyMode2d::Dynamic {
            velocity,
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 1.0,
            },
        },
    };
    let radius = match fixture {
        "mixed" if i.is_multiple_of(97) => 5.9,
        "mixed" => 0.23 + (i % 17) as f64 * 0.097,
        "moderate" => 0.49,
        _ => 0.29 + (i % 7) as f64 * 0.023,
    };
    let shape = if fixture == "mixed" && i.is_multiple_of(2) {
        Shape2d::Box {
            half_extents: [radius, 0.371 * radius],
        }
    } else {
        Shape2d::Circle { radius }
    };
    let mut info = ColliderDesc2d::new(shape);
    if fixture == "mixed" {
        info.sensor = i.is_multiple_of(13);
        info.filter = CollisionFilter2d {
            category: 1 << (i % 3),
            mask: if i.is_multiple_of(7) { 3 } else { 7 },
        };
    }
    let body = world.create_body(BodyDesc2d { pose, mode })?;
    let collider = world.attach_collider(body, info)?;
    Ok(Row {
        body,
        collider,
        seed_index: i,
        pose,
    })
}

fn advance(
    world: &mut PhysicsWorld2d,
    rows: &mut [Row],
    fixture: &str,
    count: usize,
    tick: usize,
) -> Result<(), Box<dyn Error>> {
    for row in rows {
        let i = row.seed_index;
        if fixture == "churn" && (i + tick).is_multiple_of(64) {
            world.destroy_body(row.body)?;
            *row = add(world, fixture, count, i)?;
            continue;
        }
        let mut pose = row.pose;
        let v = tick as f64;
        let displacement = match fixture {
            "mostly-static" if !i.is_multiple_of(10) => continue,
            "mostly-static" | "sparse" => {
                [(i % 7) as f64 * v * 0.0062, -((i % 11) as f64) * v * 0.004]
            }
            "coherent" => [v * 0.013, -v * 0.007],
            "moderate" => [v * 0.006, 0.0],
            "mixed" if !i.is_multiple_of(5) => [(i % 11) as f64 * 0.008 * v, 0.011 * v],
            "teleports" if i.is_multiple_of(5) => [
                (if tick.is_multiple_of(2) { 1.0 } else { -1.0 }) * 17.27,
                10.04,
            ],
            _ => continue,
        };
        pose.position[0] += displacement[0];
        pose.position[1] += displacement[1];
        world.teleport(row.body, pose)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Oracle {
    collider: ColliderId,
    kind: BodyKind,
    desc: ColliderDesc2d,
    min: [f64; 2],
    max: [f64; 2],
}

fn oracle(world: &PhysicsWorld2d, row: Row) -> Result<Oracle, Box<dyn Error>> {
    let b = world.body(row.body)?;
    let desc = world.collider(row.collider)?.desc;
    let extents = match desc.shape {
        Shape2d::Circle { radius } => [radius; 2],
        Shape2d::Box {
            half_extents: [x, y],
        } => {
            let (s, c) = b.pose.angle.sin_cos();
            let norm = s.hypot(c);
            let (s, c) = (s.abs() / norm, c.abs() / norm);
            [
                (c * x).next_up() + (s * y).next_up(),
                (s * x).next_up() + (c * y).next_up(),
            ]
            .map(f64::next_up)
        }
    };
    let min = std::array::from_fn(|i| (b.pose.position[i] - extents[i]).next_down());
    let max = std::array::from_fn(|i| (b.pose.position[i] + extents[i]).next_up());
    Ok(Oracle {
        collider: row.collider,
        kind: b.kind,
        desc,
        min,
        max,
    })
}

fn eligible(a: Oracle, b: Oracle) -> bool {
    let responds = match (a.kind, b.kind) {
        (BodyKind::Dynamic, _) | (_, BodyKind::Dynamic) => true,
        (BodyKind::Static, BodyKind::Static) => false,
        _ => a.desc.sensor || b.desc.sensor,
    };
    let (fa, fb) = (a.desc.filter, b.desc.filter);
    responds
        && fa.category & fb.mask != 0
        && fb.category & fa.mask != 0
        && a.min[0] <= b.max[0]
        && b.min[0] <= a.max[0]
        && a.min[1] <= b.max[1]
        && b.min[1] <= a.max[1]
}

fn pair(a: Oracle, b: Oracle) -> ColliderPair {
    ColliderPair {
        a: a.collider.min(b.collider),
        b: a.collider.max(b.collider),
    }
}

fn audit(
    world: &PhysicsWorld2d,
    rows: &[Row],
    actual: &[ColliderPair],
) -> Result<(&'static str, usize), Box<dyn Error>> {
    world.validate_collision_index()?;
    let mut proxies = rows
        .iter()
        .copied()
        .map(|r| oracle(world, r))
        .collect::<Result<Vec<_>, _>>()?;
    proxies.sort_unstable_by_key(|p| p.collider);
    assert!(actual.windows(2).all(|p| p[0] < p[1]));
    for p in actual {
        let lookup = |id| proxies[proxies.binary_search_by_key(&id, |r| r.collider).unwrap()];
        assert!(p.a < p.b && eligible(lookup(p.a), lookup(p.b)));
    }
    let n = proxies.len();
    if n <= 10_000 {
        let mut expected = Vec::new();
        for (i, &a) in proxies.iter().enumerate() {
            expected.extend(
                proxies[i + 1..]
                    .iter()
                    .copied()
                    .filter(|&b| eligible(a, b))
                    .map(|b| pair(a, b)),
            );
        }
        assert_eq!(expected, actual);
        Ok(("exact", n * n.saturating_sub(1) / 2))
    } else {
        for i in (0..SAMPLE_IDS).map(|s| s * n / SAMPLE_IDS) {
            for (j, &b) in proxies.iter().enumerate() {
                if i != j {
                    let a = proxies[i];
                    assert_eq!(actual.binary_search(&pair(a, b)).is_ok(), eligible(a, b));
                }
            }
        }
        Ok(("sampled", SAMPLE_IDS * (n - 1)))
    }
}

fn observe(
    output: &mut impl Write,
    world: &mut PhysicsWorld2d,
    rows: &[Row],
    tick: usize,
    phase: &str,
    verify: bool,
) -> Result<(), Box<dyn Error>> {
    let (result, times) = world.detect_collisions_profiled()?;
    let stats = black_box(result.stats);
    assert_eq!(
        stats.candidates,
        stats.narrow_rejections + result.contacts.len()
    );
    assert_eq!(
        stats.physical_manifolds + stats.sensor_manifolds,
        result.contacts.len()
    );
    let candidates = if verify {
        for c in result.contacts {
            assert!(result.candidates.binary_search(&c.pair).is_ok());
            assert!((1..=2).contains(&c.points().len()));
            assert!((c.normal[0].hypot(c.normal[1]) - 1.0).abs() < 2e-15);
        }
        Some(result.candidates.to_vec())
    } else {
        None
    };
    let storage = stats.storage;
    let (b, c) = (world.body_storage(), world.collider_storage());
    write!(output, "sample,{tick},{phase}")?;
    let durations = [
        times.geometry_refresh,
        times.tree_maintenance,
        times.traversal,
        times.ordering,
        times.narrow_phase,
        times.total,
    ];
    for t in durations {
        write!(output, ",{}", t.as_nanos())?;
    }
    for value in [
        rows.len(),
        usize::from(stats.initial_build),
        stats.geometry_updates,
        stats.tree_inserts,
        stats.tree_removes,
        stats.retained_bounds,
        stats.escaped_reinsertions,
        stats.shrink_reinsertions,
        stats.tree_height as usize,
        stats.node_slots,
        stats.live_nodes,
        stats.node_visits as usize,
        stats.raw_leaf_encounters as usize,
        stats.traversal_peak,
        stats.candidates,
        stats.narrow_rejections,
        stats.physical_manifolds,
        stats.sensor_manifolds,
        stats.points,
        storage.geometry_live,
        storage.geometry_reserved,
        storage.tree_live,
        storage.tree_reserved,
        storage.output_live,
        storage.output_reserved,
        storage.scratch_reserved,
        stats.bulk_order_bytes,
        usize::from(stats.scratch_grew),
        b.live_record_bytes + b.slot_bytes,
        b.reserved_bytes,
        c.live_record_bytes + c.slot_bytes,
        c.reserved_bytes,
    ] {
        write!(output, ",{value}")?;
    }
    writeln!(output)?;
    if let Some(pairs) = candidates {
        let (coverage, checks) = audit(world, rows, &pairs)?;
        writeln!(
            output,
            "coverage,{tick},{coverage},{checks},{}",
            pairs.len()
        )?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [workload, count] = args.as_slice() else {
        return Err("usage: physics_collision FIXTURE 1000|10000|100000".into());
    };
    let count = count.parse::<usize>()?;
    if !CASES.contains(&workload.as_str())
        || !matches!(count, 1000 | 10000 | 100000)
        || (count == 100000 && !matches!(workload.as_str(), "sparse" | "mostly-static"))
    {
        return Err("unsupported bounded scenario".into());
    }
    let mut output = io::BufWriter::new(io::stdout().lock());
    writeln!(output, "case,{workload},{count}")?;
    writeln!(
        output,
        "sample_columns,tick,phase,geometry_ns,maintenance_ns,traversal_ns,ordering_ns,narrow_ns,total_ns,live,initial_build,refreshed,inserts,removes,retained,escapes,shrinks,height,node_slots,live_nodes,visits,raw,traversal_peak,candidates,rejected,physical,sensor,points,geometry_live,geometry_reserved,tree_live,tree_reserved,output_live,output_reserved,scratch_reserved,bulk_order_bytes,scratch_grew,body_live,body_reserved,collider_live,collider_reserved"
    )?;
    let mut world = PhysicsWorld2d::new()?;
    world.reserve_bodies(count)?;
    world.reserve_colliders(count)?;
    let mut rows = Vec::with_capacity(count);
    if workload == "growth" {
        let empty = world.detect_collisions()?;
        assert!(empty.contacts.is_empty());
        for tick in 0..4 {
            for i in rows.len()..(tick + 1) * (count / 4) {
                rows.push(add(&mut world, workload, count, i)?);
            }
            observe(
                &mut output,
                &mut world,
                &rows,
                tick,
                if tick == 0 { "cold" } else { "growth" },
                true,
            )?;
        }
    } else {
        for i in 0..count {
            rows.push(add(&mut world, workload, count, i)?);
        }
        for tick in 0..8 {
            let phase = match tick {
                0 => "cold",
                1 | 2 => "warmup",
                _ => "steady",
            };
            if tick != 0 {
                advance(&mut world, &mut rows, workload, count, tick)?;
            }
            observe(
                &mut output,
                &mut world,
                &rows,
                tick,
                phase,
                matches!(tick, 0 | 7),
            )?;
        }
    }
    writeln!(output, "complete")?;
    output.flush()?;
    Ok(())
}
