# Gamorama5000 AI Game Authoring Guide

Concise reference for building, simulating, and visually verifying a 2D game using only the public `gamorama5000_engine` API.

## 1. Quickstart Loop (`AppBuilder`)

Use `AppBuilder` (never legacy `run*` wrappers) to compose windowing, presentation, fixed cadence, state, and interactive close handling:

```rust
use gamorama5000_engine::{
    AppBuilder, Camera2d, Color, Key, WindowConfig, WindowStart,
    presentation::PresentationConfig,
    viewport::Visibility2d,
};

struct Game { x: f32 }

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let presentation = PresentationConfig {
        visibility: Visibility2d::LegacyLogical,
        camera: Camera2d::new([0.0, 0.0], 0.0, 1.0).expect("valid camera"),
        background: Color::rgba(0.06, 0.08, 0.12, 1.0),
    };

    AppBuilder::new(WindowConfig { title: "My Game".into(), width: 960, height: 600 })
        .start(WindowStart::Windowed)
        .update_rate_hz(60)? // 1..=1000 Hz (default: 60 Hz)
        .presentation(presentation)
        .with_state(Game { x: 0.0 })
        .run_interactive(|game, dt, input, frame, window| {
            if window.close_request().is_some() || input.is_key_pressed(Key::Escape) {
                window.request_exit();
                return;
            }
            if input.is_key_down(Key::D) { game.x += 200.0 * dt.as_secs_f32(); }
            if input.is_key_down(Key::A) { game.x -= 200.0 * dt.as_secs_f32(); }
            // World layer uses the frame camera (origin [0, 0] -> screen center).
            frame.world().fill_circle(game.x, 0.0, 16.0, Color::rgba(0.95, 0.75, 0.2, 1.0));
            // Overlay layer uses top-left logical pixels [0..width, 0..height].
            frame.overlay().fill_rectangle(12.0, 12.0, 120.0, 16.0, Color::WHITE);
        })?;
    Ok(())
}
```

- Order rule (enforced at compile time): call `.presentation(...)` before `.redraw(...)`, and `.with_state(...)` / `.with_textures(...)` before `.redraw(...)`.
- Drawing primitives on `Draw2d` / `DrawLayer2d`: `fill_rectangle`, `stroke_rectangle`, `fill_circle`, `stroke_circle`, `draw_line`, `fill_triangle`, `draw_sprite`, plus `set_transform(Transform2d)` / `reset_transform()`.

## 2. 2D Physics Cheat Sheet (`gamorama5000_engine::physics`)

Physics coordinates are **right-handed meters, Y-up**, counterclockwise radians. When mapping to Y-down presentation space, negate `y` and `angle` (or use `PhysicsRuntime2d::presentation`, which flips Y and angle automatically via `PresentationScale2d`).

```rust
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyMode2d, CcdConfig2d, ColliderDesc2d, ContactTransition,
    MassProperties2d, Material2d, PhysicsWorld2d, Pose2d, RestitutionCombine2d,
    Shape2d, StepConfig2d, Velocity2d,
    query::{GeometryFilter2d, QueryMode2d, RotationalSweep2d},
};

const TAG_BALL: u64 = 1;
const TAG_BUMPER: u64 = 2;
const TAG_FLIPPER: u64 = 3;

let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
    frequency_hz: 120,
    gravity: [0.0, -9.81],
    ..StepConfig2d::default()
})?;
world.set_restitution_combine(RestitutionCombine2d::Maximum);
world.set_contact_tracking(true);
world.set_ccd_config(CcdConfig2d::default())?;

// Dynamic ball with u64 tags + opt-in rotational/translational CCD:
let ball = world.create_body(
    BodyDesc2d::new(
        Pose2d { position: [0.0, 3.0], angle: 0.0 },
        BodyMode2d::Dynamic {
            velocity: Velocity2d::default(),
            mass: MassProperties2d { mass: 0.5, bare_inertia: 0.1 },
        },
    )
    .with_user_data(TAG_BALL),
)?;
world.attach_collider(
    ball,
    ColliderDesc2d::new(Shape2d::Circle { radius: 0.2 })
        .with_user_data(TAG_BALL),
)?;
world.set_body_ccd(ball, true)?;

// Static bumper with high restitution:
let bumper = world.create_body(
    BodyDesc2d::new(Pose2d { position: [0.0, 1.0], angle: 0.0 }, BodyMode2d::Static)
        .with_user_data(TAG_BUMPER),
)?;
let mut bumper_col = ColliderDesc2d::new(Shape2d::Circle { radius: 0.45 })
    .with_user_data(TAG_BUMPER);
bumper_col.material = Material2d { friction: 0.1, restitution: 0.95 };
world.attach_collider(bumper, bumper_col)?;

// Kinematic flipper (drive angular velocity each tick with set_velocity):
let flipper = world.create_body(
    BodyDesc2d::new(
        Pose2d { position: [-1.0, -2.0], angle: -0.3 },
        BodyMode2d::Kinematic { velocity: Velocity2d::default() },
    )
    .with_user_data(TAG_FLIPPER),
)?;
world.set_velocity(flipper, Velocity2d { linear: [0.0, 0.0], angular: 12.0 })?;

// Impulses, stepping, contact events & CCD impact batches:
world.apply_impulse(ball, [0.5, 4.0])?;
world.apply_impulse_at_point(ball, [0.2, 0.0], [0.0, 3.1])?;
world.apply_angular_impulse(ball, 0.1)?;
let _report = world.step()?;

for batch in world.contact_batches() {
    for ev in batch.events {
        if ev.transition == ContactTransition::PhysicalBegin {
            let a = world.body_user_data(ev.bodies[0]).ok();
            let b = world.body_user_data(ev.bodies[1]).ok();
            let _ = (a, b);
        }
    }
}
for _batch in world.ccd_impact_batches() {}
```

### Unified Query Facade (`world.queries()`)

Zero-allocation borrowed facade accepting `GeometryFilter2d` or `QueryFilter`:

| Method | Signature |
| --- | --- |
| `point` | `world.queries().point([x, y], mode, filter)` |
| `region` | `world.queries().region(min, max, filter)` |
| `segment` | `world.queries().segment(from, to, mode, filter)` |
| `ray` | `world.queries().ray(origin, dir, max_dist, mode, filter)` |
| `shape_overlap` | `world.queries().shape_overlap(pose, shape, filter)` |
| `shape_cast` | `world.queries().shape_cast(pose, shape, translation, mode, filter)` |
| `rotational_sweep` | `world.queries().rotational_sweep(RotationalSweep2d { .. }, filter)` |

- Inspect tags via `world.body_user_data(id)` / `set_body_user_data(id, tag)` and `world.collider_user_data(cid)` / `set_collider_user_data(cid, tag)` (tag edits never invalidate warm-start caches or motion revisions).

## 3. Headless Testing & Visual Verification Loop

Drive deterministic gameplay without a window using `build_headless` + `InputScript`, then opt into GPU rendering and PNG export via `HeadlessRenderer` + `capture_frame` (enable feature `asset-png` for `to_png_bytes` / `save_png`):

```rust
use gamorama5000_engine::{
    AppBuilder, Color, HeadlessRenderer, InputScript, Key, WindowConfig,
    presentation::PresentationConfig,
};

let script = InputScript::new().key_hold(0, 30, Key::D).key_down(35, Key::Space).key_up(36, Key::Space);
let mut app = AppBuilder::new(WindowConfig { title: "Headless Verify".into(), width: 320, height: 180 })
    .update_rate_hz(60)?
    .presentation(PresentationConfig::default())
    .with_state(0.0_f32)
    .build_headless(|x, dt, input, frame| {
        if input.is_key_down(Key::D) { *x += 60.0 * dt.as_secs_f32(); }
        frame.world().fill_circle(*x, 0.0, 14.0, Color::WHITE);
    })?;

app.step_with_script(60, &script);
assert!(*app.state() > 25.0);

let mut renderer = HeadlessRenderer::new()?; // hardware adapter or software fallback
let captured = app.capture_frame(&mut renderer)?;
assert_eq!(captured.rgba.len(), (captured.width * captured.height * 4) as usize);
let _center_px = captured.pixel(160, 90);

#[cfg(feature = "asset-png")]
captured.save_png("target/verify_tick_60.png")?;
```

- `build_headless` / `run_headless` are pure CPU (no window, no GPU); `build_headless` rejects `.with_textures(...)` cleanly—register sprites directly on `renderer.texture_registry()?` and call `app.bind_textures(&renderer)` if testing textured draws.

## 4. Declarative `scene/json` (Bidirectional)

Requires Cargo feature `scene-json`. Register custom components with `SceneCodecs::register_bidirectional` and the engine physics schema with `register_json_body_codec`:

```json
{
  "format_version": 1,
  "last_entity_id": 2,
  "entities": [
    {
      "id": 1,
      "components": [
        { "key": "game.visual", "version": 1, "data": { "color": [1.0, 0.3, 0.2, 1.0], "kind": "bumper" } },
        { "key": "gamorama5000.physics_body2d", "version": 1, "data": {
          "mode": "static", "position": [0.0, 1.5], "user_data": 1001,
          "collider": { "shape": "circle", "radius": 0.45, "restitution": 0.95, "user_data": 9001 }
        }}
      ]
    },
    {
      "id": 2,
      "components": [
        { "key": "game.visual", "version": 1, "data": { "color": [0.95, 0.95, 1.0, 1.0], "kind": "ball" } },
        { "key": "gamorama5000.physics_body2d", "version": 1, "data": {
          "mode": "dynamic", "position": [0.0, 3.0], "mass": 0.5, "bare_inertia": 0.1, "user_data": 1,
          "collider": { "shape": "circle", "radius": 0.2, "restitution": 0.8 }
        }}
      ]
    }
  ]
}
```

Round-trip workflow (`gamorama5000_engine::scene::{json, physics}`):

- **Load:** `parse_json(bytes, limits)` (or `read_json(path, limits)`) → `instantiate_physics(&doc, &codecs, PhysicsSceneConfig::default())`.
- **Save live state:** `encode_physics_json_scene(&instance, &codecs, SceneLimits::default())` (or `codecs.encode_instance(&scene_instance, limits)` for pure ECS) → `encode_json(&doc, limits)` (pretty, sorted keys) or `encode_json_compact(&doc, limits)` (compact, sorted keys) → `write_json(path, &doc, limits)`.
- **Single physics payload:** `decode_json_body(&value)` ↔ `encode_json_body(&authored)`; `AuthoredBody2d::from_world(world, body_id)` snapshots live bodies/colliders + `user_data`.

## 5. Common Pitfalls

- **Feature flags (`crates/engine/Cargo.toml`):** Default build (`--no-default-features`) has zero optional crates. Enable features explicitly as needed: `asset-png` (singular! for PNG decode & `CapturedFrame::save_png`), `scene-json`, `text`, `audio`, `audio-files`, `profiling`.
- **Coordinate conventions:**
  - `PhysicsWorld2d`: meters, **Y-up**, CCW radians.
  - `PresentationFrame::world()` with default `LegacyLogical` + camera `[0, 0]`: world `(0, 0)` maps to the **viewport center**, logical pixels, **Y-down** (`PresentationScale2d` flips Y and angle when reading physics poses).
  - `PresentationFrame::overlay()` and `Draw2d` (`LegacyMode`): top-left `(0, 0)` to `(width, height)` logical pixels, **Y-down**.
- **Always use `AppBuilder`:** The 12 `run*` functions are compatibility wrappers only and omit combinations (`start` + `update_rate_hz` + `build_headless`).
- **Keep `user_data` in `u64`:** Both body and collider `user_data` default to `0` when omitted in Rust or JSON; use non-zero constants/bitfields to distinguish gameplay roles in contact callbacks without parallel hash maps.
