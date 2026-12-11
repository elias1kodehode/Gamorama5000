use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use gamorama5000_engine::physics::events::{ContactPhase2d, DetailedContactBatch2d};
use gamorama5000_engine::physics::query::{
    GeometryFilter2d, GeometryHit2d, GeometryQuery2d, QueryMode2d, QueryStats,
};
use gamorama5000_engine::physics::runtime::FixedStepScheduler;
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, ColliderDesc2d, ContactKind, MassProperties2d,
    PhysicsError, PhysicsWorld2d, Pose2d, Shape2d, Velocity2d,
};
use gamorama5000_engine::presentation::{DrawLayer2d, PresentationConfig};
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextStyle};
use gamorama5000_engine::viewport::{Pick2d, Visibility2d};
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, InputState, Key, Transform2d, WindowConfig, run_presented,
};

const SIZE: [f64; 2] = [1160.0, 660.0];
const SCALE: f64 = 58.0;
const WORLD_ORIGIN: [f64; 2] = [62.0, 565.0];
const ANCHOR: [f64; 2] = [0.8, 2.45];
const EDITABLE_START: [f64; 2] = [3.9, 2.65];
const CIRCLE: Shape2d = Shape2d::Circle { radius: 0.55 };
const BOX: Shape2d = Shape2d::Box {
    half_extents: [0.63, 0.32],
};

fn ink() -> Color {
    Color::rgba(0.017, 0.033, 0.057, 1.0)
}
fn panel() -> Color {
    Color::rgba(0.035, 0.064, 0.105, 1.0)
}
fn grid() -> Color {
    Color::rgba(0.065, 0.112, 0.17, 1.0)
}
fn dim() -> Color {
    Color::rgba(0.46, 0.61, 0.74, 1.0)
}
fn teal() -> Color {
    Color::rgba(0.20, 0.82, 0.72, 1.0)
}
fn amber() -> Color {
    Color::rgba(1.0, 0.58, 0.18, 1.0)
}

fn picture([x, y]: [f64; 2]) -> [f32; 2] {
    [
        (WORLD_ORIGIN[0] + x * SCALE) as f32,
        (WORLD_ORIGIN[1] - y * SCALE) as f32,
    ]
}

fn shape_at(draw: &mut DrawLayer2d<'_>, pose: Pose2d, shape: Shape2d, color: Color, fill: bool) {
    draw.set_transform(
        Transform2d::new(picture(pose.position).map(f64::from), -pose.angle, SCALE).unwrap(),
    );
    match shape {
        Shape2d::Circle { radius } => {
            if fill {
                draw.fill_circle(0.0, 0.0, radius as f32, color);
            } else {
                draw.stroke_circle(0.0, 0.0, radius as f32, 0.031, color);
            }
        }
        Shape2d::Box {
            half_extents: [x, y],
        } => {
            let [x, y] = [x as f32, y as f32];
            if fill {
                draw.fill_rectangle(-x, -y, 2.0 * x, 2.0 * y, color);
            } else {
                draw.stroke_rectangle(-x, -y, 2.0 * x, 2.0 * y, 0.031, color);
            }
        }
    }
    draw.reset_transform();
}

fn pose(position: [f64; 2], angle: f64) -> Pose2d {
    Pose2d { position, angle }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Point,
    Circle,
    Box,
    Ray,
    CircleCast,
    BoxCast,
    Contacts,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Point => "Point pick",
            Self::Circle => "Circle overlap",
            Self::Box => "Oriented box overlap",
            Self::Ray => "Finite ray",
            Self::CircleCast => "Circle cast",
            Self::BoxCast => "Box cast",
            Self::Contacts => "Detailed contacts",
        }
    }

    fn target(self) -> [f64; 2] {
        match self {
            Self::Point => [6.7, 2.45],
            Self::Circle => [4.65, 2.75],
            Self::Box => [4.4, 3.28],
            _ => [10.6, 2.45],
        }
    }

    fn shape(self) -> Option<Shape2d> {
        match self {
            Self::Circle | Self::CircleCast => Some(CIRCLE),
            Self::Box | Self::BoxCast => Some(BOX),
            _ => None,
        }
    }

    fn path(self) -> bool {
        matches!(self, Self::Ray | Self::CircleCast | Self::BoxCast)
    }
}

const MODES: [(Key, Mode); 7] = [
    (Key::Digit1, Mode::Point),
    (Key::Digit2, Mode::Circle),
    (Key::Digit3, Mode::Box),
    (Key::Digit4, Mode::Ray),
    (Key::Digit5, Mode::CircleCast),
    (Key::Digit6, Mode::BoxCast),
    (Key::Digit7, Mode::Contacts),
];

struct Demo {
    world: PhysicsWorld2d,
    editable: BodyId,
    jumper: BodyId,
    mode: Mode,
    filter: GeometryFilter2d,
    anchor: [f64; 2],
    target: [f64; 2],
    angle: f64,
    closest: bool,
    paused: bool,
    hits: Vec<GeometryHit2d>,
    stats: QueryStats,
    error: Option<String>,
}

impl Demo {
    fn new() -> Result<Self, PhysicsError> {
        let mut world = PhysicsWorld2d::new()?;
        world.set_detailed_contact_tracking(true);
        let mut add = |pose, mode, shape, sensor| {
            let id = world.create_body(BodyDesc2d { pose, mode })?;
            let mut desc = ColliderDesc2d::new(shape);
            desc.sensor = sensor;
            world.attach_collider(id, desc)?;
            Ok::<_, PhysicsError>(id)
        };
        let block = |half_extents| Shape2d::Box { half_extents };
        let dynamic = BodyMode2d::Dynamic {
            velocity: Velocity2d::default(),
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 1.0,
            },
        };
        add(
            pose([5.65, -0.35], 0.0),
            BodyMode2d::Static,
            block([5.65, 0.35]),
            false,
        )?;
        let editable = add(
            pose(EDITABLE_START, 0.45),
            BodyMode2d::Kinematic {
                velocity: Velocity2d::default(),
            },
            block([0.84, 0.58]),
            false,
        )?;
        add(
            pose([6.7, 2.45], 0.0),
            BodyMode2d::Static,
            Shape2d::Circle { radius: 0.69 },
            true,
        )?;
        add(
            pose([8.9, 2.45], -0.32),
            BodyMode2d::Static,
            block([0.23, 0.48]),
            false,
        )?;
        let jumper = add(pose([8.5, 0.43], 0.0), dynamic, block([0.70, 0.43]), false)?;
        add(
            pose([2.2, 0.38], 0.0),
            dynamic,
            Shape2d::Circle { radius: 0.38 },
            false,
        )?;
        world.step()?;
        Ok(Self {
            world,
            editable,
            jumper,
            mode: Mode::Point,
            filter: GeometryFilter2d::default(),
            anchor: ANCHOR,
            target: Mode::Point.target(),
            angle: 0.42,
            closest: false,
            paused: true,
            hits: Vec::new(),
            stats: QueryStats::default(),
            error: None,
        })
    }

    fn update(
        &mut self,
        input: &InputState,
        pointer: Option<[f64; 2]>,
        clock: &mut FixedStepScheduler,
        delta: Duration,
    ) -> Result<bool, Box<dyn Error>> {
        let pressed = |k| input.is_key_pressed(k);
        let mut changed = false;
        if pressed(Key::R) {
            *self = Self::new()?;
            clock.reset();
            changed = true;
        }
        for (key, mode) in MODES {
            if pressed(key) {
                self.mode = mode;
                self.target = mode.target();
                changed = true;
            }
        }
        if let Some(pointer) = pointer {
            self.target = pointer;
        }
        if pressed(Key::F) {
            self.filter.include_sensors = !self.filter.include_sensors;
            changed = true;
        }
        if pressed(Key::K) {
            self.filter.kinds.static_bodies = !self.filter.kinds.static_bodies;
            changed = true;
        }
        if pressed(Key::H) {
            self.closest = !self.closest;
            changed = true;
        }
        if pressed(Key::B) {
            self.anchor = if self.anchor == ANCHOR {
                self.world.body(self.editable)?.pose.position
            } else {
                ANCHOR
            };
            changed = true;
        }
        let amount = |pos, neg| f64::from(i8::from(pressed(pos)) - i8::from(pressed(neg)));
        let [dx, dy, da] = [
            amount(Key::ArrowRight, Key::ArrowLeft),
            amount(Key::ArrowUp, Key::ArrowDown),
            amount(Key::E, Key::Q),
        ];
        if dx != 0.0 || dy != 0.0 || da != 0.0 {
            let old = self.world.body(self.editable)?.pose;
            self.world.teleport(
                self.editable,
                pose(
                    [
                        (old.position[0] + 0.18 * dx).clamp(1.0, 10.3),
                        (old.position[1] + 0.18 * dy).clamp(0.7, 5.7),
                    ],
                    (old.angle + 0.17 * da) % std::f64::consts::TAU,
                ),
            )?;
            changed = true;
        }
        let rotation = amount(Key::X, Key::Z);
        if rotation != 0.0 {
            self.angle = (self.angle + rotation * 0.17) % std::f64::consts::TAU;
            changed = true;
        }
        if pressed(Key::P) {
            self.paused = !self.paused;
            clock.set_paused(self.paused);
            changed = true;
        }
        if pressed(Key::I) {
            self.world.apply_impulse(self.jumper, [0.0, 2.4])?;
            changed = true;
        }
        let manual = pressed(Key::N) && self.paused;
        clock.set_paused(self.paused);
        let (_, error) = clock.execute(delta, manual, || self.world.step().map(|_| ()))?;
        if let Some(error) = error {
            return Err(error.into());
        }
        self.query()?;
        Ok(changed || manual)
    }

    fn query(&mut self) -> Result<(), PhysicsError> {
        self.hits.clear();
        self.stats = QueryStats::default();
        let mode = if self.closest {
            QueryMode2d::Closest
        } else {
            QueryMode2d::All
        };
        let query = match self.mode {
            Mode::Contacts => return Ok(()),
            Mode::Point => GeometryQuery2d::Point {
                position: self.target,
                mode,
            },
            Mode::Circle | Mode::Box => GeometryQuery2d::Overlap {
                pose: pose(self.target, self.angle),
                shape: self.mode.shape().unwrap(),
            },
            _ if self.anchor == self.target => return Ok(()),
            Mode::Ray => GeometryQuery2d::Segment {
                from: self.anchor,
                to: self.target,
                mode,
            },
            Mode::CircleCast | Mode::BoxCast => GeometryQuery2d::Cast {
                pose: pose(self.anchor, self.angle),
                shape: self.mode.shape().unwrap(),
                mode,
                translation: [
                    self.target[0] - self.anchor[0],
                    self.target[1] - self.anchor[1],
                ],
            },
        };
        let result = self.world.query_geometry(query, self.filter)?;
        self.hits.extend_from_slice(result.hits);
        self.stats = result.stats;
        Ok(())
    }

    fn batch(&self) -> Option<DetailedContactBatch2d<'_>> {
        self.world.detailed_contact_batches().last()
    }

    fn log(&self) {
        let batch = self.batch().unwrap();
        let initial = self
            .hits
            .iter()
            .filter(|h| h.impact.is_some_and(|i| i.initial_overlap))
            .count();
        let impacts = self.hits.iter().filter(|h| h.impact.is_some()).count();
        let sensors = self.hits.iter().filter(|h| h.sensor).count();
        let position = self.world.body(self.editable).unwrap().pose;
        println!(
            "query-demo,{},hits={},impacts={impacts},initial={initial},sensors={sensors},tick={},contacts={},ends={},editable={:.2}/{:.2}/{:.2}",
            self.mode.name(),
            self.hits.len(),
            batch.tick,
            batch.contacts.len(),
            batch.ended.len(),
            position.position[0],
            position.position[1],
            position.angle
        );
    }
}

struct Hud {
    fonts: Fonts,
    font: FontHandle,
}

impl Hud {
    fn new() -> Self {
        let mut fonts = Fonts::new();
        let font = fonts
            .register(
                Arc::from(include_bytes!("../assets/fonts/noto-sans-regular.ttf").as_slice()),
                0,
            )
            .unwrap();
        Self { fonts, font }
    }

    fn label(
        &mut self,
        draw: &mut DrawLayer2d<'_>,
        [x, y]: [f32; 2],
        size: f32,
        color: Color,
        label: &str,
    ) {
        let text = self
            .fonts
            .layout(
                self.font,
                label,
                TextStyle {
                    size,
                    line_align: HorizontalAlign::Start,
                },
            )
            .unwrap();
        draw.draw_layout(&text, [x, y], color).unwrap();
    }

    fn draw(&mut self, demo: &Demo, mut draw: DrawLayer2d<'_>) {
        self.label(
            &mut draw,
            [31.0, 18.0],
            29.0,
            Color::WHITE,
            "Physics queries",
        );
        for (i, (_, mode)) in MODES.into_iter().enumerate() {
            let x = 31.0 + 161.0 * i as f32;
            draw.fill_rectangle(
                x,
                69.0,
                153.0,
                35.0,
                if mode == demo.mode { teal() } else { panel() },
            );
            let short = [
                "Point",
                "Circle overlap",
                "Box overlap",
                "Ray",
                "Circle cast",
                "Box cast",
                "Contacts",
            ][i];
            self.label(
                &mut draw,
                [x + 10.0, 77.0],
                15.0,
                if mode == demo.mode { ink() } else { dim() },
                &format!("{}  {short}", i + 1),
            );
        }
        draw.fill_rectangle(31.0, 121.0, 715.0, 479.0, panel());
        draw.fill_rectangle(764.0, 121.0, 364.0, 479.0, panel());
        for x in 0..=11 {
            draw.draw_line(
                picture([f64::from(x), -0.45]),
                picture([f64::from(x), 7.3]),
                1.0,
                grid(),
            );
        }
        for y in 0..=7 {
            draw.draw_line(
                picture([0.0, f64::from(y)]),
                picture([11.3, f64::from(y)]),
                1.0,
                grid(),
            );
        }
        for (id, body) in demo.world.bodies() {
            let collider = demo.world.collider(body.collider.unwrap()).unwrap().desc;
            let hit = demo.hits.iter().any(|h| h.body == id);
            let tint = if hit {
                amber()
            } else if collider.sensor {
                Color::rgba(0.44, 0.29, 0.81, 1.0)
            } else if body.kind == BodyKind::Dynamic {
                teal()
            } else {
                dim()
            };
            shape_at(&mut draw, body.pose, collider.shape, tint, !collider.sensor);
            if id == demo.editable {
                let [x, y] = picture(body.pose.position);
                draw.stroke_circle(x, y, 6.5, 1.5, ink());
                draw.fill_circle(x, y, 2.4, ink());
            }
        }
        self.label(
            &mut draw,
            [782.0, 138.0],
            22.0,
            Color::WHITE,
            demo.mode.name(),
        );
        if demo.mode == Mode::Contacts {
            self.contacts(demo, &mut draw);
        } else {
            self.query(demo, &mut draw);
        }
        self.label(&mut draw, [31.0, 610.0], 14.0, dim(),
            "Mouse aim  ·  Arrows move marked box  ·  Q/E rotate marked box  ·  Z/X rotate probe  ·  R reset");
        self.label(&mut draw, [31.0, 632.0], 14.0, dim(),
            "F sensors  ·  K static  ·  H closest  ·  B shift cast origin  ·  P run/pause  ·  N step  ·  I lift dynamic box");
        if let Some(error) = &demo.error {
            self.label(&mut draw, [782.0, 560.0], 14.0, amber(), error);
        }
    }

    fn query(&mut self, demo: &Demo, draw: &mut DrawLayer2d<'_>) {
        let anchor = if demo.mode.path() {
            let from = picture(demo.anchor);
            draw.draw_line(from, picture(demo.target), 2.0, teal());
            draw.fill_circle(from[0], from[1], 4.0, teal());
            demo.anchor
        } else {
            demo.target
        };
        if let Some(shape) = demo.mode.shape() {
            shape_at(draw, pose(anchor, demo.angle), shape, teal(), false);
        }
        let [cx, cy] = picture(demo.target);
        draw.stroke_circle(cx, cy, 6.0, 1.7, teal());
        for (i, impact) in demo.hits.iter().filter_map(|h| h.impact).enumerate() {
            let col = if i == 0 { amber() } else { dim() };
            let point = picture(impact.position);
            draw.fill_circle(point[0], point[1], if i == 0 { 6.0 } else { 4.0 }, col);
            if let Some(normal) = impact.normal {
                draw.draw_line(
                    point,
                    [
                        point[0] + normal[0] as f32 * 35.0,
                        point[1] - normal[1] as f32 * 35.0,
                    ],
                    2.2,
                    col,
                );
            }
            if i == 0 {
                if let Some(witness) = impact.witness {
                    let [x, y] = picture(witness);
                    draw.stroke_circle(x, y, 5.0, 2.0, amber());
                }
                if let Some(shape) = demo.mode.shape() {
                    shape_at(draw, pose(impact.position, demo.angle), shape, col, false);
                }
            }
        }
        self.label(
            draw,
            [782.0, 181.0],
            16.0,
            teal(),
            &format!(
                "{} hits   ·   {} tested",
                demo.hits.len(),
                demo.stats.narrow_tests
            ),
        );
        self.label(
            draw,
            [782.0, 208.0],
            14.0,
            dim(),
            &format!(
                "Sensors {}   ·   Static {}",
                if demo.filter.include_sensors {
                    "on"
                } else {
                    "off"
                },
                if demo.filter.kinds.static_bodies {
                    "on"
                } else {
                    "off"
                }
            ),
        );
        let closest = demo.closest && !matches!(demo.mode, Mode::Circle | Mode::Box);
        self.label(
            draw,
            [782.0, 237.0],
            14.0,
            dim(),
            if closest {
                "Closest match"
            } else {
                "All matches"
            },
        );
        for (i, hit) in demo.hits.iter().take(5).enumerate() {
            let state = demo.world.body(hit.body).unwrap();
            let label = if hit.sensor {
                "Sensor".into()
            } else {
                format!("{:?}", state.kind)
            };
            let line = match hit.impact {
                Some(impact) if impact.initial_overlap => format!("{label}   ·   Initial overlap"),
                Some(impact) => format!(
                    "{label}   ·   {:.2} m   ·   t {:.3}",
                    impact.distance, impact.fraction
                ),
                None => label,
            };
            self.label(
                draw,
                [782.0, 283.0 + 34.0 * i as f32],
                17.0,
                if i == 0 { amber() } else { Color::WHITE },
                &line,
            );
        }
    }

    fn contacts(&mut self, demo: &Demo, draw: &mut DrawLayer2d<'_>) {
        let batch = demo.batch().unwrap();
        self.label(
            draw,
            [782.0, 182.0],
            16.0,
            teal(),
            &format!(
                "Tick {}   ·   {} active   ·   {} ended",
                batch.tick,
                batch.contacts.len(),
                batch.ended.len()
            ),
        );
        self.label(
            draw,
            [782.0, 211.0],
            14.0,
            dim(),
            if demo.paused { "Paused" } else { "Running" },
        );
        let mut y = 245.0;
        for contact in batch.contacts.iter().take(3) {
            let normal = contact.manifold.normal;
            let kind = if contact.manifold.kind == ContactKind::Sensor {
                "Sensor"
            } else {
                "Physical"
            };
            let phase = match contact.phase {
                ContactPhase2d::Started => "Started",
                ContactPhase2d::GeometryChanged => "Geometry changed",
                _ => "Persisting",
            };
            self.label(
                draw,
                [782.0, y],
                16.0,
                Color::WHITE,
                &format!("{kind}   ·   {phase}"),
            );
            y += 25.0;
            for (point, motion) in contact.manifold.points().iter().zip(contact.point_motion()) {
                let a = picture(point.witness_a);
                let b = picture(point.witness_b);
                draw.fill_circle(a[0], a[1], 5.0, amber());
                draw.stroke_circle(b[0], b[1], 7.5, 1.5, teal());
                draw.draw_line(
                    a,
                    [
                        a[0] + 30.0 * normal[0] as f32,
                        a[1] - 30.0 * normal[1] as f32,
                    ],
                    2.2,
                    amber(),
                );
                let impulse = motion
                    .solved_impulse
                    .map_or(String::new(), |j| format!("   Jn {:.3} N·s", j.normal));
                self.label(
                    draw,
                    [782.0, y],
                    14.0,
                    dim(),
                    &format!("vn {:.3} m/s{impulse}", motion.normal_speed),
                );
                y += 20.0;
            }
            y += 10.0;
        }
        for end in batch.ended.iter().take(2) {
            self.label(
                draw,
                [782.0, y],
                14.0,
                amber(),
                &format!("Ended   ·   {:?}", end.reason),
            );
            y += 20.0;
        }
    }
}

pub fn run(mut window: WindowConfig) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 | Physics Queries".into();
    let settings = PresentationConfig {
        visibility: Visibility2d::Fit { reference: SIZE },
        camera: Camera2d::new(SIZE.map(|v| v * 0.5), 0.0, 1.0).unwrap(),
        background: ink(),
    };
    let mut demo = Demo::new().expect("valid query fixtures");
    let mut clock = FixedStepScheduler::default();
    let mut hud = Hud::new();
    let mut pointer_last = None;
    run_presented(window, settings, move |delta, input, frame| {
        let pointer =
            frame
                .pointer()
                .and_then(|point| match point.pick_in(frame.last_presented()) {
                    Pick2d::Inside { world: [x, y] } => ((31.0..746.0).contains(&x)
                        && (121.0..600.0).contains(&y))
                    .then_some([(x - WORLD_ORIGIN[0]) / SCALE, (WORLD_ORIGIN[1] - y) / SCALE]),
                    _ => None,
                });
        let moved = pointer.filter(|_| pointer != pointer_last);
        pointer_last = pointer;
        match demo.update(input, moved, &mut clock, delta) {
            Ok(true) => {
                demo.error = None;
                demo.log();
            }
            Ok(false) => {}
            Err(error) => {
                eprintln!("query-demo error {error}");
                demo.error = Some("Physics error. Press R to reset.".into());
                demo.paused = true;
            }
        }
        hud.draw(&demo, frame.world());
    })
}
