use super::*;
use std::f64::consts::TAU;

fn spinning(linear: [f64; 2], angular: f64, mass: Option<f64>) -> BodyMode2d {
    let velocity = Velocity2d { linear, angular };
    mass.map_or(BodyMode2d::Kinematic { velocity }, |mass| {
        BodyMode2d::Dynamic {
            velocity,
            mass: MassProperties2d {
                mass,
                bare_inertia: 1.0,
            },
        }
    })
}

#[test]
fn pivot_detected_by_stationary_enabled_circle_and_transfers_kinematic_impulse() {
    for (sign, offset) in [(1.0, 0.0), (-1.0, 99_990.0)] {
        let mut w = world(60);
        let arm = body(
            &mut w,
            [offset; 2],
            rect(1.8, 0.03),
            spinning([0.0; 2], sign * 72.0, None),
            1.0,
        );
        let heading: f64 = sign * 0.8;
        let at = Vec2::new(heading.cos(), heading.sin()) * 1.25 + Vec2::new(offset, offset);
        let ball = body(&mut w, at.into(), disk(0.09), dynamic(1.0, [0.0; 2]), 1.0);
        assert!(!w.body_ccd_enabled(arm).unwrap());
        w.set_body_ccd(ball, true).unwrap();
        assert_eq!(w.step().unwrap().ccd.impacts, 1);
        let hit = impacts(&w)[0];
        let angle = heading - sign * (0.12_f64 / 1.25).asin();
        near(hit.poses[0].angle, angle, 2e-8);
        near(hit.fraction, angle / (sign * 1.2), 2e-8);
        let normal = Vec2::new(-angle.sin(), angle.cos()) * sign;
        assert!((Vec2::from(hit.manifold.normal) - normal).length() < 2e-8);
        let point_speed = 72.0 * (1.25_f64.powi(2) - 0.12_f64.powi(2)).sqrt();
        near(hit.point_motion()[0].normal_speed, -point_speed, 2e-6);
        near(
            hit.point_motion()[0].solved_impulse.unwrap().normal,
            2.0 * point_speed,
            4e-6,
        );
        let final_ball = w.body(ball).unwrap();
        assert!(
            (Vec2::from(final_ball.velocity.linear) - normal * (2.0 * point_speed)).length() < 4e-6
        );
        let expected = at + normal * (2.0 * point_speed * (1.0 - hit.fraction) / 60.0);
        assert!((Vec2::from(final_ball.pose.position) - expected).length() < 2e-7);
        near(w.body(arm).unwrap().pose.angle, 1.2 * sign, 1e-14);
    }
}

#[test]
fn elastic_dynamic_angular_impact_conserves_momenta_and_energy() {
    let mut w = world(60);
    let arm = body(
        &mut w,
        [0.0; 2],
        rect(1.8, 0.03),
        spinning([0.0; 2], 54.0, Some(2.0)),
        1.0,
    );
    let ball = body(&mut w, [0.9, 0.8], disk(0.09), dynamic(1.3, [0.0; 2]), 1.0);
    w.set_body_ccd(arm, true).unwrap();
    assert_eq!(w.step().unwrap().ccd.impacts, 1);
    let [a, b] = [arm, ball].map(|id| w.body(id).unwrap());
    let [va, vb] = [a.velocity, b.velocity].map(|v| Vec2::from(v.linear));
    let ia = a.inertia;
    let ib = b.inertia;
    assert!((va * 2.0 + vb * 1.3).length() < 1e-11);
    near(
        Vec2::from(a.pose.position).cross(va * 2.0)
            + Vec2::from(b.pose.position).cross(vb * 1.3)
            + ia * a.velocity.angular
            + ib * b.velocity.angular,
        ia * 54.0,
        1e-9,
    );
    near(
        2.0 * va.dot(va)
            + 1.3 * vb.dot(vb)
            + ia * a.velocity.angular.powi(2)
            + ib * b.velocity.angular.powi(2),
        ia * 54.0_f64.powi(2),
        1e-8,
    );
}

#[test]
fn multiple_revolutions_cannot_hide_ordered_intermediate_impacts() {
    let mut w = world(60);
    let turns = 2.0 * TAU;
    let arm = body(
        &mut w,
        [0.0; 2],
        rect(1.8, 0.03),
        spinning([0.0; 2], turns * 60.0, None),
        1.0,
    );
    let balls = [0.55_f64, 1.85].map(|angle| {
        let at = [1.25 * angle.cos(), 1.25 * angle.sin()];
        let id = body(&mut w, at, disk(0.09), dynamic(1.0, [0.0; 2]), 1.0);
        w.set_body_ccd(id, true).unwrap();
        id
    });
    w.step().unwrap();
    assert_eq!(
        impacts(&w).iter().map(|hit| hit.bodies).collect::<Vec<_>>(),
        [[arm, balls[0]], [arm, balls[1]]]
    );
    for (i, (hit, angle)) in impacts(&w).iter().zip([0.55, 1.85]).enumerate() {
        assert_eq!(hit.sequence, i + 1);
        near(
            hit.fraction,
            (angle - (0.12_f64 / 1.25).asin()) / turns,
            1e-8,
        );
    }
    near(
        w.body(arm).unwrap().pose.angle.rem_euclid(TAU).sin(),
        0.0,
        1e-13,
    );
}

#[test]
fn opposing_angular_impacts_at_the_same_time_are_canonical() {
    let mut w = world(60);
    let arm = body(
        &mut w,
        [0.0; 2],
        rect(1.8, 0.03),
        spinning([0.0; 2], 70.0, None),
        1.0,
    );
    let balls = [1.0, -1.0].map(|sign| {
        let id = body(
            &mut w,
            [sign * 0.9, sign * 0.8],
            disk(0.09),
            dynamic(1.0, [0.0; 2]),
            1.0,
        );
        w.set_body_ccd(id, true).unwrap();
        id
    });
    let report = w.step().unwrap();
    assert_eq!((report.ccd.advances, report.ccd.impacts), (1, 2));
    for (hit, ball) in impacts(&w).iter().zip(balls) {
        assert_eq!(hit.bodies, [arm, ball]);
        assert_eq!(hit.fraction.to_bits(), impacts(&w)[0].fraction.to_bits());
    }
}

#[test]
fn a_linear_cut_includes_a_simultaneous_angular_touch_on_another_island() {
    let mut w = world(60);
    let arm = body(
        &mut w,
        [0.0; 2],
        rect(1.8, 0.03),
        spinning([0.0; 2], 72.0, None),
        1.0,
    );
    let angle = 0.8_f64;
    let ball = body(
        &mut w,
        [1.25 * angle.cos(), 1.25 * angle.sin()],
        disk(0.09),
        dynamic(1.0, [0.0; 2]),
        1.0,
    );
    let fraction = (angle - (0.12_f64 / 1.25).asin()) / 1.2;
    let wall = body(&mut w, [0.0, 5.0], rect(0.05, 1.0), BodyMode2d::Static, 1.0);
    let disk = body(
        &mut w,
        [-0.30 - 4.0 * (fraction + 1e-13), 5.0],
        disk(0.25),
        dynamic(1.0, [240.0, 0.0]),
        1.0,
    );
    w.set_body_ccd(ball, true).unwrap();
    w.set_body_ccd(disk, true).unwrap();
    let report = w.step().unwrap();
    assert_eq!((report.ccd.advances, report.ccd.impacts), (1, 2));
    assert_eq!(impacts(&w)[0].bodies, [arm, ball]);
    assert_eq!(impacts(&w)[1].bodies, [wall, disk]);
}

#[test]
fn positive_grazing_clearance_and_indeterminate_tangent_are_distinguished() {
    let make = |margin: f64| {
        let mut w = world(60);
        let arm = body(
            &mut w,
            [0.0; 2],
            rect(1.8, 0.03),
            spinning([0.0; 2], 160.0, None),
            1.0,
        );
        let reach = 1.8_f64.hypot(0.03) + 0.09 + margin;
        let ball = body(
            &mut w,
            [reach * 0.8_f64.cos(), reach * 0.8_f64.sin()],
            disk(0.09),
            dynamic(1.0, [0.0; 2]),
            1.0,
        );
        w.set_body_ccd(ball, true).unwrap();
        (w, [arm, ball])
    };
    let (mut clear, _) = make(1e-4);
    assert_eq!(clear.step().unwrap().ccd.impacts, 0);
    let (mut w, bodies) = make(0.0);
    let before = bodies.map(|id| w.body(id).unwrap());
    for _ in 0..2 {
        assert!(matches!(
            w.step().unwrap_err(),
            PhysicsError::SimulationNumerical("CCD angular impact unresolved")
        ));
        assert_eq!(w.completed_ticks(), 0);
        assert_eq!(w.ccd_impact_batches().count(), 0);
        assert_eq!(before, bodies.map(|id| w.body(id).unwrap()));
    }
}

#[test]
fn impact_generated_spin_reaches_a_second_collider() {
    let mut w = world(60);
    let ball = body(
        &mut w,
        [-2.0, 0.3],
        disk(0.25),
        dynamic(1.0, [240.0, 0.0]),
        0.5,
    );
    let arm = body(
        &mut w,
        [0.0; 2],
        rect(0.4, 0.6),
        dynamic(2.0, [0.0; 2]),
        0.5,
    );
    let peg = body(&mut w, [0.8, 0.60], disk(0.07), BodyMode2d::Static, 0.5);
    w.set_body_ccd(ball, true).unwrap();
    w.step().unwrap();
    let hits = impacts(&w);
    assert_eq!(hits[0].bodies, [ball, arm]);
    assert!(!hits[0].rotational);
    assert!(
        hits.iter()
            .skip(1)
            .any(|hit| hit.rotational && hit.bodies == [arm, peg])
    );
}
