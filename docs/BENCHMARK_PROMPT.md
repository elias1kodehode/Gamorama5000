Build a playable vertical slice of **Scrapyard Skirmish** (a scrolling top-down 2D physics arena game) in this standalone Rust project to benchmark `gamorama5000-engine` from a cold start.

## Setup & Guardrails
- Read `../Gamorama5000/docs/AI_GAME_GUIDE.md` first and build the game using ONLY `gamorama5000_engine`'s public API.
- Add `gamorama5000-engine` to `Cargo.toml` as a local path dependency:
  `gamorama5000-engine = { path = "../Gamorama5000/crates/engine", features = ["scene-json", "asset-png", "text"] }`
- Do NOT modify anything inside `../Gamorama5000/`. Do NOT copy `Cargo.lock` from `../Gamorama5000/` (cold-start dependency resolution is part of the benchmark).
- Do not add other external dependencies or introduce `unsafe` code.
- Do not commit without owner approval.
- All checks (`cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`) must pass with zero warnings.

## Part 1 — Required Gameplay & Engine Systems
Structure the crate cleanly (`src/lib.rs` + `src/main.rs` + `assets/arena.json`) so the exact same game logic runs natively (`cargo run`) and headlessly:
1. **Declarative Arena (`assets/arena.json` via `scene/json`):**
   - Author an arena larger than the viewport (e.g. `1600x1200` world inside a `960x640` window) with outer walls, interior obstacles/pillars, and pickup/hazard sensor zones using `gamorama5000.physics_body2d` and distinct `u64` `user_data` tags, plus a custom bidirectional component via `JsonMap`.
2. **Camera Follow & Mouse Aiming (World Space):**
   - Smoothly follow the player rover/mech with `Camera2d` clamped to arena bounds.
   - Convert the live mouse cursor into world coordinates (`PresentationFrame::pointer()` / `Camera2d::screen_to_world`) so the player's turret and reticle track the mouse accurately even while the camera moves.
   - Use `world.queries().ray(...)` to draw a real-time laser sightline from the player toward the aim cursor that stops on walls or enemies.
3. **Keyboard Controls, Physics & Dynamic Entity Churn:**
   - `WASD` / Arrow keys drive the player's dynamic rigid body with snappy acceleration/damping; `Space` triggers a short physics dash impulse.
   - `Left Click` fires fast dynamic projectiles (with `CcdConfig2d` enabled) toward the aimed world position.
   - Spawn waves of physics drones/targets that take knockback impulses on hit, flash, and despawn when destroyed (exercising repeated dynamic spawn/despawn and `user_data` cleanup).
   - Include at least one area-effect mechanic using `world.queries().shape_overlap(...)` or `region(...)` (e.g., an explosive crate or dash shockwave) and a continuous pickup/hazard sensor (`sensor_observation_batches()`).
4. **Sprites & `TextureRegistry`:**
   - Procedurally generate at least 2 crisp RGBA sprites in memory (e.g., player hull + enemy drone or pickup icon) and register them via `TextureRegistry` (working both natively via `with_textures` and headlessly via `HeadlessRenderer::texture_registry()` + `bind_textures`).
5. **Clickable Overlay Menus & Input Isolation (`overlay()`):**
   - Render a clean screen-space HUD (score, health, wave, ammo/dash) and clickable menu states: **Title Screen** (`PLAY`, `QUIT`), **Pause Overlay** (`Esc` -> `RESUME`, `RESTART`), and **Game Over** (`RESTART`).
   - Clicking a UI button in overlay space MUST NOT also fire a projectile in the world.

## Part 2 — Headless Verification & Single-Shot PNG Capture (`evidence/bench/`)
1. Add automated headless integration tests (`AppBuilder::build_headless` + `InputScript`) verifying:
   - `assets/arena.json` loads and round-trips cleanly through `scene/json` (including `user_data` and custom components).
   - Clicking the `PLAY` button via scripted cursor move + mouse click transitions from Title to Playing without firing a stray shot.
   - Driving `WASD`, moving the mouse, and clicking fires a projectile along the aimed world vector, moves the camera to follow the player, registers a `world.queries().ray(...)` hit, destroys an enemy (dynamic despawn), and produces deterministic results across two runs.
   - Clicking `RESUME` / `RESTART` in the pause/game-over overlay works reliably.
2. Using `HeadlessRenderer::new()` + `texture_registry()` + `bind_textures()` + **single-shot** `app.capture_frame(&mut renderer)` (NO multi-frame glyph warm-up loops!), save at least 4 PNGs into `evidence/bench/frames/`:
   - `01_title_menu.png` (Title screen with crisp text & clickable buttons)
   - `02_combat_aim.png` (Scrolling camera offset from origin, sprites visible, laser sight raycast, projectile in flight, HUD readable)
   - `03_pause_menu.png` (Pause overlay centered cleanly over gameplay)
   - `04_action_impact.png` (Post-impact/explosion overlap or score update)
   Inspect every PNG to verify no truncated glyphs, no inverted Y-axis aiming, and sprites render cleanly.

## Part 3 — Benchmark Scorecard & API Friction Report (`evidence/bench/report.md`)
1. Verify with zero warnings:
   - `cargo fmt -- --check`
   - `cargo clippy --all-targets -- -D warnings`
   - `cargo test`
2. Write `evidence/bench/report.md` with:
   - **Benchmark Scorecard:**
     - Cold-start `cargo check` / `cargo test` without manual lockfile or engine hacks: Pass/Fail
     - Single-shot PNG text & sprite capture on first `capture_frame()`: Pass/Fail
     - Total API Friction items found: `<count>`
     - Headless tests passed / failed
   - **How to Run & Controls**
   - **Visual Verification Summary** (what each PNG shows)
   - **API Friction Log:** Honest, prioritized list of every rough edge, missing convenience, confusing API, or doc gap encountered in `gamorama5000-engine` or `AI_GAME_GUIDE.md`.
3. End your response with a clean Git commit message.