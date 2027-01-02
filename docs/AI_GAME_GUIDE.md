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

- Order rule (enforced at compile time): call `.presentation(...)` before `.redraw(...)`, and `.with_state(...)` / `.with_textures(...)` / `.try_with_textures(...)` before `.redraw(...)`.
- Drawing primitives on `Draw2d` / `DrawLayer2d`: `fill_rectangle`, `stroke_rectangle`, `fill_circle`, `stroke_circle`, `draw_line`, `fill_triangle`, `draw_sprite`, plus `set_transform(Transform2d)` / `reset_transform()`.
- **Colors (`sRGB` vs linear):** `Color::rgba(r, g, b, a)` expects **linear-light** RGB. For standard hex/UI/palette sRGB colors, use `Color::srgb(r, g, b, a)` or `Color::srgb_u8(r, g, b, a)` so panels and HUDs match expected perceptual brightness. Inspect or fade colors with `color.components()`, `color.r()`/`g()`/`b()`/`a()`, and `color.with_alpha(alpha)`.
- **Shared native + headless update adapter:** Write one `fn tick(game: &mut Game, dt: Duration, input: &InputState, frame: &mut PresentationFrame) -> bool` returning `true` to quit, then wrap it in a 3-line native closure (`if tick(g, dt, i, f) || w.close_request().is_some() { w.request_exit(); }`) for `run_interactive` and `|g, dt, i, f| { tick(g, dt, i, f); }` for `build_headless_with_renderer`.

## 2. 2D Physics Cheat Sheet (`gamorama5000_engine::physics`)

Physics coordinates are **right-handed meters, Y-up**, counterclockwise radians. When mapping to Y-down presentation space, negate `y` and `angle` (or use `PhysicsRuntime2d::presentation`, which flips Y and angle automatically via `PresentationScale2d`).

```rust
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyMode2d, CcdConfig2d, ColliderDesc2d, ContactTransition,
    MassProperties2d, Material2d, PhysicsWorld2d, Pose2d, RestitutionCombine2d,
    SensorTransition2d, Shape2d, StepConfig2d, Velocity2d,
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
for batch in world.sensor_observation_batches() {
    for obs in batch.observations {
        match obs.transition {
            SensorTransition2d::Enter => { /* continuous sensor entered */ }
            SensorTransition2d::Exit => { /* continuous sensor exited */ }
            SensorTransition2d::CoverageLost => {}
        }
    }
}
```

### CCD & Continuous Sensor Event Split

- Call `world.set_body_ccd(body, true)` **only on dynamic bodies** (returns `BodyKindMismatch` on static/kinematic bodies). Kinematic partners (such as rotating flippers) automatically participate in rotational CCD against CCD-enabled dynamic bodies.
- When CCD is enabled, fast impacts may resolve as transient CCD cuts before discrete contact detection—gameplay code should inspect **both** `world.contact_batches()` and `world.ccd_impact_batches()`.
- Continuous sensors opted in with `world.set_sensor_continuous(collider, true)` emit `SensorTransition2d::Enter` / `SensorTransition2d::Exit` via `world.sensor_observation_batches()` (separate from discrete `ContactTransition::SensorEnter` / `SensorExit` in `contact_batches()`).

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
- While holding a `GeometryQueryResult2d` from `ray(...)` / `shape_overlap(...)` / `point(...)` / `shape_cast(...)`, read tags directly via `hit.body_user_data` / `hit.collider_user_data` or `res.body_user_data(hit.body)` / `res.collider_user_data(hit.collider)` without re-borrowing `world` or `runtime`.

## 3. Camera, Screen-to-World Aiming, & Text (`text` feature)

### Screen-to-World Aiming

Use `PresentationFrame::pointer()` + `PointerObservation::pick_in(frame.last_presented())` (or `PointerButtonEvent::pick()` for click-time accuracy) to convert cursor positions through the active `Camera2d` and `Visibility2d`. Note that `frame.last_presented()` is `None` on tick 0 (`Pick2d::Unavailable`), so fall back to `camera.screen_to_world(...)` when aiming must work before the first presented frame. Read back camera state with `camera.position()`, `camera.rotation()`, and `camera.zoom()`:

```rust
use gamorama5000_engine::{MouseButton, viewport::Pick2d};

if let Some(pointer) = frame.pointer() {
    let world = match pointer.pick_in(frame.last_presented()) {
        Pick2d::Inside { world } => Some(world),
        _ => frame.metrics().and_then(|m| {
            let [w, h] = m.logical_size();
            camera.screen_to_world(pointer.logical().0, (w as f32, h as f32))
        }),
    };
    if let Some(world) = world {
        // `world` is presentation world space (Y-down). For Y-up physics at `ppm` px/m:
        let _physics_aim = [world[0] / ppm, -world[1] / ppm];
    }
}
for ev in frame.pointer_button_events() {
    if ev.pressed && ev.button == MouseButton::Left
        && let Pick2d::Inside { world } = ev.pick()
    {
        let _click_world = world;
    }
}
```

### Text, Fonts (`text` & `builtin-font` features)

For zero-file prototypes, enable `features = ["builtin-font"]` (which enables `text` and embeds SIL OFL Noto Sans Regular) and call `Fonts::with_builtin()`. Otherwise, enable `text` and supply your own static single-face `.ttf` via `Fonts::load` (`AssetRoot` + `AssetPath`) or `Fonts::register` (`Arc<[u8]>`). Use `TextLayout::anchor_in(...)` when placing custom layouts manually:

```rust
use gamorama5000_engine::{
    Color,
    text::{Fonts, HorizontalAlign, TextStyle, VerticalAlign},
};

// With `features = ["builtin-font"]` (zero external font files):
#[cfg(feature = "builtin-font")]
let (mut fonts, font) = Fonts::with_builtin()?;
// Or with `features = ["text"]` and your own `.ttf`:
// let mut fonts = Fonts::new();
// let font = fonts.register(std::sync::Arc::from(ttf_bytes), 0)?;

let label = fonts.layout(font, "START", TextStyle { size: 20.0, line_align: HorizontalAlign::Center })?;
let btn_rect = [380.0, 260.0, 200.0, 48.0];
let anchor = label.anchor_in(btn_rect, HorizontalAlign::Center, VerticalAlign::Middle)?;
frame.overlay().fill_rectangle(btn_rect[0], btn_rect[1], btn_rect[2], btn_rect[3], Color::srgb_u8(38, 50, 76, 255));
frame.overlay().draw_layout(&label, anchor, Color::WHITE)?;
```

- Retain `TextLayout` for static strings; cloning is cheap (`Arc`-backed). `HeadlessRenderer::capture_frame` flushes all pending glyphs on the first capture without warm-up frames.

### Game HUD & Menus (`OverlayUi`)

Use `OverlayUi` for game HUDs, health/cooldown bars, and clickable Title/Pause/Game-Over menus—zero boilerplate and automatic pointer consumption (`if !ui.consumed_pointer()`) so menu clicks never fire stray world shots:

```rust
use gamorama5000_engine::{
    Color, MouseButton, OverlayButtonStyle, OverlayUi,
    text::HorizontalAlign,
};

let mut ui = OverlayUi::with_fonts(frame, input, &mut game.fonts, game.font);
let theme = ui.theme(); // OverlayTheme::dark() sRGB defaults

// Always-on HUD bar:
ui.progress_bar(
    [16.0, 16.0, 180.0, 18.0],
    game.hp / game.max_hp,
    Color::srgb_u8(46, 204, 113, 255),
    Color::srgb_u8(18, 22, 32, 220),
    theme.panel_border,
);

// Modal Pause / Title card:
if game.paused {
    ui.scrim(theme.scrim); // full-viewport backdrop; marks pointer consumed
    let card = ui.centered_rect(340.0, 240.0);
    ui.panel(card, theme.panel_bg, theme.panel_border, 2.0);
    ui.label([card[0], card[1] + 20.0, card[2], 36.0], "PAUSED", 26.0, theme.text, HorizontalAlign::Center);
    if ui.button_styled(
        [card[0] + 60.0, card[1] + 92.0, 220.0, 46.0],
        "RESUME",
        20.0,
        OverlayButtonStyle::accent(Color::srgb_u8(38, 172, 112, 255)),
    ).clicked {
        game.paused = false;
    }
    if ui.button_styled(
        [card[0] + 60.0, card[1] + 154.0, 220.0, 46.0],
        "QUIT",
        20.0,
        OverlayButtonStyle::accent(Color::srgb_u8(204, 72, 72, 255)),
    ).clicked {
        game.quit = true;
    }
}

// World aiming & shooting gated automatically:
if !ui.consumed_pointer() && input.is_mouse_button_pressed(MouseButton::Left) {
    game.fire_weapon();
}
```

- **UI choice (`OverlayUi` vs `WidgetTree`):** Use `OverlayUi` for quick HUDs, meters, and pause/title overlays. Use `UiScreen` / `WidgetTree` + `dark_theme_stylesheet()` when you need text inputs, keyboard focus/Tab navigation, checkboxes, or scrollable lists.

### Retained UI Screens (`UiScreen` / `WidgetTree` + `dark_theme_stylesheet`)

For richer forms, settings menus, text fields, toggles, and scrollable lists, build once with `UiScreen` (or `UiBuilder::new(&mut tree)` + `dark_theme_stylesheet()`) and drive routing, layout, and painting in one line per tick:

```rust
use gamorama5000_engine::{Key, MouseButton, UiScreen};

// Setup (once, with `features = ["builtin-font"]`; or `UiScreen::with_dark_theme(font, fonts)`):
let mut screen = UiScreen::with_builtin_dark()?;
let mut name_field = None;
let mut invert_toggle = None;
let mut apply_btn = None;
let mut back_btn = None;

screen.build().card_sized("settings", 380.0, 270.0, |ui| {
    ui.title("Settings");
    ui.label("Callsign");
    name_field = Some(ui.text_field("name", "Pilot", 32));
    invert_toggle = Some(ui.checkbox("invert", "Invert Y-Axis", false));
    ui.row("actions", |ui| {
        apply_btn = Some(ui.primary_button("apply", "Apply"));
        back_btn = Some(ui.button("back", "Back"));
    });
});
let (name_field, invert_toggle, apply_btn, back_btn) =
    (name_field.unwrap(), invert_toggle.unwrap(), apply_btn.unwrap(), back_btn.unwrap());

// Per tick (use `update_and_draw_interactive(frame, input, window)` in native apps for IME/clipboard):
let ui_report = screen.update_and_draw(frame, input);
if ui_report.was_activated(apply_btn) {
    let callsign = screen.field_text(name_field).unwrap_or("");
    let invert_y = screen.is_checked(invert_toggle);
    game.apply_settings(callsign, invert_y);
}
if ui_report.was_activated(back_btn) {
    game.show_settings = false;
}
if !ui_report.consumed_pointer && input.is_mouse_button_pressed(MouseButton::Left) {
    game.fire_weapon();
}
if !ui_report.consumed_keyboard && input.is_key_down(Key::W) {
    game.move_forward();
}
```

- Built-in GCSS classes in `DARK_THEME_GCSS` / `dark_theme_stylesheet()`: `.scrim`, `.card`, `.panel`, `.column`, `.row`, `.title`, `.label`, `.subtitle`, `.btn`, `.btn-primary`, `.btn-danger`, `.field`, `.toggle` (`checkbox`), `.scroll-list`, `.list-item`. `:root` uses `pointer-events: none` so clicks outside floating cards pass through to the world; wrap a card in `ui.scrim("modal", |ui| { ... })` or call `screen.set_modal(Some(card))` to block all background clicks.
- Callers managing `WidgetTree` and `WidgetPainter` directly can use `UiBuilder::new(&mut tree)` and `tree.drive_presentation(frame, input, &mut painter)`.

### Sprites (Shared Native & Headless Pattern)

Use `AppBuilder::try_with_textures` (accepts any `Display` error such as `Box<dyn Error>`) to share one startup initializer across native windows and headless captures:

```rust
use gamorama5000_engine::{AppBuilder, HeadlessRenderer, TextureFilter, WindowConfig, presentation::PresentationConfig};

let builder = AppBuilder::new(WindowConfig { title: "Sprites".into(), width: 640, height: 360 })
    .presentation(PresentationConfig::default())
    .try_with_textures(|textures| -> Result<_, Box<dyn std::error::Error>> {
        let hero = textures.create_rgba8([2, 2], &[255; 16], TextureFilter::Nearest)?;
        Ok(hero)
    });
// Native:   builder.run_interactive(update)?;
// Headless: let mut renderer = HeadlessRenderer::new()?;
//           let mut app = builder.build_headless_with_renderer(&mut renderer, update)?;
```

- `HeadlessRenderer::texture_registry()` is idempotent—calling it multiple times reuses the same `TextureStore` and preserves earlier `TextureHandle`s. If using `build_headless` + manual registration on `renderer.texture_registry()?`, call `app.bind_textures(&renderer)` before stepping.

### Spritesheets, UV Regions, & `Flipbook` Animation

Slice any atlas texture with `SpriteSheet::grid`, step animations deterministically with `Flipbook`, and mirror facing direction with `.with_flip_x(...)` (zero texture duplication):

```rust
use gamorama5000_engine::{Color, Flipbook, SpriteSheet};

let sheet = SpriteSheet::grid(atlas_tex, 4, 2).expect("valid 4x2 grid");
let mut walk = Flipbook::from_range(0..4, 10.0, true).expect("valid flipbook");

// Inside update(state, dt, input, frame):
walk.advance(dt.as_secs_f64());
if let Some(region) = walk.current_region(&sheet) {
    let facing_left = state.vel_x < 0.0;
    frame.world().draw_sprite_region(
        sheet.texture(),
        region.with_flip_x(facing_left),
        [state.x - 16.0, state.y - 16.0, 32.0, 32.0],
        Color::WHITE,
    );
}
```

- Use `draw_sprite_region_rotated(tex, region, dest, radians, tint)` to rotate a sprite around `dest`'s center without manually pushing `set_transform`. Non-looping flipbooks (`looping = false`) clamp to the final frame and report `flipbook.is_finished()`.

### AI Sprite Authoring Kit (`PixelSprite` & `SpriteCanvas`)

Author crisp pixel-art spritesheets or smooth layered emblems in CPU memory and upload in one line (zero manual RGBA byte loops):

```rust
use gamorama5000_engine::{
    Color, Flipbook, PixelSprite, SpriteCanvas, SpriteImage, SpriteSheet, TextureFilter,
};

let hull = Color::rgba(0.2, 0.8, 0.95, 1.0);
let flame = Color::rgba(1.0, 0.55, 0.1, 1.0);
let outline = Color::rgba(0.05, 0.06, 0.08, 1.0);
let pal = [('H', hull), ('F', flame)];

// Author only the left half; mirror_x + 1px padded outline + horizontal strip:
let f0 = PixelSprite::parse_mirrored_x(&pal, &[".H", "HH", "HF"])?.with_outline(outline);
let f1 = PixelSprite::parse_mirrored_x(&pal, &[".H", "HH", "H."])?.with_outline(outline);
let strip = SpriteImage::pack_strip(&[f0, f1]).expect("matching frame sizes");
let ship_tex = strip.upload(textures, TextureFilter::Nearest)?;
let ship_sheet = SpriteSheet::grid(ship_tex, 2, 1).expect("2x1 strip");
let mut thrust_anim = Flipbook::from_range(0..2, 12.0, true).expect("flipbook");

// Smooth vector-style icon baked to texture:
let mut canvas = SpriteCanvas::new(32, 32).expect("32x32");
canvas.fill_rounded_rect(2.0, 2.0, 28.0, 28.0, 6.0, Color::rgba(0.15, 0.2, 0.3, 1.0));
canvas.fill_circle(16.0, 16.0, 8.0, Color::rgba(1.0, 0.8, 0.2, 1.0));
canvas.stroke_circle(16.0, 16.0, 10.0, 2.0, Color::WHITE);
let badge_tex = canvas.into_image().upload(textures, TextureFilter::Linear)?;
```

- External PNG cleanup: load via `SpriteImage::from_decoded_png(&decode_png(bytes)?)` (`asset-png` feature), call `img.flood_fill_transparent_from_corners(tolerance)` to strip solid backgrounds, and `img.trim_transparent()` to crop empty margins.

### Procedural Retro SFX & Headless-Safe Audio

Synthesize crisp deterministic retro SFX with `SfxSpec` (available even under `--no-default-features`), and pair with `AudioSystem::new_or_silent()` / `AudioSystem::new_silent()` (under the `audio` feature) so native runs play sound and headless tests run cleanly with zero `Option<AudioSystem>` boilerplate:

```rust
use gamorama5000_engine::SfxSpec;
#[cfg(feature = "audio")]
use gamorama5000_engine::audio::{AudioSystem, PlayOptions};

// Presets: SfxSpec::laser(), jump(), hit(), explosion(), pickup(), ui_click()
// Custom:  SfxSpec { waveform: Waveform::Sawtooth, ..SfxSpec::laser() }
#[cfg(feature = "audio")]
{
    let mut audio = AudioSystem::new_or_silent()?; // headless tests: AudioSystem::new_silent()?
    let laser = audio.load_sfx(&SfxSpec::laser())?;
    let hit = audio.load_sfx(&SfxSpec::hit())?;
    let _ = audio.play(laser, PlayOptions::default());
    let _ = audio.play(hit, PlayOptions { gain: 0.7, pan: -0.3, ..PlayOptions::default() });
    audio.poll(); // call once per tick to reclaim finished voices
}
```

- `SfxSpec::synthesize_pcm(44_100)` produces mono `Vec<i16>` and `SfxSpec::encode_wav(44_100)` produces standard RIFF/WAVE bytes (also accepted by `audio.load_wav_bytes(&wav, SoundClass::Effect)`).

### 2D Particle Bursts (`ParticleSystem2d`)

Emit bounded, deterministic radial or directional particle bursts with zero external dependencies:

```rust
use gamorama5000_engine::{Color, ParticleBurstConfig, ParticleSystem2d};

let mut particles = ParticleSystem2d::new(256, 1337);
particles.emit_burst([0.0, 0.0], &ParticleBurstConfig::explosion());
particles.emit_burst([24.0, -8.0], &ParticleBurstConfig::sparks(Color::rgba(0.3, 0.9, 1.0, 1.0)));

// Inside update(state, dt, input, frame):
particles.update(dt.as_secs_f64());
let mut world = frame.world();
particles.draw(&mut world);
```

- Presets: `ParticleBurstConfig::explosion()`, `ParticleBurstConfig::sparks(color)`, `ParticleBurstConfig::puff(color)`. Set `angle_min`/`angle_max` to a narrow cone for thrusters or directional impact sparks.

## 4. Headless Testing & Visual Verification Loop

Drive deterministic gameplay without a window using `build_headless` + `InputScript`, then opt into GPU rendering and PNG export via `HeadlessRenderer` + `capture_frame` (enable feature `asset-png` for `to_png_bytes` / `save_png`):

```rust
use gamorama5000_engine::{
    AppBuilder, Color, HeadlessRenderer, InputScript, Key, MouseButton, WindowConfig,
    presentation::PresentationConfig,
};

let script = InputScript::new()
    .key_hold(0, 30, Key::D)
    .mouse_click(35, 160.0, 90.0, MouseButton::Left);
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

- `build_headless` / `run_headless` are pure CPU (no window, no GPU) and reject `.with_textures(...)` / `.try_with_textures(...)`; use `build_headless_with_renderer(&mut renderer, update)` when testing sprite-backed apps. Use `InputScript::mouse_click(tick, x, y, button)` to click overlay buttons in one step.

### Headless Replay Recording (`ReplayRecorder` & `tools/replay-scrubber.html`)

Record deterministic physics trajectories, raycasts, collision/CCD/sensor events, and scalar telemetry during headless tests, then scrub frame-by-frame offline in `tools/replay-scrubber.html` (enable `features = ["scene-json"]` to export JSON):

```rust
use gamorama5000_engine::{ReplayEvent, ReplayRecorder};

let mut recorder = ReplayRecorder::new("Boss Arena Test", 60);
for tick in 0..120_u64 {
    world.step()?;
    recorder.record_world(tick, &world); // or: recorder.record_runtime(tick, &runtime);
    recorder.record_ray(origin, hit_pos, did_hit, "aim_ray");
    recorder.record_metric("score", game.score as f64);
    if scored {
        recorder.record_event(ReplayEvent::Custom {
            kind: "score".into(),
            message: "+100 Hit".into(),
            position: Some(hit_pos),
        });
    }
}
let trace = recorder.finish();
#[cfg(feature = "scene-json")]
trace.write_json_file("target/replay.json")?;
// Drag-and-drop `target/replay.json` into `tools/replay-scrubber.html` (100% offline).
```

## 5. Declarative `scene/json` (Bidirectional)

Requires Cargo feature `scene-json`. Import `JsonMap`, `JsonNumber`, and `JsonValue` directly from `gamorama5000_engine::scene::json` (no direct `serde_json` dependency needed). Register custom components with `SceneCodecs::register_bidirectional` and the engine physics schema with `register_json_body_codec`:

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
          "collider": {
            "shape": "circle", "radius": 0.45, "restitution": 0.95,
            "sensor": true, "continuous_sensor": true, "user_data": 9001
          }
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

- **Load & run (`PhysicsRuntime2d`):** `parse_json(bytes, limits)` (or `read_json(path, limits)`) → `let mut scene = instantiate_physics(&doc, &codecs, PhysicsSceneConfig::default())?;`. `scene.runtime_mut()` returns `&mut PhysicsRuntime2d`, which manages ECS + physics together:
  - Step fixed simulation: `runtime.update(dt, false, |_inputs| Ok(()))?;`
  - Query shapes/rays: `runtime.queries().ray(...)` / `runtime.queries().shape_overlap(...)`
  - Spawn/despawn coupled entity+body: `let (entity, body) = runtime.spawn_bound(desc, collider)?;` and `runtime.despawn(entity)?;`
  - Read/update `u64` tags directly: `runtime.body_user_data(body)?`, `runtime.set_body_user_data(body, tag)?`, `runtime.collider_user_data(col)?`, `runtime.set_collider_user_data(col, tag)?`.
- **Save live state:** `encode_physics_json_scene(&scene, &codecs, SceneLimits::default())` (or `codecs.encode_instance(&scene_instance, limits)` for pure ECS) → `encode_json(&doc, limits)` (pretty, sorted keys) or `encode_json_compact(&doc, limits)` (compact, sorted keys) → `write_json(path, &doc, limits)`.
- **Single physics payload:** `decode_json_body(&value)` ↔ `encode_json_body(&authored)`; `AuthoredBody2d::from_world(world, body_id)` snapshots live bodies/colliders + `user_data` + `continuous_sensor` (set `"sensor": true, "continuous_sensor": true` on a collider to auto-enable continuous sensor observation during `instantiate_physics`).
- **Visual `scene/json` inspection & editing:** Open `tools/scene-inspector.html` directly in any modern browser (100% offline, zero dependencies) to drag-and-drop, inspect, validate, reposition, and re-export `scene/json` v1 levels (including `tools/sample_arena.json`), preserving all custom game components untouched.

## 6. Common Pitfalls

- **Feature flags (`crates/engine/Cargo.toml`):** Default build (`--no-default-features`) has zero optional crates. Enable features explicitly as needed: `asset-png` (singular! for PNG decode & `CapturedFrame::save_png`), `scene-json`, `text`, `builtin-font` (enables `text` + embedded Noto Sans Regular), `audio`, `audio-files`, `profiling`.
- **Update rate vs. physics cadence:** `AppBuilder::update_rate_hz` rounds up (`div_ceil`, so 60 Hz = `16_666_667 ns`), guaranteeing a 60 Hz `PhysicsRuntime2d` steps on tick 0; for fast projectiles or tight collisions, `StepConfig2d { frequency_hz: 120, .. }` gives two sub-steps per 60 Hz frame.
- **Coordinate conventions:**
  - `PhysicsWorld2d`: meters, **Y-up**, CCW radians.
  - `PresentationFrame::world()` with default `LegacyLogical` + camera `[0, 0]`: world `(0, 0)` maps to the **viewport center**, logical pixels, **Y-down** (`PresentationScale2d` flips Y and angle when reading physics poses).
  - `PresentationFrame::overlay()` and `Draw2d` (`LegacyMode`): top-left `(0, 0)` to `(width, height)` logical pixels, **Y-down**.
- **Always use `AppBuilder`:** The 12 `run*` functions are compatibility wrappers only and omit combinations (`start` + `update_rate_hz` + `build_headless`).
- **Keep `user_data` in `u64`:** Both body and collider `user_data` default to `0` when omitted in Rust or JSON; use non-zero constants/bitfields to distinguish gameplay roles in contact callbacks without parallel hash maps.
