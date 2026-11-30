use crate::fixtures::{
    COMBINATIONS, DISTRIBUTIONS, PER_DISTRIBUTION, Pair, Rng, SEED, pair, rotate,
};
use crate::manifold::{Manifold, contact};
use crate::math::Vec2;
use crate::reference::{self, Expected};
use crate::shapes::{Error, Shape};

#[derive(Default)]
struct Row {
    reference: usize,
    candidate: usize,
    one: usize,
    two: usize,
    ambiguous: usize,
    ambiguous_disagreement: usize,
    separated: usize,
    errors: usize,
    mismatches: usize,
    invariant_failures: usize,
}

#[derive(Debug, Default)]
struct Worst {
    normalization: f64,
    witness: f64,
    separation: f64,
    round_trip: f64,
    shifted_witness: f64,
    rotated_witness: f64,
    shifted_normal: f64,
    rotated_normal: f64,
    shifted_separation: f64,
    rotated_separation: f64,
    small_offset_round_trip: f64,
    large_offset_round_trip: f64,
    small_at_large_offset: f64,
    large_at_large_offset: f64,
    corrections: usize,
    rigid_pairs: usize,
}

pub fn run() -> bool {
    let mut rng = Rng::new(SEED);
    let mut worst = Worst::default();
    println!("seed={SEED:#018x} samples_per_row={PER_DISTRIBUTION}");
    println!(
        "combo,distribution,cases,reference_hits,candidate_hits,one_point,two_points,ambiguous,ambiguous_disagreements,separated,errors,mismatches,invariant_failures"
    );
    let mut passed = true;
    for (combo, combination) in COMBINATIONS.iter().enumerate() {
        for (distribution, name) in DISTRIBUTIONS.iter().enumerate() {
            let mut row = Row::default();
            for index in 0..PER_DISTRIBUTION {
                let input = pair(combo, distribution, index, &mut rng);
                let context = || format!("{combination}/{name}/{index} {input:?}");
                let a = input.0.shape();
                let b = input.1.shape();
                let expected = reference::classify(input);
                let band = comparison_bound(input);
                let ambiguous = expected.gap.abs() <= band && distribution != 2;
                row.reference += usize::from(expected.hit);
                row.ambiguous += usize::from(ambiguous);

                let actual = contact(11, a, 23, b);
                let has_contact = actual.is_ok_and(|m| m.is_some());
                if let Err(error) = actual {
                    row.errors += 1;
                    println!(
                        "kernel-error {} oracle={} gap={:.17e} band={band:.17e} ambiguous={ambiguous} error={error:?}",
                        context(),
                        expected.hit,
                        expected.gap
                    );
                    if !ambiguous || error != Error::UnusableManifold {
                        row.mismatches += 1;
                    }
                }
                if has_contact != expected.hit {
                    if ambiguous {
                        row.ambiguous_disagreement += 1;
                        if row.ambiguous_disagreement == 1 {
                            println!(
                                "boundary-example {} oracle={} candidate={has_contact} gap={:.17e} band={band:.17e}",
                                context(),
                                expected.hit,
                                expected.gap
                            );
                        }
                    } else if actual.is_ok() {
                        row.mismatches += 1;
                        println!(
                            "classification-failure {} oracle={} gap={:.17e} band={band:.17e} actual={actual:?}",
                            context(),
                            expected.hit,
                            expected.gap
                        );
                    }
                }

                let result = (|| -> Result<(), &'static str> {
                    if distribution == 2 && (!has_contact || !expected.hit) {
                        return Err("exact dyadic touching");
                    }
                    if contact(23, b, 11, a) != actual.map(|m| m.map(Manifold::reversed)) {
                        return Err("order symmetry");
                    }
                    if (has_contact || expected.hit && !ambiguous) && !a.aabb().overlaps(b.aabb()) {
                        return Err("AABB false negative");
                    }
                    for spec in [input.0, input.1] {
                        if let Shape::Box(rect) = spec.shape() {
                            let bounds = Shape::Box(rect).aabb();
                            for (x, y) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                                let p = Vec2::new(x * rect.half().x, y * rect.half().y);
                                let world = rect.world_point(p);
                                if !bounds.contains(world) {
                                    return Err("AABB vertex containment");
                                }
                                let error = (rect.local_point(world) - p).length();
                                worst.round_trip = worst.round_trip.max(error);
                                if spec.center.max_abs() < 100.0 {
                                    worst.small_offset_round_trip =
                                        worst.small_offset_round_trip.max(error);
                                } else {
                                    worst.large_offset_round_trip =
                                        worst.large_offset_round_trip.max(error);
                                    if spec.size() < 0.01 {
                                        worst.small_at_large_offset =
                                            worst.small_at_large_offset.max(error);
                                    } else if spec.size() > 100.0 {
                                        worst.large_at_large_offset =
                                            worst.large_at_large_offset.max(error);
                                    }
                                }
                                if error > world_bound(input) {
                                    return Err("transform round trip");
                                }
                            }
                        }
                    }
                    if let Ok(Some(m)) = actual {
                        row.candidate += 1;
                        match m.points().len() {
                            1 => row.one += 1,
                            2 if combo == 3 => row.two += 1,
                            _ => return Err("point count"),
                        }
                        check_manifold(input, m, &mut worst)?;
                        check_correction(input, &expected, m, &mut worst)?;
                    }
                    row.separated += usize::from(actual == Ok(None));
                    // Generic rotations and a large change of origin on a bounded
                    // deterministic subset. These distributions avoid deliberately
                    // coincident centers, parallel edges and exact feature ties.
                    if (distribution == 0 || distribution == 1) && index % 4 == 0 {
                        check_rigid(input, actual, &mut worst)?;
                    }
                    Ok(())
                })();
                if let Err(reason) = result {
                    row.invariant_failures += 1;
                    println!(
                        "invariant-failure {reason} {} gap={:.17e} actual={actual:?}",
                        context(),
                        expected.gap
                    );
                }
            }
            println!(
                "{combination},{name},{PER_DISTRIBUTION},{},{},{},{},{},{},{},{},{},{}",
                row.reference,
                row.candidate,
                row.one,
                row.two,
                row.ambiguous,
                row.ambiguous_disagreement,
                row.separated,
                row.errors,
                row.mismatches,
                row.invariant_failures
            );
            passed &= row.mismatches == 0 && row.invariant_failures == 0;
        }
    }
    println!("worst={worst:#?}");
    println!("overall={}", if passed { "pass" } else { "fail" });
    passed
}

// Relative allowance for independent arithmetic over represented centers.
// Only classification close to zero can be ambiguous. Exact test fixtures
// are still expected to classify as contact.
fn comparison_bound(Pair(a, b): Pair) -> f64 {
    4e-18 + 32.0 * f64::EPSILON * a.size().max(b.size()).max((b.center - a.center).max_abs())
}

// Independent bound for world witnesses after coordinate addition/subtraction.
fn world_bound(p @ Pair(a, b): Pair) -> f64 {
    comparison_bound(p) + 4.0 * f64::EPSILON * a.center.max_abs().max(b.center.max_abs())
}

fn check_manifold(input: Pair, m: Manifold, worst: &mut Worst) -> Result<(), &'static str> {
    let unit = (m.normal.length() - 1.0).abs();
    worst.normalization = worst.normalization.max(unit);
    if !m.normal.finite() || unit > 8.0 * f64::EPSILON {
        return Err("unit normal");
    }
    let points = m.points();
    if points.len() == 2 && points[0].features >= points[1].features {
        return Err("canonical feature order or duplicate key");
    }
    for p in points {
        if !p.a.finite() || !p.b.finite() || !p.separation.is_finite() || p.separation > 0.0 {
            return Err("finite witnesses and nonpositive separation");
        }
        let a =
            reference::witness_error(input.0, p.a, p.features[0]).ok_or("A feature ownership")?;
        let b =
            reference::witness_error(input.1, p.b, p.features[1]).ok_or("B feature ownership")?;
        worst.witness = worst.witness.max(a.max(b));
        let v = p.b - p.a;
        let separation = (v.dot(m.normal) - p.separation).abs();
        worst.separation = worst.separation.max(separation);
        let bound = world_bound(input);
        if a > bound || b > bound || separation > bound || v.cross(m.normal).abs() > bound {
            return Err("surface boundary, axial witnesses or separation identity");
        }
    }
    Ok(())
}

fn check_correction(
    input @ Pair(a, b): Pair,
    expected: &Expected,
    m: Manifold,
    worst: &mut Worst,
) -> Result<(), &'static str> {
    let margin = 8.0 * world_bound(input);
    if expected.gap >= -margin {
        return Ok(());
    }
    let depth = -expected.gap;
    // Correct slightly more than the independent minimum along +normal on
    // B, then slightly less. This also validates A's opposite direction.
    let beyond = reference::classify(Pair(a, b.shifted(m.normal * (depth + margin))));
    let short = reference::classify(Pair(a, b.shifted(m.normal * (depth - margin))));
    if beyond.hit || !short.hit {
        return Err("minimum translation direction");
    }
    worst.corrections += 1;
    Ok(())
}

fn check_rigid(
    input @ Pair(a, b): Pair,
    original: Result<Option<Manifold>, Error>,
    worst: &mut Worst,
) -> Result<(), &'static str> {
    let angle = 0.731;
    let shift = Vec2::new(125_000.0, -250_000.0);
    let stationary = |v: Vec2| v;
    let unshift = |v| v - shift;
    let unrotate = |v| rotate(v, -angle);
    let shifted = Pair(a.shifted(shift), b.shifted(shift));
    let rotated = Pair(a.rotated(angle), b.rotated(angle));
    let valid = world_bound(shifted).max(world_bound(input));
    let transformed = |Pair(a, b): Pair| contact(11, a.shape(), 23, b.shape());
    let (shifted_hit, rotated_hit) = (transformed(shifted), transformed(rotated));
    let (old, shift, spin) = match (original, shifted_hit, rotated_hit) {
        (Ok(Some(old)), Ok(Some(shift)), Ok(Some(spin))) => (old, shift, spin),
        (Ok(None), Ok(None), Ok(None)) => {
            worst.rigid_pairs += 1;
            return Ok(());
        }
        _ => return Err("rigid overlap"),
    };
    let stage =
        |new: Manifold, point_back: &dyn Fn(Vec2) -> Vec2, dir_back: &dyn Fn(Vec2) -> Vec2| {
            if old.points().len() != new.points().len() {
                return Err("rigid point count");
            }
            let mut witness: f64 = 0.0;
            let mut separation: f64 = 0.0;
            for (p, q) in old.points().iter().zip(new.points()) {
                if p.features != q.features {
                    return Err("rigid feature key");
                }
                witness = witness
                    .max((p.a - point_back(q.a)).length())
                    .max((p.b - point_back(q.b)).length());
                separation = separation.max((p.separation - q.separation).abs());
            }
            Ok((
                witness,
                separation,
                (old.normal - dir_back(new.normal)).length(),
            ))
        };
    let (witness, separation, normal) = stage(shift, &unshift, &stationary)?;
    worst.shifted_witness = worst.shifted_witness.max(witness);
    worst.shifted_separation = worst.shifted_separation.max(separation);
    worst.shifted_normal = worst.shifted_normal.max(normal);
    // Directional sensitivity of circle/circle near coincident centers needs
    // an angular allowance derived from displacement, not a length tolerance.
    let direction_scale = (b.center - a.center).length().min(a.size().min(b.size()));
    if witness > valid * (4.0 + (a.size() + b.size()) / direction_scale)
        || separation > valid * 4.0
        || normal > valid * 4.0 / direction_scale
    {
        return Err("rigid translation residual");
    }
    let (witness, separation, normal) = stage(spin, &unrotate, &unrotate)?;
    worst.rotated_witness = worst.rotated_witness.max(witness);
    worst.rotated_separation = worst.rotated_separation.max(separation);
    worst.rotated_normal = worst.rotated_normal.max(normal);
    let rotate_bound = world_bound(input) * 4.0;
    if witness > rotate_bound * (1.0 + (a.size() + b.size()) / direction_scale)
        || separation > rotate_bound
        || normal > rotate_bound / direction_scale
    {
        return Err("rigid rotation residual");
    }
    worst.rigid_pairs += 1;
    Ok(())
}
