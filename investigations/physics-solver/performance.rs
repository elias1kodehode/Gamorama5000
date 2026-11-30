use std::hint::black_box;
use std::io::Write;
use std::mem::size_of;
use std::time::Instant;

use crate::body::{Body, Material, Pose, ShapeSpec};
use crate::cache::Cache;
use crate::contract::{BodyKind, ColliderId};
use crate::fixtures;
use crate::math::Vec2;
use crate::simulation::settings;
use crate::solver::{self, Input, Preparation, Row};
use crate::world::{Config, MAX_WALL, MEMORY_KEYS, STAGES, Stages, World};
use crate::{Error, MAX_BODIES, MAX_MANIFOLDS, MAX_WORK, reserve};

const WARMUP: usize = 8;
const MEASURED: usize = 24;
const TRIALS: usize = WARMUP + MEASURED;

struct Workload {
    initial: Vec<Body>,
    pairs: Vec<[usize; 2]>,
}

impl Workload {
    fn new(layout: &str, points: usize) -> Result<Self, Error> {
        let chain = layout == "chain";
        let count = if chain { points / 2 } else { points };
        let bodies = if chain {
            count.checked_add(1)
        } else {
            count.checked_mul(2)
        };
        let bodies = bodies
            .filter(|&n| n <= MAX_BODIES)
            .ok_or(Error::Limit("performance population"))?;
        if count > MAX_MANIFOLDS {
            return Err(Error::Limit("performance manifolds"));
        }
        let mut initial = Vec::new();
        let mut pairs = Vec::new();
        reserve(&mut initial, bodies)?;
        reserve(&mut pairs, count)?;
        for i in 0..bodies {
            let (x, shape) = if chain {
                (
                    i as f64 * 0.999,
                    ShapeSpec::Box {
                        half_x: 0.5,
                        half_y: 0.5,
                    },
                )
            } else {
                (
                    (i / 2) as f64 * 3.0 + (i % 2) as f64 * 0.999,
                    ShapeSpec::Circle(0.5),
                )
            };
            let mut body = Body::new(
                ColliderId {
                    slot: i as u32,
                    generation: 1,
                },
                BodyKind::Dynamic,
                Pose::at(x, 0.0),
                shape,
                1.0 + (i % 3) as f64 * 0.5,
                Material::DEFAULT,
            )?;
            body.velocity = if chain {
                Vec2::new(
                    0.08 * ((i % 7) as f64 - 3.0),
                    0.035 * ((i % 5) as f64 - 2.0),
                )
            } else if i % 2 == 0 {
                Vec2::new(0.35, 0.10)
            } else {
                Vec2::new(-0.15, -0.20)
            };
            initial.push(body);
        }
        for i in 0..count {
            let a = if chain { i } else { 2 * i };
            pairs.push([a, a + 1]);
        }
        let mut state = 918_573_u64;
        for i in (1..pairs.len()).rev() {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            pairs.swap(i, (state >> 32) as usize % (i + 1));
        }
        Ok(Self { initial, pairs })
    }
}

pub fn run(
    out: &mut impl Write,
    layout: &str,
    points: Option<usize>,
    variant: &str,
) -> Result<(), Error> {
    let points = points.ok_or(Error::Invalid("performance point count"))?;
    let cfg = settings(variant)?;
    match layout {
        "pairs" | "chain" if matches!(points, 100 | 1000 | 10000) => {
            let work = points
                .checked_mul(cfg.velocity + 3)
                .and_then(|n| n.checked_mul(TRIALS + 1));
            if work.is_none_or(|n| n > MAX_WORK) {
                return Err(Error::Limit("performance work"));
            }
        }
        "step" if points == 0 => {}
        _ => return Err(Error::Invalid("performance layout or point count")),
    }
    writeln!(
        out,
        "performance_meta,{layout},{points},{variant},{},{WARMUP},{MEASURED}",
        cfg.velocity
    )?;
    writeln!(
        out,
        "performance_columns,trial,phase,points,manifolds,{}",
        STAGES.join(",")
    )?;
    writeln!(
        out,
        "performance_memory_columns,trial,phase,grew,{}",
        MEMORY_KEYS.join(",")
    )?;
    if layout == "step" {
        integrated(out, cfg)?;
    } else {
        prepared(out, Workload::new(layout, points)?, cfg)?;
    }
    writeln!(out, "performance_complete,{WARMUP},{MEASURED}")?;
    Ok(())
}

fn prepared(out: &mut impl Write, input: Workload, cfg: Config) -> Result<(), Error> {
    let deadline = Instant::now();
    let mut bodies = input.initial.clone();
    let mut contacts = Vec::new();
    let mut prep = Preparation::default();
    let mut cache = Cache::default();
    let mut before = prepared_memory(&bodies, &contacts, &prep, &cache);
    for trial in 0..=TRIALS {
        if deadline.elapsed() >= MAX_WALL {
            return Err(Error::Timeout);
        }
        bodies.copy_from_slice(&input.initial);
        let amplitude = if trial == 0 {
            0.55
        } else {
            0.85 + (trial % 7) as f64 * 0.05
        };
        for b in &mut bodies {
            b.velocity = b.velocity * amplitude;
        }
        let start = Instant::now();
        let mut stages = Stages::default();
        let t = Instant::now();
        contacts.clear();
        reserve(&mut contacts, input.pairs.len())?;
        for &[a, b] in &input.pairs {
            let (a, b) = (&bodies[a], &bodies[b]);
            let m = solver::geometry(a, b)?
                .ok_or(Error::Numerical("constructed contact disappeared"))?;
            contacts.push(Input::new(a.id, b.id, m));
        }
        stages.geometry = t.elapsed().as_nanos();
        let t = Instant::now();
        prep.order(&contacts, cfg.one_point, cfg.reverse)?;
        stages.order = t.elapsed().as_nanos();
        let t = Instant::now();
        prep.resolve(&bodies)?;
        stages.resolve = t.elapsed().as_nanos();
        let t = Instant::now();
        prep.prepare(&bodies)?;
        stages.prepare = t.elapsed().as_nanos();
        if cfg.warm {
            let t = Instant::now();
            black_box(cache.recover(&mut prep.rows));
            stages.matching = t.elapsed().as_nanos();
            let t = Instant::now();
            black_box(Cache::apply(&prep.rows, &mut bodies)?);
            stages.warm = t.elapsed().as_nanos();
        }
        let t = Instant::now();
        black_box(solver::solve(&mut prep.rows, &mut bodies, cfg.velocity)?);
        black_box(&bodies);
        black_box(&prep.rows);
        stages.velocity = t.elapsed().as_nanos();
        if cfg.warm {
            let t = Instant::now();
            cache.begin_update(prep.rows.len())?;
            for r in &prep.rows {
                cache.keep_row(r);
            }
            black_box(cache.finish_update());
            stages.update = t.elapsed().as_nanos();
        }
        stages.total = start.elapsed().as_nanos();
        let memory = prepared_memory(&bodies, &contacts, &prep, &cache);
        emit(
            out,
            trial,
            prep.rows.len(),
            contacts.len(),
            stages,
            memory,
            grew(before, memory),
        )?;
        before = memory;
    }
    Ok(())
}

fn integrated(out: &mut impl Write, cfg: Config) -> Result<(), Error> {
    let deadline = Instant::now();
    for trial in 1..=TRIALS {
        if deadline.elapsed() >= MAX_WALL {
            return Err(Error::Timeout);
        }
        let mut fixture = fixtures::make("stack5", 9175)?;
        fixture.bodies.last_mut().unwrap().velocity.x = 0.01;
        let mut world = World::new(cfg, fixture.bodies)?;
        for _ in 0..8 {
            black_box(world.step(false)?);
        }
        let before = world.memory();
        let result = world.step(false)?;
        black_box(&world.bodies);
        let after = world.memory();
        emit(
            out,
            trial,
            result.points,
            result.manifolds,
            result.times,
            after,
            grew(before, after),
        )?;
    }
    Ok(())
}

fn prepared_memory(
    bodies: &Vec<Body>,
    contacts: &Vec<Input>,
    prep: &Preparation,
    cache: &Cache,
) -> [usize; MEMORY_KEYS.len()] {
    let (temp, temp_capacity) = prep.temporary_bytes();
    let (live_cache, cache_capacity) = cache.bytes();
    [
        bodies.len() * size_of::<Body>(),
        bodies.capacity() * size_of::<Body>(),
        prep.rows.len() * size_of::<Row>(),
        prep.rows.capacity() * size_of::<Row>(),
        live_cache,
        cache_capacity,
        temp + contacts.len() * size_of::<Input>(),
        temp_capacity + contacts.capacity() * size_of::<Input>(),
    ]
}

fn grew(before: [usize; MEMORY_KEYS.len()], after: [usize; MEMORY_KEYS.len()]) -> bool {
    [1, 3, 5, 7].into_iter().any(|i| after[i] > before[i])
}

fn emit(
    out: &mut impl Write,
    trial: usize,
    points: usize,
    manifolds: usize,
    times: Stages,
    memory: [usize; MEMORY_KEYS.len()],
    growth: bool,
) -> Result<(), Error> {
    let phase = if trial == 0 {
        "seed"
    } else if trial <= WARMUP {
        "warmup"
    } else {
        "measured"
    };
    write!(out, "performance,{trial},{phase},{points},{manifolds}")?;
    for value in times.values() {
        write!(out, ",{value}")?;
    }
    writeln!(out)?;
    write!(
        out,
        "performance_memory,{trial},{phase},{}",
        u8::from(growth)
    )?;
    for value in memory {
        write!(out, ",{value}")?;
    }
    writeln!(out)?;
    Ok(())
}
