type Point = [f64; 2];

#[derive(Clone, Copy)]
struct Circle {
    center: Point,
    radius: f64,
}

#[derive(Debug, PartialEq)]
struct Contact {
    normal: Point,
    position: Point,
    separation: f64,
}

// The probe uses finite meter-scale fixtures with positive radii. Callers
// supply A and B in a fixed canonical order. At identical centers there
// is no physical direction to infer, so use +X in that order.
fn circle_contact(a: Circle, b: Circle) -> Option<Contact> {
    let delta = [b.center[0] - a.center[0], b.center[1] - a.center[1]];
    let distance = delta[0].hypot(delta[1]);
    let separation = distance - (a.radius + b.radius);
    if separation > 0.0 {
        return None;
    }
    let normal = if distance == 0.0 {
        [1.0, 0.0]
    } else {
        [delta[0] / distance, delta[1] / distance]
    };
    let on_a = [
        a.center[0] + normal[0] * a.radius,
        a.center[1] + normal[1] * a.radius,
    ];
    let on_b = [
        b.center[0] - normal[0] * b.radius,
        b.center[1] - normal[1] * b.radius,
    ];
    Some(Contact {
        normal,
        position: [(on_a[0] + on_b[0]) / 2.0, (on_a[1] + on_b[1]) / 2.0],
        separation,
    })
}

#[derive(Clone, Copy)]
struct Motion {
    velocity: Point,
    inverse_mass: f64,
}

#[derive(Debug)]
struct Response {
    a: Point,
    b: Point,
    impulse: f64,
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

// Frictionless normal impulses through the centers carry no torque.
// Endpoints and e in [0, 1] are fixture values.
fn impact(contact: &Contact, a: Motion, b: Motion, e: f64) -> Response {
    let [nx, ny] = contact.normal;
    let relative = [b.velocity[0] - a.velocity[0], b.velocity[1] - a.velocity[1]];
    let vn = dot(relative, contact.normal);
    let inverse_mass = a.inverse_mass + b.inverse_mass;
    if vn >= 0.0 || inverse_mass == 0.0 {
        return Response {
            a: a.velocity,
            b: b.velocity,
            impulse: 0.0,
        };
    }
    let impulse = -(1.0 + e) * vn / inverse_mass;
    Response {
        a: [
            a.velocity[0] - nx * impulse * a.inverse_mass,
            a.velocity[1] - ny * impulse * a.inverse_mass,
        ],
        b: [
            b.velocity[0] + nx * impulse * b.inverse_mass,
            b.velocity[1] + ny * impulse * b.inverse_mass,
        ],
        impulse,
    }
}

fn circle(center: Point) -> Circle {
    Circle {
        center,
        radius: 1.0,
    }
}

fn horizontal_contact() -> Contact {
    circle_contact(circle([0.0, 0.0]), circle([2.0, 0.0])).expect("two unit circles touch")
}

fn momentum(a: Point, b: Point, mass_a: f64, mass_b: f64) -> Point {
    [mass_a * a[0] + mass_b * b[0], mass_a * a[1] + mass_b * b[1]]
}

fn energy(a: Point, b: Point, mass_a: f64, mass_b: f64) -> f64 {
    (mass_a * dot(a, a) + mass_b * dot(b, b)) / 2.0
}

#[cfg(not(test))]
pub(super) fn report() {
    let first = circle([0.0, 0.0]);
    for (label, center) in [
        ("separated", [3.0, 0.0]),
        ("touching", [2.0, 0.0]),
        ("overlap", [1.0, 0.0]),
        ("coincident", [0.0, 0.0]),
    ] {
        match circle_contact(first, circle(center)) {
            Some(contact) => println!(
                "C | {label} | normal {:?}, point {:?} m, separation {} m",
                contact.normal, contact.position, contact.separation
            ),
            None => println!("C | {label} | no contact"),
        }
    }
    let contact = horizontal_contact();
    let a = Motion {
        velocity: [3.0, 1.0],
        inverse_mass: 0.5,
    };
    let b = Motion {
        velocity: [-2.0, -1.0],
        inverse_mass: 1.0,
    };
    let p_before = momentum(a.velocity, b.velocity, 2.0, 1.0);
    let k_before = energy(a.velocity, b.velocity, 2.0, 1.0);
    for e in [0.0, 0.5, 1.0] {
        let response = impact(&contact, a, b, e);
        let p = momentum(response.a, response.b, 2.0, 1.0);
        let k = energy(response.a, response.b, 2.0, 1.0);
        println!(
            "C | mA=2 kg mB=1 kg e={e:.1} | impulse {:.12} N*s | vA {:?} vB {:?} | momentum {p_before:?} -> {p:?} kg*m/s | energy {k_before:.12} -> {k:.12} J",
            response.impulse, response.a, response.b,
        );
    }
    let equal = impact(
        &contact,
        Motion {
            inverse_mass: 1.0,
            ..a
        },
        b,
        1.0,
    );
    let separating = impact(&contact, b, a, 1.0);
    let wall = impact(
        &contact,
        a,
        Motion {
            velocity: [0.0; 2],
            inverse_mass: 0.0,
        },
        1.0,
    );
    println!("C | equal masses: {equal:?} | separating: {separating:?} | immovable B: {wall:?}");
}

#[cfg(test)]
mod tests {
    use super::*;

    // Numerical tolerance for these meter-scale f64 inputs, not a solver slop.
    fn near(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() <= 1e-12,
            "{actual} versus {expected}"
        );
    }

    #[test]
    fn separated_touching_and_overlapping_circles_match_witness_geometry() {
        let first = circle([0.0, 0.0]);
        assert!(circle_contact(first, circle([3.0, 0.0])).is_none());
        let touch = horizontal_contact();
        assert_eq!(
            touch,
            Contact {
                normal: [1.0, 0.0],
                position: [1.0, 0.0],
                separation: 0.0
            }
        );
        let overlap = circle_contact(
            Circle {
                center: [0.0, 0.0],
                radius: 2.0,
            },
            circle([0.0, 2.0]),
        )
        .unwrap();
        assert_eq!(
            overlap,
            Contact {
                normal: [0.0, 1.0],
                position: [0.0, 1.5],
                separation: -1.0
            }
        );
        let swapped = circle_contact(
            circle([0.0, 2.0]),
            Circle {
                center: [0.0, 0.0],
                radius: 2.0,
            },
        )
        .unwrap();
        assert_eq!(swapped.position, overlap.position);
        assert_eq!(swapped.separation, overlap.separation);
        assert_eq!(swapped.normal, overlap.normal.map(|axis| -axis));
    }

    #[test]
    fn coincident_centers_use_a_finite_canonical_unit_axis() {
        let first = circle([2.0, -3.0]);
        let overlap = circle_contact(first, first).unwrap();
        assert_eq!(overlap.normal, [1.0, 0.0]);
        assert_eq!(overlap.position, first.center);
        assert_eq!(overlap.separation, -2.0);
        assert_eq!(dot(overlap.normal, overlap.normal), 1.0);
    }

    #[test]
    fn equal_mass_elastic_impact_exchanges_normal_velocity_only() {
        let a = Motion {
            velocity: [3.0, 1.0],
            inverse_mass: 1.0,
        };
        let b = Motion {
            velocity: [-1.0, -2.0],
            inverse_mass: 1.0,
        };
        let response = impact(&horizontal_contact(), a, b, 1.0);
        assert_eq!(response.impulse, 4.0);
        assert_eq!(response.a, [-1.0, 1.0]);
        assert_eq!(response.b, [3.0, -2.0]);
        assert_eq!(
            momentum(a.velocity, b.velocity, 1.0, 1.0),
            momentum(response.a, response.b, 1.0, 1.0)
        );
        assert_eq!(
            energy(a.velocity, b.velocity, 1.0, 1.0),
            energy(response.a, response.b, 1.0, 1.0)
        );
    }

    #[test]
    fn unequal_mass_impacts_conserve_momentum_and_follow_restitution() {
        let a = Motion {
            velocity: [3.0, 1.0],
            inverse_mass: 0.5,
        };
        let b = Motion {
            velocity: [-2.0, -1.0],
            inverse_mass: 1.0,
        };
        let p_before = momentum(a.velocity, b.velocity, 2.0, 1.0);
        let k_before = energy(a.velocity, b.velocity, 2.0, 1.0);
        for (e, expected_a, expected_b) in [
            (0.0, 4.0 / 3.0, 4.0 / 3.0),
            (0.5, 0.5, 3.0),
            (1.0, -1.0 / 3.0, 14.0 / 3.0),
        ] {
            let response = impact(&horizontal_contact(), a, b, e);
            near(response.a[0], expected_a);
            near(response.b[0], expected_b);
            assert_eq!(response.a[1], a.velocity[1]);
            assert_eq!(response.b[1], b.velocity[1]);
            near(response.b[0] - response.a[0], e * 5.0);
            for (actual, expected) in momentum(response.a, response.b, 2.0, 1.0)
                .into_iter()
                .zip(p_before)
            {
                near(actual, expected);
            }
            let k_after = energy(response.a, response.b, 2.0, 1.0);
            // Normal relative energy is (1/2) * reduced_mass * speed².
            let loss = (1.0 - e * e) * 25.0 / 3.0;
            near(k_before - k_after, loss);
        }
    }

    #[test]
    fn separating_and_immovable_pairs_get_no_spurious_impulse() {
        let left = Motion {
            velocity: [-2.0, 0.0],
            inverse_mass: 1.0,
        };
        let right = Motion {
            velocity: [3.0, 0.0],
            inverse_mass: 1.0,
        };
        let response = impact(&horizontal_contact(), left, right, 0.5);
        assert_eq!(response.impulse, 0.0);
        assert_eq!(response.a, left.velocity);
        assert_eq!(response.b, right.velocity);

        let wall = Motion {
            velocity: [0.0, 0.0],
            inverse_mass: 0.0,
        };
        let elastic = impact(&horizontal_contact(), right, wall, 1.0);
        assert_eq!(elastic.impulse, 6.0);
        assert_eq!(elastic.a, [-3.0, 0.0]);
        assert_eq!(elastic.b, wall.velocity);
        let inelastic = impact(&horizontal_contact(), right, wall, 0.0);
        assert_eq!(inelastic.a, [0.0; 2]);
        let fixed = impact(
            &horizontal_contact(),
            Motion {
                inverse_mass: 0.0,
                ..right
            },
            wall,
            1.0,
        );
        assert_eq!(fixed.impulse, 0.0);
        assert_eq!(fixed.a, right.velocity);
    }
}
