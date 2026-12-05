# Presentation laboratory

```powershell
cargo run --locked --release -p gamorama5000-sandbox --features text -- --presentation-lab --redraw-hz 120
```

Choose 30, 60, 120 or 240 Hz at startup. The independent redraw scheduler
owns the rate for the lifetime of the window. The HUD shows the request,
observed successful application-side presentations and the separate 60 Hz
simulation setting. The render rate does not measure monitor scanout.

## Controls

| Key | Action |
| --- | --- |
| Left click | Select a dynamic body with the authoritative point query, or activate the UI after an eligible release |
| Arrows | Pan the world camera and turn off following |
| Q / E | Zoom out / in |
| F / C | Follow the selected body / restore the camera |
| 1 / 2 / 3 | Direct / fixed 400 x 300 / fixed 800 x 600 |
| V | Cycle Fit, Fixed Height and Legacy Logical with Direct |
| L / J | Toggle Nearest and Linear / toggle continuous and integer placement |
| I | Toggle Latest and Interpolated pose sampling |
| Space / N | Pause or resume / commit one tick while paused |
| S | Switch between normal and half-speed elapsed-time admission |
| B / X | Spawn a circle / spawn a rectangle |
| G / T / Delete | Apply an upward impulse / teleport / remove the selection |
| R | Open the scene reset confirmation |
| Enter / Escape | Confirm / cancel the modal |
| Alt+F4 | Close the native window |

The settings rail exposes the same choices with buttons. Dim controls
are unavailable in the current mode. Select Fit on Direct before asking
for a fixed target. Linear composite sampling uses continuous placement.
Integer placement uses nearest sampling. A window too small for the
selected integer target skips presentation. **1** opens Direct again,
and **2** chooses the smaller target when it fits. Keyboard updates
continue when the renderer skips an image. A reset removes the failed
scene and starts a fresh scheduler at tick zero. It retains the user's
camera, rendering and speed preferences.

## Application integration

Build `Scene` from a single `PhysicsRuntime2d`. Its small actor list owns
entity and body handles and drawing choices. Runtime bindings own pose
history, physics bodies and colliders. `spawn_bound`, `teleport` and
`despawn` keep those relationships coherent. The laboratory caps dynamic
bodies at 48, uses four static/kinematic bodies, culls actors outside its
authored bounds and replaces a scene transactionally. The impulse control
adds a bounded `J/m` to linear velocity through `TickInputs::set_velocity`.

Load the approved Noto Sans face and create the generated 16 x 16 RGBA
marker once during initialization. Retain static `TextLayout` values and
replace diagnostic layouts only when their contents change. Scene resets
retain the font, sprite and text UI. The arena orders primitives, sprites
and world layouts in the same world stream, then paints a separate
native-density overlay. Direct and fixed modes share the mapping contract
and use the published content bounds for picking.

Run the split update and draw loop with `run_presented_with_redraw`.
Register stable UI IDs and blockers for the current logical layout,
resolve once against the presentation-aware input events, and copy the
small button responses for later painting. Route an unclaimed world
press through `PointerButtonEvent::pick`, which carries the event's own
presentation snapshot. Convert presentation units (40 per meter, Y down)
to the physics units (meters, Y up) once and query the current physics
world. The HUD shows physical and sampled poses for comparison. A
physics query can differ from the interpolated silhouette.

Apply gameplay actions and admit elapsed time in the update. The runtime
captures pose endpoints at committed ticks. Read new contact batches only
when the latest update reports their delivery. Pause, modal and reset
updates do not accumulate elapsed time for later admission. A failed tick
preserves the committed state and latches its typed error and attempted
tick. Continue rendering and allow explicit reset.

In the read-only draw callback sample the desired pose mode, optionally
center the camera on the sampled pose, and record the world and native
overlay. Repeated draws can paint the same UI response without replaying
an interaction. Published mappings refer to the last successful
application-side presentation. The native world panel is the full
client. The authored arena is a rectangle inside the world. The HUD
reports the panel and actual content bounds separately, including the
bars left by Fit and integer placement. An application-defined native
panel requires a future configured presentation API decision.

For a first game integration, start with one runtime, one configured
view and a bounded set of bound entities. Load shared textures and
labels during initialization. Process UI then world presses in update,
apply edits, and step the fixed scheduler. In draw, submit sampled
world sprites and a separate native HUD. Add fixed rendering and camera
follow after checking the published coordinates with a known point.

[Viewport and input](NATIVE_VIEWPORT_PRESENTATION.md) ·
[Text](TEXT_RENDERING_ARCHITECTURE.md) · [Native UI](NATIVE_UI.md) ·
[Fixed world rendering](OFFSCREEN_WORLD_RENDERING.md) ·
[Pose interpolation](RENDER_INTERPOLATION.md) ·
[Windows reproduction](../experiments/native-presentation-lab/README.md)
