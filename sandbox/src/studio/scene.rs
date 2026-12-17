use super::ToolMode;
use gamorama5000_engine::physics::prediction::*;
use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d};
use gamorama5000_engine::physics::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

pub const NONE: usize = usize::MAX;
pub const LIMIT: usize = 4096;
pub const LAUNCH: [f64; 2] = [-1.7, 3.0];
pub const HORIZON: u16 = 600;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Edit,
    Playing,
    Paused,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub title: String,
    pub step: StepConfig2d,
    pub combine: RestitutionCombine2d,
    pub ccd: ccd::CcdConfig2d,
    pub detailed: bool,
    pub execution: PhysicsExecutionConfig2d,
    pub workers: usize,
    pub objects: BTreeMap<usize, Object>,
}

impl Document {
    pub fn digest(&self) -> u64 {
        super::storage::encode(self)
            .bytes()
            .fold(0xcbf29ce484222325, |h, b| {
                (h ^ b as u64).wrapping_mul(0x100000001b3)
            })
    }
    pub fn empty() -> Self {
        Self {
            title: "Untitled".into(),
            objects: BTreeMap::new(),
            step: StepConfig2d {
                frequency_hz: 240,
                ..Default::default()
            },
            combine: Default::default(),
            ccd: Default::default(),
            detailed: false,
            execution: Default::default(),
            workers: 1,
        }
    }
    fn base(&self) -> Result<PhysicsWorld2d, PhysicsError> {
        let mut world = PhysicsWorld2d::with_step_config(self.step)?;
        world.set_ccd_config(self.ccd)?;
        world.set_restitution_combine(self.combine);
        world.set_detailed_contact_tracking(self.detailed);
        world.set_contact_tracking(true);
        Ok(world)
    }
    fn sample() -> Self {
        let mut objects = BTreeMap::new();
        for (name, pos, half, angle) in [
            ("Upper ramp", [-1.45, 0.9], [1.25, 0.105], -24_f64),
            ("Lower ramp", [0.65, -0.9], [1.25, 0.105], 18.),
            ("Floor", [0., -3.1], [5., 0.1], 0.),
            ("Left wall", [-5., 0.], [0.1, 3.], 0.),
            ("Right wall", [5., 0.], [0.1, 3.], 0.),
            ("Marble", LAUNCH, [0.13; 2], 0.),
            ("Crate", [2., 2.], [0.32, 0.23], 20.),
            ("Gate", [2., 0.4], [0.75, 0.08], 0.),
        ] {
            let mut o = Object::platform(name, pos);
            o.half = half;
            o.pose.angle = angle.to_radians();
            if matches!(name, "Marble" | "Crate") {
                o.kind = BodyKind::Dynamic;
            }
            o.circle = name == "Marble";
            o.sensor = name == "Gate";
            objects.insert(objects.len(), o);
        }
        Self {
            objects,
            title: "Ramp laboratory".into(),
            ..Self::empty()
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub name: String,
    pub pose: Pose2d,
    pub half: [f64; 2],
    pub material: Material2d,
    pub sensor: bool,
    pub circle: bool,
    pub kind: BodyKind,
    pub velocity: Velocity2d,
    pub mass: f64,
    pub ccd: bool,
}
impl Object {
    pub fn platform(name: &str, position: [f64; 2]) -> Self {
        Self {
            name: name.into(),
            pose: Pose2d {
                position,
                angle: 0.,
            },
            half: [0.6, 0.1],
            material: Material2d::default(),
            sensor: false,
            circle: false,
            kind: BodyKind::Static,
            velocity: Velocity2d::default(),
            mass: 1.,
            ccd: false,
        }
    }
    pub fn shape(&self) -> Shape2d {
        if self.circle {
            Shape2d::Circle {
                radius: self.half[0],
            }
        } else {
            Shape2d::Box {
                half_extents: self.half,
            }
        }
    }
    fn spawn(&self, w: &mut PhysicsWorld2d) -> Result<(BodyId, ColliderId), PhysicsError> {
        let velocity = self.velocity;
        let mode = match self.kind {
            BodyKind::Static => BodyMode2d::Static,
            BodyKind::Dynamic => BodyMode2d::Dynamic {
                velocity,
                mass: MassProperties2d {
                    mass: self.mass,
                    bare_inertia: 1.,
                },
            },
            BodyKind::Kinematic => BodyMode2d::Kinematic { velocity },
        };
        let b = w.create_body(BodyDesc2d {
            pose: self.pose,
            mode,
        })?;
        let mut d = ColliderDesc2d::new(self.shape());
        d.material = self.material;
        d.sensor = self.sensor;
        let c = w.attach_collider(b, d)?;
        if self.ccd {
            w.set_body_ccd(b, true)?;
        }
        if self.sensor {
            w.set_sensor_continuous(c, true)?;
        }
        Ok((b, c))
    }
}

pub fn valid_name(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}
pub struct Representation {
    pub world: PhysicsWorld2d,
    handles: BTreeMap<usize, (BodyId, ColliderId)>,
    owners: HashMap<BodyId, usize>,
}
impl Representation {
    pub fn build(doc: &Document) -> Result<Self, String> {
        if !(1..=24).contains(&doc.workers) || doc.objects.len() > LIMIT || !valid_name(&doc.title)
        {
            return Err("Invalid workers, title or object count".into());
        }
        let mut world = doc.base().map_err(|e| e.to_string())?;
        let mut handles = BTreeMap::new();
        for (&id, o) in &doc.objects {
            if id >= u32::MAX as usize
                || !valid_name(&o.name)
                || (o.circle && o.half[0] != o.half[1])
                || (o.kind == BodyKind::Static && o.velocity != Velocity2d::default())
                || (o.kind != BodyKind::Dynamic && (o.mass != 1. || o.ccd))
            {
                return Err(format!("Invalid name, ID, shape or motion for object {id}"));
            }
            handles.insert(
                id,
                o.spawn(&mut world)
                    .map_err(|e| format!("{}: {e}", o.name))?,
            );
        }
        let owners = handles.iter().map(|(&id, &(body, _))| (body, id)).collect();
        Ok(Self {
            world,
            handles,
            owners,
        })
    }
}
#[derive(Clone)]
struct Edit {
    doc: Document,
    selected: usize,
    selection: BTreeSet<usize>,
}

struct Manipulation {
    object: usize,
    scene_revision: u64,
    kind: ToolMode,
    committed: Object,
    previous_draft: Object,
}

#[derive(Default)]
pub struct Diagnostics {
    pub last: StepReport,
    pub rejected: u64,
    pub micros: u128,
    pub sensor_events: usize,
    pub impacts: usize,
    pub recent: BTreeMap<usize, String>,
}
pub struct Scene {
    pub stats: Diagnostics,
    pub(super) executor: Option<PhysicsExecutor2d>,
    manipulation: Option<Manipulation>,
    prediction_error: Option<String>,
    author: Representation,
    runtime: Option<Representation>,
    pub mode: Mode,
    pub horizon: u16,
    next_id: usize,
    pub initial: Document,
    pub doc: Document,
    pub selected: usize,
    pub selection: BTreeSet<usize>,
    pub draft: Object,
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    pub revision: u64,
    draft_revision: u64,
    pub applies: u64,
    pub undos: u64,
    pool: PredictionExecutor2d,
    pending: Option<PredictionTicket2d>,
    requested: Option<PredictionRequest2d>,
    pub path: Vec<Pose2d>,
    pub status: String,
}

fn changes(
    body: BodyId,
    collider: ColliderId,
    object: &Object,
    world: &PhysicsWorld2d,
) -> [PhysicsEdit2d; 2] {
    let mut bp = BodyPatch2d::default();
    bp.pose = Some(object.pose);
    let mut cp = ColliderPatch2d::default();
    let mut desc = world.collider(collider).expect("scene owns collider").desc;
    desc.shape = object.shape();
    desc.material = object.material;
    desc.sensor = object.sensor;
    cp.desc = Some(desc);
    [
        PhysicsEdit2d::Body(body, bp),
        PhysicsEdit2d::Collider(collider, cp),
    ]
}

impl Scene {
    pub fn active(&self) -> &Representation {
        self.runtime.as_ref().unwrap_or(&self.author)
    }
    pub fn editing(&self) -> bool {
        self.mode == Mode::Edit
    }
    pub fn state(&self, id: usize) -> BodyState2d {
        let a = self.active();
        a.world.body(a.handles[&id].0).unwrap()
    }
    pub fn tick(&mut self) -> Result<StepReport, PhysicsError> {
        let a = self.runtime.as_mut().expect("runtime tick");
        let start = std::time::Instant::now();
        let result = if let Some(executor) = &mut self.executor {
            a.world.step_with_executor(executor)
        } else {
            a.world.step()
        };
        self.stats.micros = start.elapsed().as_micros();
        if let Ok(r) = result {
            self.stats.last = r;
            self.stats.sensor_events += r.sensors.transitions;
            self.stats.impacts += r.ccd.impacts;
            for batch in a.world.contact_batches() {
                for e in batch.events {
                    for b in e.bodies {
                        self.stats
                            .recent
                            .insert(a.owners[&b], format!("{} {:?}", batch.tick, e.transition));
                    }
                }
            }
            for batch in a.world.sensor_observation_batches() {
                for e in batch.observations {
                    for b in e.bodies {
                        self.stats.recent.insert(
                            a.owners[&b],
                            format!("{} sensor {:?}", batch.tick, e.transition),
                        );
                    }
                }
            }
        } else {
            self.stats.rejected += 1;
        }
        result
    }
    pub fn play(&mut self) {
        self.cancel_manipulation();
        if self.has_draft() {
            self.status = "Apply or cancel the inspector draft before Play".into();
            return;
        }
        match Representation::build(&self.doc) {
            Ok(r) => {
                self.executor = if self.doc.execution != PhysicsExecutionConfig2d::default() {
                    match PhysicsExecutor2d::new(self.doc.workers, self.doc.execution) {
                        Ok(pool) => Some(pool),
                        Err(e) => {
                            self.status = e.to_string();
                            return;
                        }
                    }
                } else {
                    None
                };
                if let Some(executor) = &mut self.executor {
                    executor.set_island_inspection(self.doc.detailed);
                }
                self.stats = Default::default();
                self.runtime = Some(r);
                self.mode = Mode::Playing;
                self.invalidate();
                self.status = "Simulation started".into();
            }
            Err(e) => self.status = e,
        }
    }
    pub fn stop(&mut self) {
        self.runtime = None;
        self.executor = None;
        self.stats = Default::default();
        self.mode = Mode::Edit;
        self.invalidate();
        self.status = "Simulation stopped - authored scene restored".into();
    }
    pub fn pick(&mut self, position: [f64; 2]) -> Option<usize> {
        use gamorama5000_engine::physics::query::{QueryFilter, SpatialQuery};
        let a = self.runtime.as_mut().unwrap_or(&mut self.author);
        let hits = a
            .world
            .query(SpatialQuery::Point(position), QueryFilter::default())
            .ok()?;
        hits.hits
            .iter()
            .find_map(|hit| a.owners.get(&hit.body).copied())
    }
    pub fn impulse(&mut self) {
        if let Some(runtime) = &mut self.runtime
            && let Some(&(body, _)) = runtime.handles.get(&self.selected)
        {
            self.status = match runtime.world.apply_impulse(body, [0., 3.]) {
                Ok(()) => "Runtime impulse applied (+3 N s upward)".into(),
                Err(e) => e.to_string(),
            };
        }
    }
    pub fn actual(&self) -> Pose2d {
        if self.doc.objects.contains_key(&self.selected) {
            self.state(self.selected).pose
        } else {
            Pose2d::default()
        }
    }
    pub fn new() -> Self {
        let doc = Document::sample();
        Self {
            author: Representation::build(&doc).unwrap(),
            runtime: None,
            stats: Default::default(),
            executor: None,
            mode: Mode::Edit,
            horizon: HORIZON,
            manipulation: None,
            prediction_error: None,
            next_id: doc.objects.len(),
            selected: 0,
            selection: BTreeSet::from([0]),
            draft: doc.objects[&0].clone(),
            initial: doc.clone(),
            doc,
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
    pub(super) fn queue(&self) -> (usize, usize) {
        let q = self.pool.storage();
        (q.active, q.queued)
    }
    pub fn history(&self) -> usize {
        self.undo.len()
    }
    pub fn has_draft(&self) -> bool {
        self.doc
            .objects
            .get(&self.selected)
            .is_some_and(|o| *o != self.draft)
    }
    pub fn dirty(&self) -> bool {
        self.has_draft() || self.doc != self.initial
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
        self.selection.clear();
        if self.doc.objects.contains_key(&i) {
            self.selection.insert(i);
        }
        self.selected = i;
        self.draft = self
            .doc
            .objects
            .get(&i)
            .cloned()
            .unwrap_or_else(|| Object::platform("", [0.; 2]));
        self.invalidate();
    }
    pub fn choose(&mut self, mut ids: BTreeSet<usize>, primary: usize) {
        ids.retain(|id| self.doc.objects.contains_key(id));
        let i = if ids.contains(&primary) {
            primary
        } else {
            ids.first().copied().unwrap_or(NONE)
        };
        self.select(i);
        self.selection = ids;
        self.status = format!("{} selected", self.selection.len());
    }
    pub fn toggle(&mut self, id: usize) {
        let mut ids = self.selection.clone();
        if !ids.insert(id) {
            ids.remove(&id);
        }
        self.choose(ids, id);
    }
    pub fn bounds(&self, id: usize) -> [[f64; 2]; 2] {
        let o = &self.doc.objects[&id];
        let pose = self.state(id).pose;
        let (s, c) = pose.angle.sin_cos();
        let [x, y] = o.half;
        let ext = if o.circle {
            o.half
        } else {
            [c.abs() * x + s.abs() * y, s.abs() * x + c.abs() * y]
        };
        [-1., 1.].map(|sign| std::array::from_fn(|i| pose.position[i] + sign * ext[i]))
    }
    pub fn marquee(&mut self, a: [f64; 2], b: [f64; 2], extend: bool) {
        let mut ids = if extend {
            self.selection.clone()
        } else {
            BTreeSet::new()
        };
        for &id in self.doc.objects.keys() {
            let [lo, hi] = self.bounds(id);
            if (0..2).all(|i| a[i].min(b[i]) <= lo[i] && hi[i] <= a[i].max(b[i])) {
                ids.insert(id);
            }
        }
        self.choose(ids, self.selected);
    }
    // Recompute every pose from the gesture's original data, including the
    // secondary selection. The primary centre is the rotation pivot.
    pub fn proposal(&self, id: usize) -> Object {
        let mut o = self.doc.objects[&id].clone();
        if id == self.selected {
            o.pose = self.draft.pose;
            o.half = self.draft.half;
        } else if let Some(session) = &self.manipulation {
            let p = session.committed.pose;
            let angle = self.draft.pose.angle - p.angle;
            let (s, c) = angle.sin_cos();
            let [x, y] = [
                o.pose.position[0] - p.position[0],
                o.pose.position[1] - p.position[1],
            ];
            o.pose.position = [
                self.draft.pose.position[0] + c * x - s * y,
                self.draft.pose.position[1] + s * x + c * y,
            ];
            if angle != 0. {
                o.pose.angle = (o.pose.angle + angle + std::f64::consts::PI)
                    .rem_euclid(std::f64::consts::TAU)
                    - std::f64::consts::PI;
            }
        }
        o
    }
    pub fn begin_manipulation(&mut self, kind: ToolMode) {
        self.cancel_manipulation();
        if !self.editing() || !self.doc.objects.contains_key(&self.selected) {
            return;
        }
        let committed = self.doc.objects[&self.selected].clone();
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

    pub fn original_geometry(&self) -> Option<&Object> {
        self.manipulation.as_ref().map(|session| &session.committed)
    }

    pub fn preview(&mut self, pose: Pose2d, half: [f64; 2]) {
        let Some(session) = &self.manipulation else {
            return;
        };
        if self.draft.pose == pose && self.draft.half == half {
            return;
        }
        let (body, collider) = self.author.handles[&session.object];
        let filter = self.author.world.collider(collider).unwrap().desc.filter;
        self.draft.pose = pose;
        self.draft.half = half;
        if self.draft.circle {
            self.draft.half = [half[0]; 2];
        }
        if self.selection.len() > 1 {
            self.status = format!(
                "Preview: {} objects - validate on release",
                self.selection.len()
            );
            self.invalidate();
            return;
        }
        let result = self.author.world.query_geometry(
            GeometryQuery2d::Overlap {
                pose,
                shape: self.draft.shape(),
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
                    .author
                    .handles
                    .iter()
                    .find_map(|(id, (body, _))| {
                        (*body == first).then(|| self.doc.objects[id].name.as_str())
                    })
                    .unwrap_or("another object");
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
        if session.scene_revision == self.revision && session.object == self.selected {
            self.restore_draft(session.previous_draft);
        }
        self.status = "Manipulation cancelled".into();
        true
    }

    fn restore_draft(&mut self, previous: Object) {
        if self.draft != previous {
            self.draft = previous;
            self.invalidate();
        }
    }

    /// Consume the session before attempting any authoritative edit.
    pub fn finish_manipulation(&mut self) -> Option<&'static str> {
        let active = self.manipulation.as_ref()?;
        if active.scene_revision != self.revision || active.object != self.selected {
            self.manipulation = None;
            self.status = "Manipulation cancelled: scene changed".into();
            return Some("cancel-gesture");
        }
        let proposals: BTreeMap<_, _> = self
            .selection
            .iter()
            .map(|&id| (id, self.proposal(id)))
            .collect();
        let session = self.manipulation.take()?;
        let before = session.committed;
        let mut draft = session.previous_draft;
        let changed_position = self.draft.pose.position != before.pose.position;
        let changed_angle = self.draft.pose.angle != before.pose.angle;
        let changed_size = self.draft.half != before.half;
        let outcome = if !changed_position && !changed_angle && !changed_size {
            self.status = format!("Selected {}", before.name);
            "unchanged-gesture"
        } else if self.commit_group(proposals) {
            // Keep prior edits to fields outside this committed gesture.
            let committed = &self.doc.objects[&session.object];
            for axis in 0..2 {
                if committed.pose.position[axis] != before.pose.position[axis] {
                    draft.pose.position[axis] = committed.pose.position[axis];
                }
                if committed.half[axis] != before.half[axis] {
                    draft.half[axis] = committed.half[axis];
                }
            }
            if committed.pose.angle != before.pose.angle {
                draft.pose.angle = committed.pose.angle;
            }
            self.status = match session.kind {
                ToolMode::Rotate => format!(
                    "Rotation applied: {:.1} deg",
                    self.actual().angle.to_degrees()
                ),
                ToolMode::Translate => {
                    format!("Position applied to {} objects", self.selection.len())
                }
                ToolMode::Select => unreachable!(),
                ToolMode::Resize => "Resize applied".into(),
            };
            "commit-gesture"
        } else {
            "reject-gesture"
        };
        self.restore_draft(draft);
        Some(outcome)
    }

    pub fn prediction_status(&self) -> &str {
        if let Some(error) = &self.prediction_error {
            error
        } else if self.path.is_empty() {
            "Prediction calculating"
        } else if self.has_draft() {
            "Draft prediction"
        } else {
            "Committed prediction"
        }
    }
    fn snapshot(&self) -> Edit {
        Edit {
            doc: self.doc.clone(),
            selected: self.selected,
            selection: self.selection.clone(),
        }
    }
    fn restore(&mut self, e: Edit, author: Representation) {
        self.author = author;
        self.doc = e.doc;
        self.revision += 1;
        self.choose(e.selection, e.selected);
    }
    pub fn replace(&mut self, doc: Document) -> Result<(), String> {
        let author = Representation::build(&doc)?;
        self.cancel_manipulation();
        self.stop();
        self.undo.clear();
        self.redo.clear();
        self.initial = doc.clone();
        self.next_id = doc
            .objects
            .keys()
            .next_back()
            .map_or(0, |id| id.saturating_add(1));
        let selected = doc.objects.keys().next().copied().unwrap_or(NONE);
        self.restore(
            Edit {
                doc,
                selected,
                selection: BTreeSet::from([selected]),
            },
            author,
        );
        Ok(())
    }
    pub fn commit(&mut self, doc: Document, selected: usize) -> bool {
        if !self.editing() || self.doc == doc {
            return false;
        }
        let author = match Representation::build(&doc) {
            Ok(a) => a,
            Err(e) => {
                self.status = format!("Edit rejected: {e}");
                return false;
            }
        };
        self.publish(doc, selected, author);
        true
    }
    fn publish(&mut self, doc: Document, selected: usize, author: Representation) {
        let before = self.snapshot();
        let selection = if selected == self.selected {
            self.selection.clone()
        } else {
            BTreeSet::from([selected])
        };
        self.restore(
            Edit {
                doc,
                selected,
                selection,
            },
            author,
        );
        self.undo.push_back(before);
        while self.undo.len() > 128
            || self.undo.iter().map(|e| e.doc.objects.len()).sum::<usize>() > 65536
        {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.applies += 1;
        self.status = "Applied".into();
    }
    fn commit_group(&mut self, proposals: BTreeMap<usize, Object>) -> bool {
        if !self.editing() || !self.doc.objects.contains_key(&self.selected) {
            return false;
        }
        match self.probe(proposals) {
            Ok(doc) => self.commit(doc, self.selected),
            Err(e) => {
                self.status = e;
                false
            }
        }
    }
    // Stage an explicit Save that includes an inspector draft. The candidate
    // stays private until both validation and file replacement succeed.
    pub fn save_document<E: From<String>>(
        &mut self,
        write: impl FnOnce(&Document) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.manipulation.is_some() {
            return Err(E::from("Finish the current gesture first".into()));
        }
        if self.has_draft() {
            if !self.editing() {
                return Err(E::from("Stop before editing".into()));
            }
            let doc = self.probe(BTreeMap::from([(self.selected, self.draft.clone())]))?;
            let author = Representation::build(&doc)?;
            write(&doc)?;
            self.publish(doc, self.selected, author);
        } else {
            write(&self.doc)?;
        }
        self.initial = self.doc.clone();
        Ok(())
    }
    fn probe(&self, proposals: BTreeMap<usize, Object>) -> Result<Document, String> {
        let mut doc = self.doc.clone();
        // Probe the proposed geometry in an independent fork. Structural changes
        // are validated by building the final candidate before publication.
        let mut probe = self.author.world.fork().map_err(|e| e.to_string())?;
        let mut edits = Vec::new();
        for (id, o) in proposals {
            let (b, c) = self.author.handles[&id];
            edits.extend(changes(
                probe.handles.body(b).unwrap(),
                probe.handles.collider(c).unwrap(),
                &o,
                &probe.world,
            ));
            doc.objects.insert(id, o);
        }
        if let Err(e) = probe.world.apply_edits(
            &edits,
            ClearancePolicy2d::Require {
                allow_touching: true,
                include_sensors: false,
                respect_filters: true,
            },
        ) {
            return Err(match e {
                PhysicsEditError2d::Blocked { blocker, .. } => {
                    let name = self
                        .author
                        .handles
                        .iter()
                        .find_map(|(id, (_, c))| {
                            (probe.handles.collider(*c).ok() == Some(blocker))
                                .then_some(self.doc.objects[id].name.as_str())
                        })
                        .unwrap_or("solid");
                    format!("Edit rejected: overlaps {name}")
                }
                PhysicsEditError2d::Work(PhysicsError::SimulationLimit(
                    "physics edit clearance checks",
                )) => "Edit rejected: object clearance check limit reached. Select fewer objects if they can move separately.".into(),
                _ => format!("Edit rejected: {e}"),
            });
        }
        Ok(doc)
    }
    pub fn apply(&mut self) {
        self.cancel_manipulation();
        if !self.has_draft() {
            self.status = "No property changes".into();
            return;
        }
        if self.commit_group(BTreeMap::from([(self.selected, self.draft.clone())])) {
            self.status = format!("Properties applied to {}", self.draft.name);
        }
    }
    pub fn insert(&mut self, objects: Vec<Object>) {
        self.cancel_manipulation();
        if objects.is_empty() || !self.editing() {
            return;
        }
        let mut doc = self.doc.clone();
        let start = self.next_id;
        let Some(end) = start
            .checked_add(objects.len())
            .filter(|&n| n <= u32::MAX as usize)
        else {
            self.status = "Object ID range exhausted".into();
            return;
        };
        for (id, o) in (start..end).zip(objects) {
            if !o.sensor {
                match self.author.world.query_geometry(
                    GeometryQuery2d::Overlap {
                        pose: o.pose,
                        shape: o.shape(),
                    },
                    GeometryFilter2d {
                        include_sensors: false,
                        ..Default::default()
                    },
                ) {
                    Ok(hits) if hits.hits.is_empty() => {}
                    Ok(_) => {
                        self.status =
                            "Placement blocked by a solid. Choose a clear position.".into();
                        return;
                    }
                    Err(e) => {
                        self.status = e.to_string();
                        return;
                    }
                }
            }
            doc.objects.insert(id, o);
        }
        if self.commit(doc, start) {
            self.next_id = end;
            self.selection = (start..end).collect();
            self.status = if end - start == 1 {
                format!("Created {}", self.draft.name)
            } else {
                format!("Created {} objects", end - start)
            };
        }
    }
    pub fn duplicate(&mut self) {
        let objects: Vec<_> = self
            .selection
            .iter()
            .map(|id| self.doc.objects[id].clone())
            .collect();
        let Some([_, hi]) = self.selection.first().map(|&id| self.bounds(id)) else {
            return;
        };
        let (mut low, mut high) = (hi[1], hi[1]);
        for &id in &self.selection {
            let [a, b] = self.bounds(id);
            low = low.min(a[1]);
            high = high.max(b[1]);
        }
        let n = objects.len();
        let before = self.revision;
        self.insert(
            objects
                .into_iter()
                .map(|mut o| {
                    o.pose.position[1] += high - low + 0.25;
                    o.name.push_str(" copy");
                    o
                })
                .collect(),
        );
        if before != self.revision {
            self.status = format!("{n} duplicated");
        }
    }
    #[cfg(test)]
    fn create(&mut self) {
        let mut o = Object::platform("Dynamic box", [-3.6, 2.2]);
        o.kind = BodyKind::Dynamic;
        self.insert(vec![o]);
    }
    pub fn remove(&mut self) {
        self.cancel_manipulation();
        let mut doc = self.doc.clone();
        let n = self.selection.len();
        doc.objects.retain(|id, _| !self.selection.contains(id));
        if self.commit(doc, NONE) {
            self.status = format!("{n} removed");
        }
    }
    pub fn undo(&mut self) {
        self.history_move(false);
    }
    pub fn redo(&mut self) {
        self.history_move(true);
    }
    fn history_move(&mut self, redo: bool) {
        if !self.editing() {
            return;
        }
        self.cancel_manipulation();
        let Some(e) = (if redo {
            self.redo.last()
        } else {
            self.undo.back()
        })
        .cloned() else {
            self.status = "No more history".into();
            return;
        };
        match Representation::build(&e.doc) {
            Ok(a) => {
                let now = self.snapshot();
                if redo {
                    self.redo.pop();
                    self.undo.push_back(now);
                    self.status = "Redone".into();
                } else {
                    self.undo.pop_back();
                    self.redo.push(now);
                    self.undos += 1;
                    self.status = "Undone".into();
                }
                self.restore(e, a);
            }
            Err(e) => self.status = e,
        }
    }
    pub fn draft_revision(&self) -> u64 {
        self.draft_revision
    }
    fn key(&self) -> PredictionRequest2d {
        PredictionRequest2d {
            horizon: self.horizon,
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
    pub(super) fn submit(
        &mut self,
        before: impl FnOnce() + Send + 'static,
    ) -> Result<PredictionTicket2d, PredictionSubmitError2d> {
        let mut objects = self.doc.objects.clone();
        if self.has_draft() {
            for &id in &self.selection {
                objects.insert(id, self.proposal(id));
            }
            objects.insert(self.selected, self.draft.clone());
        }
        let target = self.target();
        let launch = self.doc.base().unwrap().capture_snapshot().unwrap();
        self.pool
            .submit_snapshot(Arc::new(launch), self.key(), move |branch| {
                before();
                let mut body = None;
                for (id, o) in objects {
                    let (b, _) = o.spawn(&mut branch.world)?;
                    if Some(id) == target {
                        body = Some(b);
                    }
                }
                Ok(body)
            })
    }
    pub fn target(&self) -> Option<usize> {
        if self.selection.contains(&self.selected) && self.draft.kind == BodyKind::Dynamic {
            return Some(self.selected);
        }
        self.doc
            .objects
            .iter()
            .find_map(|(&id, o)| (id != self.selected && o.kind == BodyKind::Dynamic).then_some(id))
    }
    pub fn predicted_object(&self, id: usize) -> &Object {
        if id == self.selected {
            &self.draft
        } else {
            &self.doc.objects[&id]
        }
    }
    pub fn predict(&mut self) {
        if !self.editing() || self.target().is_none() {
            return;
        }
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
    fn group_clearance_reports_budget_and_accounts_for_sensors() {
        let mut grid = Document::empty();
        for index in 0..LIMIT {
            let mut object = Object::platform("Box", [(index % 64) as f64, (index / 64) as f64]);
            object.kind = BodyKind::Dynamic;
            object.half = [0.18; 2];
            grid.objects.insert(index, object);
        }
        let mut scene = Scene::new();
        for (count, sensor, expected) in [
            (244, false, "commit-gesture"),
            (245, false, "reject-gesture"),
            (245, true, "commit-gesture"),
        ] {
            grid.objects.get_mut(&0).unwrap().sensor = sensor;
            scene.replace(grid.clone()).unwrap();
            scene.choose((0..count).collect(), 0);
            scene.begin_manipulation(ToolMode::Translate);
            let mut pose = scene.actual();
            pose.position[0] += 0.15;
            scene.preview(pose, scene.draft.half);
            assert_eq!(scene.finish_manipulation(), Some(expected));
            if expected == "commit-gesture" {
                assert_eq!(scene.history(), 1);
                scene.undo();
            } else {
                assert!(scene.status.contains("clearance check limit"));
                assert!(scene.status.contains("Select fewer objects"));
            }
            assert_eq!(scene.history(), 0);
            assert_eq!(scene.doc, grid);
        }
    }
    #[test]
    fn group_atomic_failure_and_restoration() {
        let mut s = Scene::new();
        s.toggle(1);
        let initial = s.doc.clone();
        let handles = s.author.handles.clone();
        s.begin_manipulation(ToolMode::Translate);
        let mut p = s.actual();
        p.position[1] -= 1.95;
        s.preview(p, s.draft.half);
        assert_eq!(s.finish_manipulation(), Some("reject-gesture"));
        assert_eq!(initial, s.doc);
        assert_eq!(s.author.handles, handles);
        assert_eq!(s.history(), 0);
        s.begin_manipulation(ToolMode::Translate);
        p = s.actual();
        p.position[0] += 0.5;
        s.preview(p, s.draft.half);
        assert_eq!(s.finish_manipulation(), Some("commit-gesture"));
        for i in [0, 1] {
            assert!(
                (s.state(i).pose.position[0] - initial.objects[&i].pose.position[0] - 0.5).abs()
                    < 1e-9
            );
        }
        s.remove();
        assert!(s.selection.is_empty());
        s.undo();
        assert_eq!(s.selection.len(), 2);
        s.undo();
        assert_eq!(initial, s.doc);
        s.marquee([-3., 0.], [0., 2.], false);
        assert_eq!(s.selection, BTreeSet::from([0]));
        s.duplicate();
        let id = s.selected;
        assert!(id >= 8);
        s.undo();
        s.duplicate();
        assert!(s.selected > id);
    }
    #[test]
    fn play_stop_restart_isolate_worlds() {
        let mut scene = Scene::new();
        scene.draft.pose.position[0] += 0.1;
        scene.apply();
        scene.create();
        let authored = scene.doc.clone();
        let digest = authored.digest();
        let selected = scene.selected;
        let original = scene.author.handles.clone();
        let history = scene.history();
        let mut previous = None;
        for cycle in 0..3 {
            scene.play();
            let handles = scene.active().handles.clone();
            for &(b, c) in original.values() {
                assert!(scene.active().world.body(b).is_err());
                assert!(scene.active().world.collider(c).is_err());
            }
            let initial = scene.state(5);
            let mut contacts = 0;
            for _ in 0..600 {
                contacts += scene.tick().unwrap().prepared_points;
            }
            assert!(contacts > 0);
            let end = scene.state(5);
            assert_ne!(initial.pose, end.pose);
            assert_ne!(initial.velocity, end.velocity);
            let states: Vec<_> = handles
                .keys()
                .map(|&i| {
                    let b = scene.state(i);
                    (b.pose, b.velocity)
                })
                .collect();
            if let Some(prior) = previous.replace(states.clone()) {
                assert_eq!(states, prior);
            }
            println!(
                "cycle={cycle} before={digest:x} after={:x} tick={} prepared_points={contacts} initial={initial:?} final={end:?} history={history} selected={selected}",
                scene.doc.digest(),
                scene.active().world.completed_ticks()
            );
            assert_eq!(scene.doc, authored);
            scene.undo();
            assert_eq!(scene.history(), history);
            if cycle == 0 {
                scene.play();
                assert_eq!(scene.active().world.completed_ticks(), 0);
            } else {
                scene.stop();
            }
            for &(b, c) in handles.values() {
                assert!(scene.active().world.body(b).is_err());
                assert!(scene.active().world.collider(c).is_err());
            }
            scene.stop();
            assert_eq!(scene.active().handles, original);
            assert_eq!(scene.selected, selected);
            assert_eq!(scene.state(5).pose, initial.pose);
        }
        scene.undo();
        assert!(!scene.doc.objects.contains_key(&selected));
    }
    #[test]
    fn history_rebuilds_geometry_at_tick_zero() {
        let mut s = Scene::new();
        let original = s.draft.clone();
        s.draft.pose.angle = 0.35;
        s.apply();
        s.apply();
        assert_eq!((s.applies, s.history()), (1, 1));
        let b = s.author.handles[&0].0;
        assert_eq!(s.author.world.body(b).unwrap().pose.angle, 0.35);
        s.draft.pose.position = s.doc.objects[&1].pose.position;
        s.apply();
        assert_eq!((s.applies, s.history()), (1, 1));
        assert!(s.author.world.body(b).is_ok());
        s.select(1);
        s.undo();
        assert!(s.author.world.body(b).is_err());
        assert_eq!(s.actual(), original.pose);
        assert_eq!(s.author.world.completed_ticks(), 0);
        s.redo();
        assert_eq!(s.state(0).pose.angle, 0.35);
    }
    #[test]
    fn pending_save_commits_once_only_after_success() {
        let mut s = Scene::new();
        s.draft.name = "Edited".into();
        let original = s.doc.clone();
        let old = s.state(0);
        assert!(
            s.save_document::<String>(|_| Err("storage full".into()))
                .is_err()
        );
        assert_eq!(s.doc, original);
        assert_eq!(s.state(0), old);
        assert!(s.has_draft());
        assert_eq!(s.history(), 0);
        s.save_document::<String>(|d| {
            assert_eq!(d.objects[&0].name, "Edited");
            Ok(())
        })
        .unwrap();
        assert!(!s.dirty());
        assert_eq!(s.history(), 1);
        s.undo();
        assert!(s.dirty());
        s.redo();
        assert!(!s.dirty());
    }
    #[test]
    fn impulse_is_temporary_and_authoring_is_locked() {
        let mut s = Scene::new();
        s.select(5);
        let initial = s.state(5);
        s.play();
        s.mode = Mode::Paused;
        s.impulse();
        assert_eq!(s.state(5).velocity.linear, [0., 3.]);
        s.remove();
        s.duplicate();
        s.undo();
        s.redo();
        s.create();
        assert_eq!(s.doc, s.initial);
        assert_eq!(s.history(), 0);
        s.stop();
        assert_eq!(s.state(5), initial);
        assert!(!s.dirty());
    }
    #[test]
    fn stale_job_cannot_cross_replacement_or_play() {
        let mut s = Scene::new();
        let a = s.submit(|| {}).unwrap();
        let old = s.state(0).collider.unwrap();
        s.replace(s.doc.clone()).unwrap();
        assert!(!s.accept(a.wait().unwrap()));
        assert!(s.active().world.collider(old).is_err());
        let b = s.submit(|| {}).unwrap();
        s.play();
        s.stop();
        assert!(!s.accept(b.wait().unwrap()));
        assert!(s.path.is_empty());
    }
    #[test]
    fn rotational_group_and_invalid_property() {
        let mut s = Scene::new();
        s.toggle(1);
        let p = s.actual();
        let original = s.state(0).pose;
        s.begin_manipulation(ToolMode::Rotate);
        let mut q = p;
        q.angle += 0.2;
        s.preview(q, s.draft.half);
        assert_eq!(s.finish_manipulation(), Some("commit-gesture"));
        let after = s.state(0).pose;
        let radius =
            |o: Pose2d| (o.position[0] - p.position[0]).hypot(o.position[1] - p.position[1]);
        assert!((radius(original) - radius(after)).abs() < 1e-12);
        assert_ne!(original, after);
        assert_eq!(s.state(1).pose.position, p.position);
        let before = s.doc.clone();
        s.draft.material.friction = f64::NAN;
        s.apply();
        assert_eq!(s.doc, before);
        assert_eq!(s.history(), 1);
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
        assert_eq!(s.author.world.completed_ticks(), 0);
        assert_eq!(
            s.author
                .world
                .body(s.author.handles[&5].0)
                .unwrap()
                .pose
                .position,
            LAUNCH
        );
    }

    #[test]
    fn create_remove_and_history_remap_world_handles() {
        let mut scene = Scene::new();
        scene.create();
        assert_eq!(scene.doc.objects.len(), 9);
        let id = scene.selected;
        let old = scene.author.handles[&id];
        let pose = scene.actual();
        assert_eq!(scene.pick(pose.position), Some(id));
        scene.remove();
        assert!(scene.author.world.body(old.0).is_err());
        assert_eq!(scene.pick(pose.position), None);
        scene.undo();
        assert_eq!(scene.selected, id);
        assert_ne!(scene.author.handles[&id], old);
        assert_eq!(scene.actual(), pose);
        scene.redo();
        assert!(!scene.doc.objects.contains_key(&id));
        scene.undo();
        let history = scene.history();
        scene.draft.pose.position = LAUNCH;
        scene.apply();
        assert_eq!(scene.history(), history);
        assert_eq!(scene.actual(), pose);
        scene.draft.pose = pose;
        scene.draft.half[0] = 0.7;
        scene.apply();
        assert_eq!(scene.doc.objects[&id].half[0], 0.7);
        scene.undo();
        assert_eq!(scene.doc.objects[&id].half[0], 0.6);
        scene.draft.material.restitution = 0.8;
        scene.draft.sensor = true;
        scene.draft.pose.position[0] += 0.25;
        scene.apply();
        let desc = scene
            .author
            .world
            .collider(scene.author.handles[&id].1)
            .unwrap()
            .desc;
        assert!(desc.sensor);
        assert_eq!(desc.material.restitution, 0.8);
        assert_eq!(scene.actual().position[0], pose.position[0] + 0.25);
        scene.undo();
        assert!(
            !scene
                .author
                .world
                .collider(scene.author.handles[&id].1)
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
        assert_eq!(s.actual(), s.doc.objects[&0].pose);
        assert_eq!(s.history(), 0);
        assert_eq!(s.finish_manipulation(), Some("commit-gesture"));
        assert_eq!(s.actual(), proposed);
        assert_eq!(s.finish_manipulation(), None);
        assert_eq!((s.applies, s.history()), (1, 1));
        assert_eq!(s.doc.objects[&0].name, "Upper ramp");
        assert_eq!(s.draft.name, "Draft name");
        s.begin_manipulation(ToolMode::Rotate);
        assert_eq!(s.finish_manipulation(), Some("unchanged-gesture"));
        assert_eq!((s.applies, s.history()), (1, 1));
    }

    #[test]
    fn ineffective_gestures_restore_the_complete_prior_draft() {
        for changes in [1, 2, 4, 8, 15] {
            for route in ["cancel", "unchanged-gesture", "reject-gesture"] {
                let mut scene = Scene::new();
                let doc = scene.doc.clone();
                let selection = scene.selection.clone();
                let pose = scene.actual();
                if changes & 1 != 0 {
                    scene.draft.pose.angle = 0.3;
                }
                if changes & 2 != 0 {
                    scene.draft.pose.position[0] += 0.2;
                }
                if changes & 4 != 0 {
                    scene.draft.half[0] *= 0.8;
                }
                if changes & 8 != 0 {
                    scene.draft.name = "Pending name".into();
                }
                let draft = scene.draft.clone();
                scene.begin_manipulation(ToolMode::Translate);
                match route {
                    "cancel" => assert!(scene.cancel_manipulation()),
                    "reject-gesture" => {
                        let mut proposal = pose;
                        proposal.position = doc.objects[&1].pose.position;
                        scene.preview(proposal, scene.draft.half);
                        assert_eq!(scene.finish_manipulation(), Some(route));
                        assert!(scene.status.contains("Lower ramp"));
                    }
                    _ => assert_eq!(scene.finish_manipulation(), Some(route)),
                }
                assert_eq!(scene.doc, doc);
                assert_eq!(scene.draft, draft);
                assert_eq!(scene.selection, selection);
                assert!(scene.dirty());
                assert_eq!(scene.history(), 0);
            }
        }
    }

    #[test]
    fn successful_gesture_supersedes_only_the_geometry_it_changes() {
        let mut scene = Scene::new();
        let initial = scene.doc.clone();
        scene.draft.pose.position[0] -= 0.25;
        scene.draft.pose.position[1] += 0.15;
        scene.draft.pose.angle = 0.3;
        scene.draft.name = "Pending name".into();
        let draft = scene.draft.clone();
        scene.begin_manipulation(ToolMode::Translate);
        let mut position = scene.actual();
        position.position[0] += 0.5;
        scene.preview(position, scene.draft.half);
        assert_eq!(scene.finish_manipulation(), Some("commit-gesture"));
        assert_eq!(scene.history(), 1);
        let mut expected = draft;
        expected.pose.position[0] = position.position[0];
        assert_eq!(scene.draft, expected);
        assert_eq!(scene.doc.objects[&0].pose, position);
        assert_eq!(scene.doc.objects[&0].name, initial.objects[&0].name);
        scene.select(1);
        scene.begin_manipulation(ToolMode::Resize);
        scene.replace(initial.clone()).unwrap();
        assert_eq!(scene.finish_manipulation(), None);
        assert_eq!(scene.draft, initial.objects[&0]);
    }

    #[test]
    fn rejected_and_cancelled_sessions_restore_authority_and_predictions() {
        let mut s = Scene::new();
        let before = s.actual();
        s.begin_manipulation(ToolMode::Translate);
        let mut proposed = before;
        proposed.position = s.doc.objects[&1].pose.position;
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
        assert_eq!(s.draft.half, s.doc.objects[&0].half);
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
            scene.play();
            let (report, err) = clock
                .execute(duration, ticks == 1, || scene.tick().map(|_| ()))
                .unwrap();
            assert!(err.is_none());
            assert_eq!(report.completed, ticks);
            assert_eq!(scene.finish_manipulation(), None);
            assert_eq!(scene.actual(), proposed);
            assert_eq!((scene.applies, scene.history()), (1, 1));
        }
    }
}
