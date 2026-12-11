//! Headless sustained query measurements and opt-in contact observation costs.

use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError, PhysicsWorld2d,
    Pose2d, Shape2d, Velocity2d,
};
use std::error::Error;
use std::hint::black_box;
use std::io::{self, BufWriter, Write};
use std::time::Instant;

const BALL: Shape2d = Shape2d::Circle { radius: 0.46 };
const BOX: Shape2d = Shape2d::Box {
    half_extents: [0.55, 0.37],
};

fn add(
    world: &mut PhysicsWorld2d,
    pose: Pose2d,
    mode: BodyMode2d,
    shape: Shape2d,
    sensor: bool,
) -> Result<BodyId, PhysicsError> {
    let body = world.create_body(BodyDesc2d { pose, mode })?;
    let mut collider = ColliderDesc2d::new(shape);
    collider.sensor = sensor;
    world.attach_collider(body, collider)?;
    Ok(body)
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

fn setup_queries(size: &str) -> Result<(PhysicsWorld2d, BodyId, f64), Box<dyn Error>> {
    let (columns, rows, spacing) = match size {
        "small" => (4, 3, 1.8),
        "mixed" => (24, 24, 1.2),
        "sparse" => (125, 80, 3.6),
        "dense" => (30, 20, 0.23),
        _ => return Err("unknown query fixture".into()),
    };
    let mut world = PhysicsWorld2d::new()?;
    let mut first = None;
    for y in 0..rows {
        for x in 0..columns {
            let i = y * columns + x;
            let body = add(
                &mut world,
                Pose2d {
                    position: [f64::from(x) * spacing, f64::from(y) * spacing],
                    angle: f64::from(i % 17) * 0.14,
                },
                match i % 3 {
                    0 => BodyMode2d::Static,
                    1 => dynamic(),
                    _ => BodyMode2d::Kinematic {
                        velocity: Velocity2d::default(),
                    },
                },
                if i % 2 == 0 { BALL } else { BOX },
                i % 11 == 1,
            )?;
            first.get_or_insert(body);
        }
    }
    Ok((world, first.unwrap(), f64::from(columns - 1) * spacing))
}

fn query(mode: &str, center: [f64; 2], span: f64) -> Result<GeometryQuery2d, Box<dyn Error>> {
    let pose = Pose2d {
        position: center,
        angle: 0.45,
    };
    let from = [-2.0, center[1]];
    let to = [span + 2.0, center[1] + 0.31];
    Ok(match mode {
        "point" | "edit-point" => GeometryQuery2d::Point {
            position: center,
            mode: QueryMode2d::All,
        },
        "circle" => GeometryQuery2d::Overlap { pose, shape: BALL },
        "box" => GeometryQuery2d::Overlap { pose, shape: BOX },
        "ray" | "all-ray" => GeometryQuery2d::Segment {
            from,
            to,
            mode: if mode == "ray" {
                QueryMode2d::Closest
            } else {
                QueryMode2d::All
            },
        },
        "circle-cast" | "box-cast" => GeometryQuery2d::Cast {
            pose: Pose2d {
                position: from,
                ..pose
            },
            shape: if mode == "circle-cast" { BALL } else { BOX },
            translation: [to[0] - from[0], to[1] - from[1]],
            mode: QueryMode2d::Closest,
        },
        _ => return Err("unknown query mode".into()),
    })
}

fn queries(size: &str, mode: &str, count: usize) -> Result<(), Box<dyn Error>> {
    let (mut world, edited, span) = setup_queries(size)?;
    let mut output = BufWriter::new(io::stdout().lock());
    writeln!(
        output,
        "tick,ns,sync_ns,geometry_updates,node_visits,leaves,narrow_tests,hits,capacity,bytes"
    )?;
    for tick in 0..count {
        let x = (tick % 29) as f64 / 28.0 * span;
        let y = ((tick / 7) % 11) as f64 * 0.19;
        let center = if mode == "edit-point" {
            let position = [0.25 * (tick % 3) as f64, 0.05];
            world.teleport(
                edited,
                Pose2d {
                    position,
                    angle: 0.1 * (tick % 5) as f64,
                },
            )?;
            position
        } else {
            [x, y]
        };
        let query = query(mode, center, span)?;
        let start = Instant::now();
        let (result, timing) = world.query_geometry_profiled(query, GeometryFilter2d::default())?;
        let ns = start.elapsed().as_nanos();
        black_box(result.hits);
        let stats = result.stats;
        writeln!(
            output,
            "{tick},{ns},{},{},{},{},{},{},{},{}",
            timing.synchronization.as_nanos(),
            stats.geometry_updates,
            stats.node_visits,
            stats.leaf_examinations,
            stats.narrow_tests,
            result.hits.len(),
            stats.result_capacity,
            stats.reserved_result_bytes
        )?;
    }
    Ok(())
}

fn steps(mode: &str, count: usize) -> Result<(), Box<dyn Error>> {
    let mut world = PhysicsWorld2d::new()?;
    match mode {
        "off" => {}
        "events" => world.set_contact_tracking(true),
        "details" => world.set_detailed_contact_tracking(true),
        _ => return Err("unknown contact tracking mode".into()),
    }
    for i in 0..512 {
        let x = f64::from(i % 32) * 2.8;
        let y = f64::from(i / 32) * 2.8;
        add(
            &mut world,
            Pose2d {
                position: [x, y - 0.4],
                angle: 0.0,
            },
            BodyMode2d::Static,
            Shape2d::Box {
                half_extents: [0.9, 0.4],
            },
            false,
        )?;
        let shape = if i % 2 == 0 { BALL } else { BOX };
        let height = if i % 2 == 0 { 0.46 } else { 0.37 };
        add(
            &mut world,
            Pose2d {
                position: [x, y + height],
                angle: 0.0,
            },
            dynamic(),
            shape,
            false,
        )?;
    }
    let mut output = BufWriter::new(io::stdout().lock());
    writeln!(output, "tick,ns,manifolds,points,reserved_bytes")?;
    for _ in 0..count {
        let (report, timing) = world.step_profiled()?;
        let bytes = world.detailed_contact_storage().map_or_else(
            || {
                world
                    .contact_event_storage()
                    .map_or(0, |stats| stats.reserved_bytes)
            },
            |stats| stats.reserved_bytes,
        );
        writeln!(
            output,
            "{},{},{},{},{}",
            report.tick,
            timing.total.as_nanos(),
            report.detected.physical_manifolds,
            report.prepared_points,
            bytes
        )?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [family, size, mode, count] if family == "query" => queries(size, mode, count.parse()?),
        [family, mode, count] if family == "step" => steps(mode, count.parse()?),
        _ => {
            Err("usage: physics_queries_contacts query FIXTURE MODE TICKS | step MODE TICKS".into())
        }
    }
}
