use super::ToolMode;
use gamorama5000_engine::physics::prediction::*;
use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d};
use gamorama5000_engine::physics::*;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

pub const LAUNCH: [f64; 2] = [-1.7, 3.0];
pub const HORIZON: u16 = 600;
pub const WALLS: [([f64; 2], [f64; 2]); 3] = [
    ([0., -3.1], [5., 0.1]),
    ([-5., 0.], [0.1, 3.2]),
    ([5., 0.], [0.1, 3.2]),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Peg {
    pub name: String,
    pub pose: Pose2d,
    pub half: [f64; 2],
    pub material: Material2d,
    pub sensor: bool,
}

#[derive(Clone)]
struct Edit {
    index: usize,
    before: Option<Peg>,
    after: Option<Peg>,
}

struct Manipulation {
    object: usize,
    scene_revision: u64,
    kind: ToolMode,
    committed: Peg,
    previous_draft: Peg,
}

pub struct Scene {
    manipulation: Option<Manipulation>,
    prediction_error: Option<String>,
    pub world: PhysicsWorld2d,
    pub marble: BodyId,
    handles: BTreeMap<usize, (BodyId, ColliderId)>,
    next_id: usize,
    initial: BTreeMap<usize, Peg>,
    pub pegs: BTreeMap<usize, Peg>,
    pub selected: usize,
    pub draft: Peg,
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    pub revision: u64,
    draft_revision: u64,
    pub applies: u64,
    pub undos: u64,
    launch: Arc<PhysicsWorldSnapshot2d>,
    pool: PredictionExecutor2d,
    pending: Option<PredictionTicket2d>,
    requested: Option<PredictionRequest2d>,
    pub path: Vec<Pose2d>,
    pub status: String,
}

fn add(
    world: &mut PhysicsWorld2d,
    pose: Pose2d,
    shape: Shape2d,
    mode: BodyMode2d,
) -> (BodyId, ColliderId) {
    let body = world.create_body(BodyDesc2d { pose, mode }).unwrap();
    let collider = world
        .attach_collider(body, ColliderDesc2d::new(shape))
        .unwrap();
    (body, collider)
}

fn changes(
    body: BodyId,
    collider: ColliderId,
    peg: &Peg,
    world: &PhysicsWorld2d,
) -> [PhysicsEdit2d; 2] {
    let mut bp = BodyPatch2d::default();
    bp.pose = Some(peg.pose);
    let mut cp = ColliderPatch2d::default();
    let mut desc = world.collider(collider).expect("scene owns collider").desc;
    desc.shape = Shape2d::Box {
        half_extents: peg.half,
    };
    desc.material = peg.material;
    desc.sensor = peg.sensor;
    cp.desc = Some(desc);
    [
        PhysicsEdit2d::Body(body, bp),
        PhysicsEdit2d::Collider(collider, cp),
    ]
}

fn make_peg(world: &mut PhysicsWorld2d, p: &Peg) -> Result<(BodyId, ColliderId), PhysicsError> {
    let body = world.create_body(BodyDesc2d {
        pose: p.pose,
        mode: BodyMode2d::Static,
    })?;
    let mut desc = ColliderDesc2d::new(Shape2d::Box {
        half_extents: p.half,
    });
    desc.material = p.material;
    desc.sensor = p.sensor;
    let collider = world.attach_collider(body, desc);
    match collider {
        Ok(id) => Ok((body, id)),
        Err(e) => {
            world.destroy_body(body)?;
            Err(e)
        }
    }
}
impl Scene {
    pub fn pick(&mut self, position: [f64; 2]) -> Option<usize> {
        use gamorama5000_engine::physics::query::{QueryFilter, SpatialQuery};
        let hits = self
            .world
            .query(SpatialQuery::Point(position), QueryFilter::default())
            .ok()?;
        hits.hits.iter().find_map(|hit| {
            self.handles
                .iter()
                .find_map(|(&id, (b, _))| (*b == hit.body).then_some(id))
        })
    }
    pub fn actual(&self) -> Pose2d {
        self.world
            .body(self.handles[&self.selected].0)
            .unwrap()
            .pose
    }
    pub fn new() -> Self {
        let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
            frequency_hz: 240,
            ..Default::default()
        })
        .unwrap();
        let pegs = [
            ("Upper ramp", [-1.45, 0.9], -24_f64),
            ("Lower ramp", [0.65, -0.9], 18.),
        ]
        .map(|(name, position, deg)| Peg {
            name: name.into(),
            pose: Pose2d {
                position,
                angle: deg.to_radians(),
            },
            half: [1.25, 0.105],
            material: Material2d::default(),
            sensor: false,
        });
        let make_pegs = |world: &mut PhysicsWorld2d| {
            pegs.each_ref().map(|p| {
                add(
                    world,
                    p.pose,
                    Shape2d::Box {
                        half_extents: p.half,
                    },
                    BodyMode2d::Static,
                )
            })
        };
        for (position, half_extents) in WALLS {
            add(
                &mut world,
                Pose2d {
                    position,
                    angle: 0.,
                },
                Shape2d::Box { half_extents },
                BodyMode2d::Static,
            );
        }
        let (marble, _) = add(
            &mut world,
            Pose2d {
                position: LAUNCH,
                angle: 0.,
            },
            Shape2d::Circle { radius: 0.13 },
            BodyMode2d::Dynamic {
                velocity: Velocity2d::default(),
                mass: MassProperties2d {
                    mass: 1.,
                    bare_inertia: 0.01,
                },
            },
        );
        let launch = Arc::new(world.capture_snapshot().unwrap());
        let handles = make_pegs(&mut world).into_iter().enumerate().collect();
        let pegs: BTreeMap<_, _> = pegs.into_iter().enumerate().collect();
        Self {
            manipulation: None,
            prediction_error: None,
            launch,
            world,
            marble,
            handles,
            next_id: 2,
            draft: pegs[&0].clone(),
            initial: pegs.clone(),
            pegs,
            selected: 0,
            undo: VecDeque::new(),
            redo: vec![],
            revision: 0,
            draft_revision: 0,
            applies: 0,
            undos: 0,
            pool: PredictionExecutor2d::new(2, 2).unwrap(),
            pending: None,
            requested: None,
            path: vec![],
            status: "Ready".into(),
        }
    }
    pub fn history(&self) -> usize {
        self.undo.len()
    }
    pub fn dirty(&self) -> bool {
        self.draft != self.pegs[&self.selected] || self.pegs != self.initial
    }
    pub fn invalidate(&mut self) {
        self.draft_revision += 1;
        self.path.clear();
        self.prediction_error = None;
        if let Some(t) = self.pending.take() {
            t.cancel();
        }
    }
    pub fn select(&mut self, i: usize) {
        self.cancel_manipulation();
        self.selected = i;
        self.draft = self.pegs[&i].clone();
        self.invalidate();
    }
    pub fn begin_manipulation(&mut self, kind: ToolMode) {
        self.cancel_manipulation();
        let committed = self.pegs[&self.selected].clone();
        let previous_draft = self.draft.clone();
        if self.draft.pose != committed.pose || self.draft.half != committed.half {
            self.draft.pose = committed.pose;
            self.draft.half = committed.half;
            self.invalidate();
        }
        self.manipulation = Some(Manipulation {
            object: self.selected,
            scene_revision: self.revision,
            kind,
            committed,
            previous_draft,
        });
        self.status = format!("Manipulating {}", self.draft.name);
    }

    pub fn original_geometry(&self) -> Option<&Peg> {
        self.manipulation.as_ref().map(|session| &session.committed)
    }

    pub fn preview(&mut self, pose: Pose2d, half: [f64; 2]) {
        let Some(session) = &self.manipulation else {
            return;
        };
        if self.draft.pose == pose && self.draft.half == half {
            return;
        }
        let (body, collider) = self.handles[&session.object];
        let filter = self.world.collider(collider).unwrap().desc.filter;
        self.draft.pose = pose;
        self.draft.half = half;
        let result = self.world.query_geometry(
            GeometryQuery2d::Overlap {
                pose,
                shape: Shape2d::Box { half_extents: half },
            },
            GeometryFilter2d {
                exclude_body: Some(body),
                include_sensors: false,
                categories: filter.mask,
                accepted_categories: Some(filter.category),
                ..Default::default()
            },
        );
        self.status = match result {
            Ok(result) if result.hits.is_empty() || session.committed.sensor => {
                "Preview: clear".into()
            }
            Ok(result) => {
                let first = result.hits[0].body;
                let obstacle = self
                    .handles
                    .iter()
                    .find_map(|(id, (body, _))| {
                        (*body == first).then(|| self.pegs[id].name.as_str())
                    })
                    .unwrap_or(if first == self.marble {
                        "marble"
                    } else {
                        "scene boundary"
                    });
                format!("Preview: contact with {obstacle}")
            }
            Err(error) => format!("Invalid preview: {error}"),
        };
        self.invalidate();
    }

    pub fn cancel_manipulation(&mut self) -> bool {
        let Some(session) = self.manipulation.take() else {
            return false;
        };
        self.restore_draft(session.previous_draft);
        self.status = "Manipulation cancelled".into();
        true
    }

    fn restore_draft(&mut self, mut previous: Peg) {
        let committed = &self.pegs[&self.selected];
        previous.pose = committed.pose;
        previous.half = committed.half;
        if self.draft != previous {
            self.draft = previous;
            self.invalidate();
        }
    }

    /// Consume the session before attempting any authoritative edit.
    pub fn finish_manipulation(&mut self) -> Option<&'static str> {
        let session = self.manipulation.take()?;
        if session.scene_revision != self.revision || session.object != self.selected {
            self.select(self.selected);
            self.status = "Manipulation cancelled: scene changed".into();
            return Some("cancel-gesture");
        }
        let mut proposal = session.committed;
        proposal.pose = self.draft.pose;
        proposal.half = self.draft.half;
        let original = &self.pegs[&session.object];
        let outcome = if &proposal == original {
            self.status = format!("Selected {}", original.name);
            "unchanged-gesture"
        } else if self.record(session.object, Some(proposal)) {
            self.status = match session.kind {
                ToolMode::Rotate => format!(
                    "Rotation applied: {:.1} deg",
                    self.actual().angle.to_degrees()
                ),
                ToolMode::Translate => "Position applied".into(),
                ToolMode::Resize => "Resize applied".into(),
            };
            "commit-gesture"
        } else {
            "reject-gesture"
        };
        self.restore_draft(session.previous_draft);
        Some(outcome)
    }

    pub fn prediction_status(&self) -> &str {
        if let Some(error) = &self.prediction_error {
            error
        } else if self.path.is_empty() {
            "Prediction calculating"
        } else if self.draft != self.pegs[&self.selected] {
            "Draft prediction"
        } else {
            "Committed prediction"
        }
    }
    fn update(&mut self, i: usize, p: &Peg) -> bool {
        let (b, c) = self.handles[&i];
        let edits = changes(b, c, p, &self.world);
        if let Err(e) = self.world.apply_edits(
            &edits,
            ClearancePolicy2d::Require {
                allow_touching: true,
                include_sensors: false,
                respect_filters: true,
            },
        ) {
            self.status = if let PhysicsEditError2d::Blocked { blocker, .. } = e {
                let obstacle = self
                    .handles
                    .iter()
                    .find_map(|(id, (_, collider))| {
                        (*collider == blocker).then(|| self.pegs[id].name.as_str())
                    })
                    .unwrap_or_else(|| {
                        if self
                            .world
                            .collider(blocker)
                            .is_ok_and(|state| state.body == self.marble)
                        {
                            "marble"
                        } else {
                            "scene boundary"
                        }
                    });
                format!("Edit rejected: overlaps {obstacle}")
            } else {
                format!("Edit rejected: {e}")
            };
            return false;
        }
        self.pegs.insert(i, p.clone());
        self.revision += 1;
        self.select(i);
        true
    }
    fn commit(&mut self, i: usize, value: Option<&Peg>) -> bool {
        match (self.handles.get(&i).copied(), value) {
            (Some(_), Some(p)) => return self.update(i, p),
            (Some((body, _)), None) if self.pegs.len() > 1 => {
                if let Err(e) = self.world.destroy_body(body) {
                    self.status = e.to_string();
                    return false;
                }
                self.handles.remove(&i);
                self.pegs.remove(&i);
            }
            (None, Some(p)) => {
                use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d};
                let shape = Shape2d::Box {
                    half_extents: p.half,
                };
                match self.world.query_geometry(
                    GeometryQuery2d::Overlap {
                        pose: p.pose,
                        shape,
                    },
                    GeometryFilter2d::default(),
                ) {
                    Ok(r) if r.hits.is_empty() => {}
                    Ok(_) => {
                        self.status = "Placement blocked".into();
                        return false;
                    }
                    Err(e) => {
                        self.status = e.to_string();
                        return false;
                    }
                }
                match make_peg(&mut self.world, p) {
                    Ok(pair) => {
                        self.handles.insert(i, pair);
                        self.pegs.insert(i, p.clone());
                    }
                    Err(e) => {
                        self.status = e.to_string();
                        return false;
                    }
                }
            }
            _ => {
                self.status = "Keep at least one peg".into();
                return false;
            }
        }
        self.revision += 1;
        self.select(if value.is_some() {
            i
        } else {
            *self.pegs.keys().next().unwrap()
        });
        true
    }
    fn record(&mut self, index: usize, after: Option<Peg>) -> bool {
        let before = self.pegs.get(&index).cloned();
        if before == after {
            return false;
        }
        if self.commit(index, after.as_ref()) {
            if self.undo.len() == 128 {
                self.undo.pop_front();
            }
            self.undo.push_back(Edit {
                index,
                before,
                after,
            });
            self.redo.clear();
            self.applies += 1;
            self.status = "Applied".into();
            return true;
        }
        false
    }
    pub fn apply(&mut self) {
        self.cancel_manipulation();
        self.record(self.selected, Some(self.draft.clone()));
    }
    pub fn create(&mut self) {
        self.cancel_manipulation();
        if self.pegs.len() >= 32 {
            self.status = "Scene limit of 32 pegs".into();
            return;
        }
        let id = self.next_id;
        let n = (id - 2) % 16;
        let p = Peg {
            name: format!("Peg {}", id + 1),
            pose: Pose2d {
                position: [-3.6 + (n % 4) as f64 * 2.35, 2.2 - (n / 4) as f64 * 1.25],
                angle: 0.,
            },
            half: [0.6, 0.1],
            material: Material2d::default(),
            sensor: false,
        };
        self.record(id, Some(p));
        if self.pegs.contains_key(&id) {
            self.next_id += 1;
        }
    }
    pub fn remove(&mut self) {
        self.cancel_manipulation();
        self.record(self.selected, None);
    }
    pub fn page(&self) -> [Option<usize>; 2] {
        let pos = self.pegs.keys().position(|k| *k == self.selected).unwrap();
        let mut keys = self.pegs.keys().skip(pos / 2 * 2).copied();
        [keys.next(), keys.next()]
    }
    pub fn next_page(&mut self) {
        let pos = self.pegs.keys().position(|k| *k == self.selected).unwrap();
        let n = (pos / 2 * 2 + 2) % self.pegs.len();
        self.select(*self.pegs.keys().nth(n).unwrap());
    }
    pub fn undo(&mut self) {
        self.cancel_manipulation();
        if let Some(e) = self.undo.back().cloned()
            && self.commit(e.index, e.before.as_ref())
        {
            self.undo.pop_back();
            self.redo.push(e);
            self.undos += 1;
            self.status = "Undone".into();
        }
    }
    pub fn redo(&mut self) {
        self.cancel_manipulation();
        if let Some(e) = self.redo.last().cloned()
            && self.commit(e.index, e.after.as_ref())
        {
            self.redo.pop();
            self.undo.push_back(e);
            self.status = "Redone".into();
        }
    }
    pub fn reset_ball(&mut self) {
        self.cancel_manipulation();
        let mut p = BodyPatch2d::default();
        p.pose = Some(Pose2d {
            position: LAUNCH,
            angle: 0.,
        });
        p.velocity = Some(Velocity2d::default());
        self.invalidate();
        if let Err(e) = self.world.apply_edits(
            &[PhysicsEdit2d::Body(self.marble, p)],
            ClearancePolicy2d::Ignore,
        ) {
            self.status = e.to_string();
        }
    }
    pub fn draft_revision(&self) -> u64 {
        self.draft_revision
    }
    fn key(&self) -> PredictionRequest2d {
        PredictionRequest2d {
            horizon: HORIZON,
            scene_revision: self.revision,
            input_revision: self.draft_revision,
        }
    }
    fn accept(&mut self, result: PredictionResult2d) -> bool {
        if result.job.request != self.key() {
            return false;
        }
        match result.outcome {
            Ok(p) => self.path = p.trajectory,
            Err(e) => self.prediction_error = Some(format!("Prediction failed: {e:?}")),
        };
        true
    }
    fn submit(
        &mut self,
        before: impl FnOnce() + Send + 'static,
    ) -> Result<PredictionTicket2d, PredictionSubmitError2d> {
        let mut pegs = self.pegs.clone();
        pegs.insert(self.selected, self.draft.clone());
        let marble = self.marble;
        let key = self.key();
        self.pool
            .submit_snapshot(self.launch.clone(), key, move |branch| {
                before();
                for peg in pegs.values() {
                    make_peg(&mut branch.world, peg)?;
                }
                Ok(Some(branch.handles.body(marble)?))
            })
    }
    pub fn predict(&mut self) {
        if self.requested != Some(self.key()) {
            match self.submit(|| {}) {
                Ok(t) => {
                    self.requested = Some(t.job().request);
                    self.pending = Some(t);
                }
                Err(PredictionSubmitError2d::QueueFull) => {}
                Err(e) => {
                    self.prediction_error = Some(format!("Prediction unavailable: {e}"));
                    self.requested = Some(self.key());
                }
            }
        }
        if let Some(ticket) = &self.pending {
            match ticket.try_take() {
                Ok(Some(r)) => {
                    self.pending = None;
                    self.accept(r);
                }
                Err(e) => {
                    self.pending = None;
                    self.prediction_error = Some(format!("Prediction failed: {e}"));
                }
                Ok(None) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_edits_live_geometry_and_preserves_time() {
        let mut s = Scene::new();
        let original = s.draft.clone();
        s.draft.pose.angle = 0.35;
        s.apply();
        s.apply();
        assert_eq!((s.applies, s.history()), (1, 1));
        let b = s.handles[&0].0;
        assert_eq!(s.world.body(b).unwrap().pose.angle, 0.35);
        s.draft.pose.position = s.pegs[&1].pose.position;
        s.apply();
        assert_eq!((s.applies, s.history()), (1, 1));
        s.world.step().unwrap();
        s.select(1);
        s.undo();
        assert_eq!(s.world.body(b).unwrap().pose, original.pose);
        assert_eq!(s.world.completed_ticks(), 1);
        s.redo();
        assert_eq!(s.world.body(b).unwrap().pose.angle, 0.35);
    }
    #[test]
    fn reordered_workers_cannot_replace_new_draft() {
        let mut s = Scene::new();
        let (release, wait) = std::sync::mpsc::channel();
        let a = s
            .submit(move || {
                wait.recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
            })
            .unwrap();
        s.draft.pose.angle = 0.8;
        s.invalidate();
        let b = s.submit(|| {}).unwrap().wait().unwrap();
        assert!(s.accept(b));
        let path = s.path.clone();
        release.send(()).unwrap();
        let old = a.wait().unwrap();
        assert_ne!(old.outcome.as_ref().unwrap().trajectory, path);
        assert!(!s.accept(old));
        assert_eq!(s.path, path);
        assert_eq!(s.world.completed_ticks(), 0);
        assert_eq!(s.world.body(s.marble).unwrap().pose.position, LAUNCH);
    }

    #[test]
    fn create_remove_and_history_remap_world_handles() {
        let mut scene = Scene::new();
        scene.create();
        assert_eq!(scene.pegs.len(), 3);
        let id = scene.selected;
        let old = scene.handles[&id];
        let pose = scene.actual();
        assert_eq!(scene.pick(pose.position), Some(id));
        scene.remove();
        assert!(scene.world.body(old.0).is_err());
        assert_eq!(scene.pick(pose.position), None);
        scene.undo();
        assert_eq!(scene.selected, id);
        assert_ne!(scene.handles[&id], old);
        assert_eq!(scene.actual(), pose);
        scene.redo();
        assert!(!scene.pegs.contains_key(&id));
        scene.undo();
        let history = scene.history();
        scene.draft.pose.position = LAUNCH;
        scene.apply();
        assert_eq!(scene.history(), history);
        assert_eq!(scene.actual(), pose);
        scene.draft.pose = pose;
        scene.draft.half[0] = 0.7;
        scene.apply();
        assert_eq!(scene.pegs[&id].half[0], 0.7);
        scene.undo();
        assert_eq!(scene.pegs[&id].half[0], 0.6);
        scene.draft.material.restitution = 0.8;
        scene.draft.sensor = true;
        scene.draft.pose.position[0] += 0.25;
        scene.apply();
        let desc = scene.world.collider(scene.handles[&id].1).unwrap().desc;
        assert!(desc.sensor);
        assert_eq!(desc.material.restitution, 0.8);
        assert_eq!(scene.actual().position[0], pose.position[0] + 0.25);
        scene.undo();
        assert!(
            !scene
                .world
                .collider(scene.handles[&id].1)
                .unwrap()
                .desc
                .sensor
        );
    }

    #[test]
    fn viewport_commits_geometry_once_and_preserves_a_pending_name() {
        let mut s = Scene::new();
        s.draft.name = "Draft name".into();
        s.begin_manipulation(ToolMode::Rotate);
        let mut proposed = s.actual();
        proposed.angle = 0.3;
        s.preview(proposed, s.draft.half);
        assert_eq!(s.actual(), s.pegs[&0].pose);
        assert_eq!(s.history(), 0);
        assert_eq!(s.finish_manipulation(), Some("commit-gesture"));
        assert_eq!(s.actual(), proposed);
        assert_eq!(s.finish_manipulation(), None);
        assert_eq!((s.applies, s.history()), (1, 1));
        assert_eq!(s.pegs[&0].name, "Upper ramp");
        assert_eq!(s.draft.name, "Draft name");
        s.begin_manipulation(ToolMode::Rotate);
        assert_eq!(s.finish_manipulation(), Some("unchanged-gesture"));
        assert_eq!((s.applies, s.history()), (1, 1));
    }

    #[test]
    fn rejected_and_cancelled_sessions_restore_authority_and_predictions() {
        let mut s = Scene::new();
        let before = s.actual();
        s.begin_manipulation(ToolMode::Translate);
        let mut proposed = before;
        proposed.position = s.pegs[&1].pose.position;
        s.preview(proposed, s.draft.half);
        assert!(s.status.contains("Lower ramp"));
        let preview_revision = s.draft_revision;
        assert_eq!(s.finish_manipulation(), Some("reject-gesture"));
        assert!(s.draft_revision > preview_revision);
        assert_eq!(s.actual(), before);
        assert_eq!(s.draft.pose, before);
        assert_eq!(s.history(), 0);
        assert!(s.status.starts_with("Edit rejected:"));
        s.begin_manipulation(ToolMode::Resize);
        s.preview(before, [0.2, 0.1]);
        assert!(s.cancel_manipulation());
        assert_eq!(s.finish_manipulation(), None);
        assert_eq!(s.history(), 0);
        assert_eq!(s.draft.half, s.pegs[&0].half);
        s.begin_manipulation(ToolMode::Resize);
        s.remove();
        assert!(s.original_geometry().is_none());
    }

    #[test]
    fn session_completion_is_independent_of_fixed_step_count() {
        use gamorama5000_engine::physics::runtime::FixedStepScheduler;
        use std::time::Duration;
        for ticks in [0_u8, 1, 4, 5] {
            let mut scene = Scene::new();
            let mut clock = FixedStepScheduler::new(240, 12).unwrap();
            clock.set_paused(ticks <= 1);
            let duration = if ticks <= 1 {
                Duration::ZERO
            } else {
                Duration::from_secs_f64((f64::from(ticks) + 0.1) / 240.)
            };
            scene.begin_manipulation(ToolMode::Rotate);
            let mut proposed = scene.actual();
            proposed.angle = 0.4;
            scene.preview(proposed, scene.draft.half);
            assert_eq!(scene.finish_manipulation(), Some("commit-gesture"));
            let (report, err) = clock
                .execute(duration, ticks == 1, || scene.world.step().map(|_| ()))
                .unwrap();
            assert!(err.is_none());
            assert_eq!(report.completed, ticks);
            assert_eq!(scene.finish_manipulation(), None);
            assert_eq!(scene.actual(), proposed);
            assert_eq!((scene.applies, scene.history()), (1, 1));
        }
    }
}
