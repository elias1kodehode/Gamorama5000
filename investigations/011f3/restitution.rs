// Inserted in Cache only for B and D. The current rows were prepared from
// post-force velocities. Ignore gravity's kick only for a marginal candidate
// with a distinct, still-valid support feature. If eligible, retain the
// existing target magnitude and material mixing.
pub fn classify_support(&self, constraints: &mut Constraints, gravity: Vec2, dt: f64) {
    for group in &constraints.groups {
        if group.len != 2 {
            continue;
        }
        let [a, b] = group
            .inverse
            .map(|inverse| if inverse.mass > 0.0 { 1.0 } else { 0.0 });
        let gravity_closing = -((gravity.dot(group.normal) * (b - a)) * dt);
        if gravity_closing <= 0.0 {
            continue;
        }
        let rows = &mut constraints.rows[group.first..group.first + 2];
        for index in 0..2 {
            if rows[index].target == 0.0 || rows[index].closing - gravity_closing > 1.0 {
                continue;
            }
            let support = &rows[1 - index];
            if support.target > 0.0 {
                continue;
            }
            let key = Key {
                ids: group.ids,
                features: support.features,
            };
            let Ok(prior) = self.previous.binary_search_by_key(&key, |entry| entry.key) else {
                continue;
            };
            let prior = &self.previous[prior];
            if prior.support
                && prior.impulse.normal > 0.0
                && prior.stamps == group.stamps
                && continuous(prior.anchors, prior.normal, support.anchors, group.normal)
            {
                rows[index].target = 0.0;
                if super::experiment_settings::TRACE {
                    super::experiment_trace::suppressed();
                }
            }
        }
    }
}
