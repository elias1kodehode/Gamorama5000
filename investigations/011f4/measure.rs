use std::cell::Cell;

use crate::physics::{ContactKind, PhysicsWorld2d};

thread_local! {
    static CONTACTS: Cell<Metrics> = Cell::new(Metrics::default());
}

#[derive(Clone, Copy, Default)]
pub(super) struct Metrics {
    pub depth_max: f64,
    pub depth_sum_sq: f64,
    pub points: usize,
    pub suppressed: u64,
    pub last_suppression: [f64; 3],
}

pub(super) fn reset() {
    CONTACTS.set(Metrics::default());
}

pub(super) fn finish() -> Metrics {
    CONTACTS.get()
}

pub(super) fn prepared(world: &PhysicsWorld2d) {
    let mut m = CONTACTS.get();
    for manifold in world
        .detection
        .contacts()
        .iter()
        .filter(|m| m.kind == ContactKind::Physical)
    {
        for point in manifold.points() {
            let depth = -point.separation;
            m.depth_max = m.depth_max.max(depth);
            m.depth_sum_sq += depth * depth;
            m.points += 1;
        }
    }
    CONTACTS.set(m);
}

pub(super) fn suppressed(closing: f64, gravity_closing: f64, original_target: f64) {
    let mut m = CONTACTS.get();
    m.suppressed += 1;
    m.last_suppression = [closing, gravity_closing, original_target];
    CONTACTS.set(m);
}
