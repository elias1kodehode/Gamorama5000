fn normal_step(group: &Group, row: &mut Row, bodies: [&mut Body; 2]) -> Result<(), PhysicsError> {
    let [a, b] = bodies;
    let n = group.normal;
    let vn = relative([a, b], row.arms).dot(n);
    let accumulated = row.impulse.normal + (row.target - vn) * row.effective[0];
    if !accumulated.is_finite() {
        return Err(PhysicsError::SimulationNumerical("normal impulse"));
    }
    let normal = accumulated.max(0.0);
    apply_stage(
        [a, b],
        group.inverse,
        row.arms,
        n * (normal - row.impulse.normal),
        0,
    );
    row.impulse.normal = normal;
    Ok(())
}

fn tangent_step(group: &Group, row: &mut Row, bodies: [&mut Body; 2]) -> Result<(), PhysicsError> {
    let [a, b] = bodies;
    let t = group.normal.perp();
    let vt = relative([a, b], row.arms).dot(t);
    let accumulated = row.impulse.tangent - vt * row.effective[1];
    let bound = group.friction * row.impulse.normal;
    if !accumulated.is_finite() || !bound.is_finite() {
        return Err(PhysicsError::SimulationNumerical("tangent impulse"));
    }
    let tangent = accumulated.clamp(-bound, bound);
    apply_stage(
        [a, b],
        group.inverse,
        row.arms,
        t * (tangent - row.impulse.tangent),
        1,
    );
    row.impulse.tangent = tangent;
    Ok(())
}

pub(super) fn apply_stage(
    [a, b]: [&mut Body; 2],
    inverse: [Inverse; 2],
    arms: [Vec2; 2],
    impulse: Vec2,
    stage: usize,
) {
    if experiment_settings::TRACE {
        let before = experiment_trace::kinetic(a) + experiment_trace::kinetic(b);
        let external = experiment_trace::kinematic_work([a, b], arms, impulse);
        apply([a, b], inverse, arms, impulse);
        let after = experiment_trace::kinetic(a) + experiment_trace::kinetic(b);
        experiment_trace::impulse(stage, after - before, external);
    } else {
        apply([a, b], inverse, arms, impulse);
    }
}
