fn block_step(group: &Group, rows: &mut [Row], [a, b]: [&mut Body; 2]) -> bool {
    let Some(matrix) = group.block else {
        if experiment_settings::TRACE {
            experiment_trace::fallback(0);
        }
        return false;
    };
    let old = [rows[0].impulse.normal, rows[1].impulse.normal];
    let measured = [
        relative([a, b], rows[0].arms).dot(group.normal) - rows[0].target,
        relative([a, b], rows[1].arms).dot(group.normal) - rows[1].target,
    ];
    let Some(solution) = matrix.solve(measured, old) else {
        if experiment_settings::TRACE {
            experiment_trace::fallback(1);
        }
        return false;
    };
    if experiment_settings::TRACE {
        experiment_trace::block(solution);
    }
    for i in 0..2 {
        let row = &mut rows[i];
        let next = solution.impulses[i];
        apply_stage(
            [a, b],
            group.inverse,
            row.arms,
            group.normal * (next - old[i]),
            0,
        );
        row.impulse.normal = next;
    }
    true
}

#[cfg(test)]
#[test]
fn forced_reject_dispatches_the_same_normal_then_tangent_scalar_fallback() {
    use super::experiment_fixtures::Fixture;
    let mut worlds = [
        Fixture::new("perf_two", 60, 0.0, 8),
        Fixture::new("perf_two", 60, 0.0, 8),
    ];
    for fixture in &mut worlds {
        fixture.world.step().unwrap();
        let c = &mut fixture.world.simulation.constraints;
        assert!(
            c.groups
                .iter()
                .all(|group| group.len == 2 && group.block.is_some())
        );
        for group in &mut c.groups {
            // Inject rejection in this test so the actual sweep exercises
            // fallback even when the prepared floor rows are well conditioned.
            group.block = None;
        }
    }
    let [a, b] = &mut worlds;
    a.world
        .simulation
        .constraints
        .sweep(&mut a.world.bodies)
        .unwrap();
    // The boxes are independent with a shared static floor, so taking both
    // component passes over all groups is equivalent to grouping them per box.
    for normal in [true, false] {
        b.world
            .simulation
            .constraints
            .bench_component(&mut b.world.bodies, normal)
            .unwrap();
    }
    for (a, b) in a.world.bodies.iter().zip(b.world.bodies.iter()) {
        assert_eq!(a.1.velocity, b.1.velocity);
    }
    let rows_a = &a.world.simulation.constraints.rows;
    let rows_b = &b.world.simulation.constraints.rows;
    assert_eq!(rows_a.len(), rows_b.len());
    assert!(
        rows_a
            .iter()
            .zip(rows_b)
            .all(|(a, b)| a.impulse == b.impulse)
    );
}
