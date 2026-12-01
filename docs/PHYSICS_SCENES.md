# Authored physics scenes

## 009B.3B.1 implementation contract

Use the generic scene document and versioned codec system. The engine reserves `gamorama5000.physics_body2d`, version 1. Its typed staging value wraps an existing `BodyDesc2d` and an optional `ColliderDesc2d`. An optional JSON adapter decodes the schema from the existing strict JSON payload model. Application codecs and their authored reference resolver run in the same generic ECS staging pass. A single declaration per entity follows the existing unique component-key and unique codec-type rules.

Transfer the staging ECS world and its existing sorted authored bindings into a candidate physics scene instance. Reuse the same runtime ECS entity for every physical association, consume the staging component, build each body and optional collider through validated production APIs, then bind it using the sole `PhysicsRuntime2d` registry. The scene instance resolves authored IDs against that same runtime ECS world. Failed schemas, reference decoding, construction and association discard the candidate. Applications explicitly activate the completed candidate. Prior handles, tick and authored document survive rejected reloads. Global identity counters and allocator capacities are outside logical rollback.

Runtime property editing forwards mass, complete collider edits, attachment, detachment, explicit teleport, velocity and force through the existing validated physics methods. A shape/material/filter/sensor edit is authoritative as soon as it succeeds. Teleports publish their new pose at the next runtime update, including a zero-tick update. The sandbox obtains collider dimensions and sensor state from the authoritative collider each redraw and uses its ECS-authored appearance and derived pose. It stores no parallel collision geometry or physical simulation.

The sandbox retains one accepted document and one active instance. R stages the retained document and F5 stages a newly read document. A successful replacement preserves pause and camera, resets the scheduler/tick and installs fresh world identities. A rejected load leaves the accepted pair in place. F6 publishes only the retained authored document to a separate output, using synced adjacent temporary-file persistence and an atomic no-overwrite publication for supported filesystems. The optional physics scene mode leaves the other demos independent.

## Version 1 schema

Use `gamorama5000.physics_body2d` with `version: 1` inside the existing version 1 scene envelope. The format-independent API accepts `AuthoredBody2d` through `register_body_codec`. For scenes parsed by the optional `scene-json` feature, call `register_json_body_codec` on the same `SceneCodecs` registry as your gameplay components. Ordinary custom component callbacks keep their reference resolver. Applications supply runtime gravity, tick frequency, presentation scale and catch-up policy in `PhysicsSceneConfig`. They are separate from the body payload schema.

| Property | Meaning and default |
| --- | --- |
| `mode` | Required. `static`, `kinematic`, or `dynamic` |
| `position`, `angle` | Y-up world position in meters and counterclockwise radians. Default `[0, 0]` and `0` |
| `linear_velocity`, `angular_velocity` | m/s and rad/s. Allowed on kinematics and dynamics and default to zero |
| `mass`, `bare_inertia` | kg and kg·m². Required for dynamics. Bare inertia applies without a collider |
| `collider` | Omit for no collider. A centered object with `shape: "circle"` and `radius`, or `shape: "box"` and `half_extents` in meters |
| `friction`, `restitution` inside `collider` | Default `0.6` and `0` |
| `sensor` inside `collider` | Boolean, default `false` |
| `category`, `mask` inside `collider` | Integers `0` through `65535`, default `1` and `65535` |

The codec rejects unknown and contradictory properties, wrong types, explicit `null` colliders and unrecognized modes or shapes. Strict JSON parsing guards duplicate fields and inherited resource limits. The validated production descriptors remain responsible for physical bounds and representability. Decode and physical-construction errors include the authored ID, component key/version and underlying cause. Authored declarations use the same numerical domain as the [production world](PHYSICS_WORLD.md).

```json
{
  "format_version": 1,
  "last_entity_id": 2,
  "entities": [
    {"id": 1, "components": [{"key": "gamorama5000.physics_body2d", "version": 1,
      "data": {"mode": "static", "position": [0, -0.5], "collider": {"shape": "box", "half_extents": [8, 0.5]}}}]},
    {"id": 2, "components": [{"key": "gamorama5000.physics_body2d", "version": 1,
      "data": {"mode": "dynamic", "position": [0, 3], "mass": 1, "bare_inertia": 1,
        "collider": {"shape": "circle", "radius": 0.5, "restitution": 0.8}}}]}
  ]
}
```

The [complete fixture](../sandbox/scenes/physics.json) also contains a moving kinematic platform, dynamic boxes, an outline-only sensor, a colliderless kinematic body and a nonphysical controller that references the platform by authored ID.

## Instantiation and editing

Call `instantiate_physics(&document, &codecs, config)` and use `resolve(id)` for the adopted ECS entity or `body_for(id)` for its currently bound body. The [compiled example](../crates/engine/src/scene/physics.rs) loads a typed authored object and resolves it through its persistent ID. Stage and validate a candidate before replacing the active instance. Its new runtime tokens reject handles from prior active worlds. `PhysicsRuntime2d` still reconciles deferred despawns, cascades entity destruction and supports unbound bodies. The scene mapping can retain a historical authored ID whose entity has since been destroyed. Lookups check liveness.

For a live body, use `set_mass`, `attach_collider`, `detach_collider` and `edit_collider` on the runtime. Read the current collider descriptor with `physics().collider(id)`, replace the desired shape, material, sensor or filter fields, and pass the result to `edit_collider`. The world recomputes inertia and applies its existing revision and warm-start invalidation policies. `inputs()` controls velocity, force and torque. `teleport` explicitly edits the authoritative pose and republishes it at the next successful publication boundary, including a zero-tick update. The sandbox reads live collider dimensions and sensor state at drawing time. Authored appearance components only supply paint and marker settings.

The authored document retains its initial values after stepping and runtime edits. F6 uses `write_json_new`, which shares validation, limits, serialization, flush and sync with `write_json`. Publishing uses an adjacent filesystem hard link to an unused destination and leaves an existing destination byte-for-byte intact. Filesystems without hard-link support return a publication error. The older `write_json` replacement API keeps its established behavior.

## Release construction baseline

```powershell
cargo build --offline --locked --release -p gamorama5000-sandbox --features profiling --example physics_scene_load
& target/release/examples/physics_scene_load.exe 10000
powershell -NoProfile -ExecutionPolicy Bypass -File benchmark/physics_scene/measure.ps1 -Output evidence/009b3b1/new-baseline
python -B benchmark/physics_scene/measure.py evidence/009b3b1 --audit
```

Nine sequential fresh processes used inherited affinity mask 1 and the High Performance power plan on an i9-12900KF, Windows 26300.9974, Rust 1.100.1 with LLVM 23.1.5 and the x86-64 MSVC target. The fixtures were the actual sandbox document and two synthetic populations of separated circles. Each launch built ten fresh scenes. One cold observation and three warm-ups precede six measured builds. The table uses the median of the three launch medians, with parse plus stage calculated per observation. Input bytes were already in memory. The separate schema probe overlaps ECS staging and is excluded from parse plus stage. ECS staging includes generic schema preflight, codec work and entity reconstruction. Association includes initial ECS pose insertion. The staged total also includes initialization, descriptor removal and timing overhead.

| Entities | Parse (ms) | Schema probe (ms) | ECS staging (ms) | Body/collider build (ms) | Association with first pose (ms) | Staged total (ms) | Parse plus stage (ms) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 18 | 0.02800 | 0.00050 | 0.01550 | 0.00360 | 0.00630 | 0.03215 | 0.06630 |
| 1,000 | 1.21785 | 0.01510 | 0.49445 | 0.15090 | 0.27370 | 1.03615 | 2.29445 |
| 10,000 | 12.72630 | 0.26610 | 5.28625 | 1.24035 | 2.67015 | 10.20590 | 23.21020 |

At 10,000 the parse-plus-stage launch medians ranged from 23.20435 to 23.32030 ms. The stage includes 10,000 bodies, colliders and associations. The 18-entity fixture has 17 bodies, 16 colliders and 17 associations. The harness verified counts, owner lookup and initial poses outside each measured section. The launch artifacts verify the executable, measurements and summaries. [Raw construction evidence](../evidence/009b3b1)

| Entities | Input bytes | ECS reserved | Bodies reserved | Colliders reserved | Binding payload reserved |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 18 | 6,258 | 9,344 | 4,736 | 1,344 | 2,592 |
| 1,000 | 191,168 | 197,216 | 151,552 | 86,016 | 133,120 |
| 10,000 | 1,931,350 | 3,146,336 | 2,424,832 | 1,376,256 | 1,327,104 |

Storage values are tracked capacity estimates, excluding allocator overhead, document payloads and the external persistent-to-runtime mapping vector. No simulation tick, rendering, file I/O or app activation follows in the timed staged constructor. Results characterize startup only.

## Windows verification and limits

The authored scene window ran at 1280 × 720 using Vulkan on a GeForce RTX 5070. The captured frames show the blue circle crossing the outline-only sensor, rotating circles and boxes, the moving blue platform and the resting stack. The separate native trace followed the left gold ball down from y=150.3 to 429.2 screen pixels and then back up to y=371.8 at the next captured frame. The capture establishes visible rebound. The headless replay verifies deterministic production poses and the non-solid sensor crossing. [Captured authored scene](../evidence/009b3b1/native-verified) · [Rebound frames and trajectory](../evidence/009b3b1/native-bounce)

The disposable-file smoke verified successful loading, pause, held-N single stepping, reset, an invalid late collider edit preserving all paused client pixels, a valid edit from 0.56 m to 1.10 m visibly enlarging the circle, camera pan/zoom/reset, resize to 1120 × 624, minimize/restore and clean exit. The first save retained the original pose and radius. A second save reported Windows error 183 and preserved the existing output bytes. Successful replacements keep pause and camera, clear the fault latch and start with a fresh scheduler and tick counter. The first probe reached all reload and save checkpoints but its final reset comparison captured too little elapsed motion. Its evidence remains archived. [Native checks and log](../evidence/009b3b1/native-verified/checks.json)

The format describes initial bodies, centered colliders and ordinary ECS components. 009B.3B.2 tracks collision and sensor events and queries the active authoritative runtime. A newly activated scene starts with empty event history. Runtime snapshots, body-kind changes, interpolation and editor tooling remain deferred. Candidate staging may temporarily coexist in memory with the active instance. [Events and spatial queries](PHYSICS_INTERACTION.md)
