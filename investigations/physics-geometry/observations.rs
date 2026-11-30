use std::hint::black_box;
use std::time::Instant;

use crate::fixtures::{Rng, rotate};
use crate::manifold::contact;
use crate::math::Vec2;
use crate::shapes::{Box2, Circle, Shape};

const SEED: u64 = 0xa872_4b1c_882e_03dd;
const FIXTURES: usize = 4096;
const SWEEPS: usize = 16;
const WARMUP_SWEEPS: usize = 2;
const REPEATS: usize = 5;

pub fn run() {
    println!(
        "seed={SEED:#018x} fixtures={FIXTURES} sweeps={SWEEPS} warmup_sweeps={WARMUP_SWEEPS} repeats={REPEATS}"
    );
    println!(
        "kernel,repeat,operations,contacts_per_sweep,one_per_sweep,two_per_sweep,elapsed_ns,ns_per_operation,checksum"
    );
    let mut rng = Rng::new(SEED);
    let mut circles = Vec::with_capacity(FIXTURES);
    let mut boxes = Vec::with_capacity(FIXTURES);
    let mut pairs: [[Vec<[Shape; 2]>; 2]; 3] =
        std::array::from_fn(|_| std::array::from_fn(|_| Vec::with_capacity(FIXTURES)));

    for _ in 0..FIXTURES {
        let origin = Vec2::new(rng.range(-200.0, 200.0), rng.range(-200.0, 200.0));
        let angles = [rng.range(-3.0, 3.0), rng.range(-3.0, 3.0)];
        let radii = [rng.range(0.7, 1.3), rng.range(0.7, 1.3)];
        let halves = [
            Vec2::new(rng.range(0.7, 1.3), rng.range(0.7, 1.3)),
            Vec2::new(rng.range(0.7, 1.3), rng.range(0.7, 1.3)),
        ];
        let jitter = rng.range(-0.4, 0.4);
        let make_circle = |center, r| Shape::Circle(Circle::new(center, r).unwrap());
        let make_box = |center, h, angle| Shape::Box(Box2::new(center, h, angle).unwrap());
        let circle = make_circle(origin, radii[0]);
        let rect = make_box(origin, halves[0], angles[0]);
        circles.push(circle);
        boxes.push(rect);

        for (i, gap) in [0.6, -0.2].into_iter().enumerate() {
            let cc_offset = rotate(Vec2::new(radii[0] + radii[1] + gap, 0.0), angles[0]);
            pairs[0][i].push([circle, make_circle(origin + cc_offset, radii[1])]);

            let cb_offset = rotate(Vec2::new(radii[0] + halves[0].x + gap, jitter), angles[0]);
            pairs[1][i].push([make_circle(origin + cb_offset, radii[0]), rect]);

            let bb_offset = rotate(Vec2::new(if i == 0 { 4.0 } else { 0.7 }, jitter), angles[0]);
            pairs[2][i].push([rect, make_box(origin + bb_offset, halves[1], angles[1])]);
        }
    }

    let bounds = |shape: Shape| {
        let result = black_box(shape.aabb());
        result.min().x + result.min().y + result.max().x + result.max().y
    };
    measure("circle-aabb", &circles, [0; 3], bounds);
    measure("box-aabb", &boxes, [0; 3], bounds);
    let names = [
        ["cc-separated", "cc-contact"],
        ["cb-separated", "cb-contact"],
        ["bb-sat-reject", "bb-manifold"],
    ];
    for (cases, names) in pairs.iter().zip(names) {
        for (i, (fixtures, name)) in cases.iter().zip(names).enumerate() {
            let mut counts = [0; 3];
            for &[a, b] in fixtures {
                if let Some(m) = contact(11, a, 23, b).unwrap() {
                    counts[0] += 1;
                    counts[m.points().len()] += 1;
                }
            }
            assert_eq!(counts[0], i * FIXTURES);
            measure(name, fixtures, counts, |[a, b]| {
                if let Some(m) = black_box(contact(11, a, 23, b)).unwrap() {
                    m.normal.x
                        + m.points()
                            .iter()
                            .map(|p| p.a.x + p.b.y + p.separation)
                            .sum::<f64>()
                } else {
                    -1.0
                }
            });
        }
    }
}

fn measure<T: Copy>(name: &str, inputs: &[T], counts: [usize; 3], kernel: impl Fn(T) -> f64) {
    let run_sweeps = |sweeps| {
        let mut sum = 0.0;
        for _ in 0..sweeps {
            for &input in inputs {
                sum += kernel(black_box(input));
            }
        }
        black_box(sum)
    };
    let _ = run_sweeps(WARMUP_SWEEPS);
    let mut checksum = None;
    let operations = SWEEPS * inputs.len();
    for repeat in 1..=REPEATS {
        let start = Instant::now();
        let sum = run_sweeps(SWEEPS);
        let time = start.elapsed();
        assert!(sum.is_finite());
        assert_eq!(*checksum.get_or_insert(sum.to_bits()), sum.to_bits());
        println!(
            "{name},{repeat},{operations},{},{},{},{},{:.3},{sum:.17e}",
            counts[0],
            counts[1],
            counts[2],
            time.as_nanos(),
            time.as_secs_f64() * 1e9 / operations as f64,
        );
    }
}
