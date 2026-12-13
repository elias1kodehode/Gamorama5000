use super::*;
use physics::{BodyKind, RestitutionCombine2d as Mix, ccd::CcdAdvancement2d as Advance};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Property {
    X,
    Y,
    Width,
    Height,
    Mass,
    Friction,
    Bounce,
    Vx,
    Vy,
    Spin,
    GravityX,
    GravityY,
    Frequency,
    VelocityPasses,
    PositionPasses,
    Advances,
    Travel,
    Workers,
}
use Property::*;
pub(super) const OBJECT: [(Property, &str); 10] = [
    (X, "X (m)"),
    (Y, "Y (m)"),
    (Width, "Width / radius (m)"),
    (Height, "Height (m)"),
    (Mass, "Mass (kg)"),
    (Friction, "Friction"),
    (Bounce, "Restitution"),
    (Vx, "Start X (m/s)"),
    (Vy, "Start Y (m/s)"),
    (Spin, "Start spin (rad/s)"),
];
pub(super) const WORLD: [(Property, &str); 8] = [
    (GravityX, "Gravity X (m/s2)"),
    (GravityY, "Gravity Y (m/s2)"),
    (Frequency, "Physics Hz"),
    (VelocityPasses, "Velocity passes"),
    (PositionPasses, "Position passes"),
    (Advances, "CCD advances"),
    (Travel, "CCD travel (m)"),
    (Workers, "Workers"),
];

impl Property {
    fn world(self) -> bool {
        self >= GravityX
    }
    pub fn disabled(self, s: &Scene) -> bool {
        !s.editing()
            || (!self.world()
                && (s.selection.is_empty()
                    || match self {
                        Mass => s.draft.kind != BodyKind::Dynamic,
                        Vx | Vy | Spin => s.draft.kind == BodyKind::Static,
                        Height => s.draft.circle,
                        _ => false,
                    }))
    }
    fn value(self, s: &Scene) -> f64 {
        let o = &s.draft;
        let d = &s.doc;
        match self {
            X => o.pose.position[0],
            Y => o.pose.position[1],
            Width => {
                if o.circle {
                    o.half[0]
                } else {
                    o.half[0] * 2.
                }
            }
            Height => o.half[1] * 2.,
            Mass => o.mass,
            Friction => o.material.friction,
            Bounce => o.material.restitution,
            Vx => o.velocity.linear[0],
            Vy => o.velocity.linear[1],
            Spin => o.velocity.angular,
            GravityX => d.step.gravity[0],
            GravityY => d.step.gravity[1],
            Frequency => d.step.frequency_hz as f64,
            VelocityPasses => d.step.velocity_iterations as f64,
            PositionPasses => d.step.position_iterations as f64,
            Advances => d.ccd.max_advances as f64,
            Travel => d.ccd.minimum_travel,
            Workers => d.workers as f64,
        }
    }
    fn set(self, s: &mut Scene, b: &TextBuffer) -> Result<(), &'static str> {
        if self.disabled(s) {
            return Err("Property unavailable");
        }
        let pending = s.has_draft();
        let o = &mut s.draft;
        let mut d = s.doc.clone();
        match self {
            X | Y => o.pose.position[usize::from(self == Y)] = b.number(-100000.0..=100000.)?,
            Width => {
                o.half[0] = if o.circle {
                    b.number(0.005..=100.)?
                } else {
                    b.number(0.01..=200.)? / 2.
                };
                if o.circle {
                    o.half[1] = o.half[0];
                }
            }
            Height => o.half[1] = b.number(0.01..=200.)? / 2.,
            Mass => o.mass = b.number(0.01..=10000.)?,
            Friction => o.material.friction = b.number(0.0..=4.)?,
            Bounce => o.material.restitution = b.number(0.0..=1.)?,
            Vx | Vy => o.velocity.linear[usize::from(self == Vy)] = b.number(-10000.0..=10000.)?,
            Spin => o.velocity.angular = b.number(-10000.0..=10000.)?,
            GravityX | GravityY => {
                d.step.gravity[usize::from(self == GravityY)] = b.number(-10000.0..=10000.)?
            }
            Frequency => d.step.frequency_hz = b.integer(30..=240)? as u32,
            VelocityPasses => d.step.velocity_iterations = b.integer(1..=16)? as usize,
            PositionPasses => d.step.position_iterations = b.integer(0..=3)? as usize,
            Advances => d.ccd.max_advances = b.integer(1..=32)? as u8,
            Travel => d.ccd.minimum_travel = b.number(0.0..=1000.)?,
            Workers => d.workers = b.integer(1..=24)? as usize,
        }
        if self.world() {
            s.change_world(d);
        } else {
            s.invalidate();
            if pending {
                s.status = "Object draft updated - Apply to commit together".into();
            } else {
                s.apply();
            }
        }
        Ok(())
    }
}
impl Scene {
    fn change_world(&mut self, d: scene::Document) {
        if self.has_draft() {
            self.status = "Apply or cancel the object draft first".into();
        } else if self.commit(d, self.selected) {
            self.status = "World settings applied".into();
        }
    }
}
impl Studio {
    pub(super) fn tab(&mut self, index: usize) {
        self.tabs.select(&mut self.ui, self.ids[&Tab(index)]);
        self.ui.scroll_by(self.inspector, [0., -100000.]);
        self.layout_ui();
    }
    pub(super) fn configure(&mut self, id: Control) {
        let s = &mut self.scene;
        if !s.editing() {
            return;
        }
        let mut d = s.doc.clone();
        match id {
            Kind => {
                let o = &mut s.draft;
                o.kind = match o.kind {
                    BodyKind::Static => BodyKind::Dynamic,
                    BodyKind::Dynamic => BodyKind::Kinematic,
                    BodyKind::Kinematic => BodyKind::Static,
                };
                if o.kind != BodyKind::Dynamic {
                    o.mass = 1.;
                    o.ccd = false;
                }
                if o.kind == BodyKind::Static {
                    o.velocity = Default::default();
                }
                s.invalidate();
                s.status = "Body draft - Apply to commit".into();
                return;
            }
            Ccd => {
                s.draft.ccd = !s.draft.ccd;
                s.invalidate();
                s.status = "CCD draft - Apply to commit".into();
                return;
            }
            Combine => {
                d.combine = match d.combine {
                    Mix::Maximum => Mix::Minimum,
                    Mix::Minimum => Mix::Average,
                    Mix::Average => Mix::Multiply,
                    _ => Mix::Maximum,
                }
            }
            Budget => {
                d.ccd.advancement = if d.ccd.advancement == Advance::Global {
                    Advance::CausalGroups
                } else {
                    Advance::Global
                }
            }
            Detailed => d.detailed = !d.detailed,
            Parallel => d.execution.angular_geometry = !d.execution.angular_geometry,
            Islands => d.execution.velocity_islands = !d.execution.velocity_islands,
            Warm => d.step.warm_start = !d.step.warm_start,
            _ => return,
        }
        s.change_world(d);
    }
    pub(super) fn number_input(&mut self, e: &InputEvent, window: &mut WindowControl<'_>) -> bool {
        let Some((&prop, buf)) = self
            .numbers
            .iter_mut()
            .find(|(p, _)| self.ui.focus() == Some(self.ids[&Number(**p)]))
        else {
            return false;
        };
        if let InputEvent::Key {
            key: key @ (Key::Enter | Key::Escape),
            transition: KeyTransition::Pressed,
            ..
        } = e
        {
            if *key == Key::Enter {
                if let Err(reason) = prop.set(&mut self.scene, buf) {
                    self.scene.status = format!("{prop:?}: {reason}");
                    return true;
                }
            } else {
                self.scene.status = "Number cancelled".into();
            }
            buf.reset(&prop.value(&self.scene).to_string());
            self.log("number");
            return true;
        }
        match buf.handle(e, window) {
            Ok(x) => x,
            Err(err) => {
                self.scene.status = err.to_string();
                true
            }
        }
    }
    pub(super) fn refresh_numbers(&mut self) {
        for (&prop, b) in &mut self.numbers {
            if self.ui.focus() != Some(self.ids[&Number(prop)]) {
                let v = prop.value(&self.scene);
                let mut text = v.to_string();
                if text.len() > 40 {
                    text = format!("{v:e}");
                }
                if b.text() != text {
                    b.reset(&text);
                }
            }
        }
    }
    pub(super) fn diagnostics(&self) -> String {
        let s = &self.scene;
        let r = &s.stats;
        let mut text = format!(
            "{:?}   {} bodies / {} colliders\n{} Hz    tick {}   rejected {}\nLast step {} us   callback {:.1} ms\nContacts {}    CCD hits {} (run)\nSensor transitions {} (run)\nGeometry {}  islands {}  x{}\n",
            s.mode,
            s.doc.objects.len(),
            s.doc.objects.len(),
            s.doc.step.frequency_hz,
            s.active().world.completed_ticks(),
            r.rejected,
            r.micros,
            self.callback_ms,
            r.last.detected.physical_manifolds,
            r.impacts,
            r.sensor_events,
            s.doc.execution.angular_geometry,
            s.doc.execution.velocity_islands,
            s.doc.workers
        );
        if let Some(o) = s.doc.objects.get(&s.selected) {
            let b = s.state(s.selected);
            text += &format!(
                "\n{:.24}  {:?}\nPosition {:.3}, {:.3} m\nAngle {:.2} deg   I {:.4} kg m2\nVelocity {:.2}, {:.2} m/s\nSpin {:.2} rad/s   CCD {}\nFriction {}   bounce {}\nSensor {}   {}\n",
                o.name,
                b.kind,
                b.pose.position[0],
                b.pose.position[1],
                b.pose.angle.to_degrees(),
                b.inertia,
                b.velocity.linear[0],
                b.velocity.linear[1],
                b.velocity.angular,
                o.ccd,
                o.material.friction,
                o.material.restitution,
                o.sensor,
                r.recent.get(&s.selected).map_or("No event", String::as_str)
            );
        }
        text
    }
    pub(super) fn draw_diagnostics(&self, d: &mut DrawLayer2d<'_>) {
        let s = &self.scene;
        let cam = self.projection();
        let clip = cam.clip;
        let [
            centers,
            velocity,
            outlines,
            contacts,
            impulses,
            impacts,
            islands,
        ] = self.overlays;
        let world = &s.active().world;
        if impacts {
            for batch in world.ccd_impact_batches() {
                for hit in batch.impacts {
                    for point in hit.manifold.points() {
                        let [x, y] = cam.project(point.witness_a);
                        for dy in [-5., 5.] {
                            line(d, clip, [x - 5., y - dy], [x + 5., y + dy], 2., gold());
                        }
                    }
                }
            }
        }
        if islands
            && s.doc.execution.velocity_islands
            && let Some(executor) = &s.executor
        {
            for edge in executor.inspected_contacts() {
                if edge.dynamic == [true, true] {
                    let [a, b] = edge
                        .bodies
                        .map(|id| cam.project(world.body(id).unwrap().pose.position));
                    line(d, clip, a, b, 2., gold());
                }
            }
        }
        if centers || velocity || outlines {
            for (&id, o) in &s.doc.objects {
                let b = s.state(id);
                let p = cam.project(b.pose.position);
                if centers {
                    for axis in 0..2 {
                        let mut a = p;
                        let mut z = p;
                        a[axis] -= 5.;
                        z[axis] += 5.;
                        line(d, clip, a, z, 2., slate());
                    }
                }
                if velocity {
                    let end = cam.project(std::array::from_fn(|i| {
                        b.pose.position[i] + 0.2 * b.velocity.linear[i]
                    }));
                    line(d, clip, p, end, 2., paper());
                    disc(d, clip, end, 2.5, gold());
                }
                if outlines {
                    if o.circle {
                        let at = |i: usize| {
                            let (y, x) = (i as f64 * std::f64::consts::TAU / 32.).sin_cos();
                            cam.project([
                                b.pose.position[0] + o.half[0] * x,
                                b.pose.position[1] + o.half[0] * y,
                            ])
                        };
                        for i in 0..32 {
                            line(d, clip, at(i), at(i + 1), 1.5, paper());
                        }
                    } else {
                        geom(d, cam, b.pose, o.half, paper(), false);
                    }
                }
            }
        }
        if contacts || impulses {
            for batch in s.active().world.detailed_contact_batches() {
                for contact in batch.contacts {
                    let m = &contact.manifold;
                    for (point, motion) in m.points().iter().zip(contact.point_motion()) {
                        let p = point.witness_a;
                        let start = cam.project(p);
                        let end = |len: f64| {
                            cam.project(std::array::from_fn(|i| p[i] + len * m.normal[i]))
                        };
                        if contacts {
                            disc(d, clip, start, 3., gold());
                            line(d, clip, start, end(0.35), 2., paper());
                        }
                        if impulses && let Some(j) = motion.solved_impulse {
                            line(d, clip, start, end(j.normal), 3., gold());
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_drive_real_bodies_and_world_settings() {
        let mut s = Scene::new();
        s.select(5);
        let mut input = TextBuffer::new(false, 40);
        for (p, v) in [
            (Mass, "2.75"),
            (Width, "0.137"),
            (Spin, "1.2"),
            (GravityY, "-4.5"),
            (Frequency, "120"),
        ] {
            input.reset(v);
            p.set(&mut s, &input).unwrap();
        }
        assert_eq!(s.history(), 5);
        let body = s.state(5);
        assert_eq!(body.mass.unwrap().mass, 2.75);
        assert_eq!(body.velocity.angular, 1.2);
        assert_eq!(
            s.active()
                .world
                .collider(body.collider.unwrap())
                .unwrap()
                .desc
                .shape,
            physics::Shape2d::Circle { radius: 0.137 }
        );
        for (p, v) in [
            (Mass, "0"),
            (Height, "1"),
            (Spin, "NaN"),
            (Frequency, "120.5"),
            (Workers, "25"),
            (Advances, "33"),
        ] {
            input.reset(v);
            assert!(p.set(&mut s, &input).is_err());
        }
        assert_eq!(s.history(), 5);
        s.play();
        assert_eq!(s.active().world.step_config().frequency_hz, 120);
        s.tick().unwrap();
        assert!((s.state(5).velocity.linear[1] + 4.5 / 120_f64).abs() < 1e-12);
        assert!(Spin.set(&mut s, &input).is_err());
        s.stop();
        assert_eq!(s.state(5), body);
    }
}
