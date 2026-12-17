# Native Studio and retained UI

From the repository root on a desktop with a supported graphics adapter:

```powershell
cargo run --locked --release -p gamorama5000-sandbox --features text -- --studio
cargo run --locked --release -p gamorama5000-sandbox --features text -- --ui-lab --watch
```

The first launch is maximized. Use `--windowed` for a restored window and `--ui-scale=1.25` to adjust controls independently of the camera. The scale range is 0.75 to 2.0. Both programs accept `--watch` and `--trace`. Tracing includes document data, input and timing. Use fixtures when sharing logs. Set `GAMORAMA_STUDIO_STYLES` to a copy of the palette and component directory for GCSS experiments.

## Finding scenes

In Edit, press Ctrl+O or Ctrl+Shift+S outside a field. On Windows, **System...** launches Open or Save As and **Folder...** chooses a directory. Cancelling the system dialog returns to the browser. Escape closes the browser. For manual entry, type a relative or absolute .scene path in the bottom field and press Enter. Studio shows one **Replace** confirmation when the selected Save As destination already exists. Choosing a file to open still prompts for unsaved edits.

Choose **Samples** and double-click a scene to try it without typing a path. A single click selects a row. Use Up for the parent, Find for filename or title, arrows to move between rows and Enter to activate. Backspace on a row goes up. Use the page buttons or wheel. On narrow layouts the wheel scrolls the panel when needed. **+ Star** saves the current folder under Favorites. Recent lists successful file operations. To save a copy, enter a new filename in the path or system dialog.

The browser keeps the last directory, 16 recent paths and 32 favorite directories beside the workspace preferences in a separate .browser file. These are plain local paths. Clear this file with Studio closed to forget them. No list travels with a scene. A moved item can fail to open. Pick a reachable folder or Samples and retry. Metadata is an advisory header preview. The full validator runs on Open.

## A first scene

1. In Edit, drag either ramp with Move. Release in the viewport to commit. A dashed outline shows the preview. Select **Scene > Add > Dynamic circle**, then click in clear space above a ramp. Escape cancels placement.
2. Choose **Object**, edit the name and press Enter. Change mass or radius with Enter. Switch on CCD and click Apply. Use **Save as** and enter a writable file such as `target/example.scene` from the repository root.
3. Choose **Play**. Debug opens with live measurements. Click a moving body, pause and step. Try the upward impulse on a selected dynamic body. Resume, restart and stop. The modified scene is back at its authored start. Undo reverses the last authoring operation, even if it was saved.
4. Open your file, or try `sandbox/assets/studio/rotor.scene`, `stacks.scene`, `passage.scene`, `bounce.scene` or `pile.scene` from the same folder. New starts with an empty world. Add a static platform and a dynamic box above it for a small independent experiment.

## Controls

| Input | Action |
| --- | --- |
| 0, 1, 2, 3 | Select, Move, Rotate, Resize. Use the tool button or right-click an object for a menu. Shift+F10 works in the focused viewport. |
| Click, Shift-click or Ctrl-click | Select or toggle a member. The last added member is primary. Drag an already selected member to keep the group. Use Select to isolate one. |
| Drag from empty space | Select objects whose complete world-aligned bounds fit in the rectangle. Shift or Ctrl extends selection. Empty click clears it. |
| Ctrl+A, Escape | Select all, clear selection or cancel the current gesture, placement or modal action |
| Scene rows, Up and Down | Select, move between rows and pages. Shift toggles membership. Find filters by name without changing the selection. D, S and K mean dynamic, static and kinematic. |
| F2, Ctrl+D, Delete | Rename the primary, duplicate the group above its bounds or delete selected objects |
| Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z | Undo or redo. Focused fields own text shortcuts. |
| G, grid and angle buttons | Toggle snapping, cycle through 0.125, 0.25, 0.5 and 1 metre grids or 5, 15, 30 and 45 degree increments. Hold Alt to bypass snapping. |
| X or Y during Move | Toggle an axis lock. Move the pointer or release to see the new constraint. |
| Wheel, middle drag, arrows, Home | Zoom around the cursor, pan or restore the camera. Arrows and Home require viewport focus. |
| F, Shift+F | Frame selection or all visible scene geometry with margin. Empty bounds reset the camera. |
| I, divider | Toggle the shared inspector, drag the divider or focus it and use Left and Right. The narrow layout opens it as a drawer. |
| Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S | New, Open, Save, Save As. Choose a row or use the path field and Enter. Escape cancels. |

A gesture computes world-space changes from the original pose. The gold handle marks the center for translation, the long axis for rotation or a corner for resize. The shape is also draggable. Group movement snaps the primary and preserves offsets. Rotation uses the primary center as pivot. Resize changes local half extents symmetrically, with grid steps on full dimensions. Circle radius follows radial motion. Snapping rounds ties away from zero. The group can move or rotate. Resize one member at a time. Inspector properties affect the primary. Numerical rotation uses the group pivot when no object draft is pending.

The editor accepts one history entry per changed gesture. Release outside, synthetic release, resize, lost capture, minimize, Escape or a valid style reload cancels the gesture. Cancellation, rejection and a release without change preserve any prior inspector draft. A successful gesture replaces staged values for the geometry fields it changed and keeps the rest of the draft. Preview overlap is advisory. The final geometry transaction permits surface touching and ignores sensor blockers. A rejected group keeps every original member. Initial placement conservatively requires clear space against solid objects, including touching. Sensors can be placed across solids. File loading supports intentional contacts and overlaps.

Large edits can reach the clearance check limit even when the preview is
clear. If the editor reports this limit, retry with fewer selected
objects where the parts can move separately without blocking each other.
Rejection leaves the document and history intact.

## Authored and runtime state

The persistent value is a title, world settings and a Rust `BTreeMap` of ID to object definition. Iteration visits IDs in deterministic order. Selection holds IDs, with no physics handles. IDs increase within one document activation. Deletion and Undo never make an allocated ID available to a different new object in that activation. New and Open start a new identity scope. Loaded definitions retain their IDs. Allocation resumes above the highest loaded ID. Each world maps IDs to body and collider handles and maps bodies back to IDs.

Edit never advances the authoring world. Play and Restart build fresh temporary worlds from the saved or unsaved committed values. Pause preserves runtime state. Step from Edit starts a paused run and advances once. Each Step is consumed in event order, including multiple actions in a callback. A rejected tick pauses the simulation and reports the engine error. Stop drops that world and any execution pool. There is no runtime bake-back. While playing or paused, use selection, the camera, diagnostics and a runtime-only upward impulse of 3 N s. Stop to edit or use the file toolbar.

The fixed scheduler defaults to 240 Hz, with at most 12 scheduled ticks in one presentation callback. Presentation depends on desktop pacing. Ordinary input runs once per callback batch. Predictions use the independent two-worker, two-queued executor. The header identifies the primary dynamic body or the first dynamic ID, its initial velocity and horizon. The Scene tab cycles 120, 600 and 1,200 ticks. Draft definitions replace committed geometry in the worker fork. Predictions use serial stepping with the same physical settings. No dynamic body means no path. An obsolete ticket is cancelled and results require matching document revision, draft revision and horizon. Replacement, undo, redo and mode changes invalidate prior paths.

## Inspector reference

On Object, Enter commits a name or number. Escape or leaving a numeric field reverts unsubmitted text. The angle slider, material preset, sensor, body type and CCD create drafts. Apply commits them, Cancel edit reverts. When an object draft already exists, Enter stages a numerical edit with it. The angle field then stages the primary object's absolute rotation and continues to display that value when focus moves. Use Apply to commit the draft in one history entry. Apply or cancel before Play or changing selection. World changes commit separately. Unsupported controls are disabled. Static and kinematic mass placeholders have no physical effect.

| Property | Limits and meaning |
| --- | --- |
| Position and rotation | Center coordinates within +/-100,000 m. Numerical rotation in degrees within +/-180. Files store radians within +/- one turn. |
| Circle or box | Radius 0.005 to 100 m. Full box width and height 0.01 to 200 m. Orientation follows the body. |
| Motion | Static, dynamic or kinematic. Linear components within +/-10,000 m/s and angular velocity within +/-10,000 rad/s on moving bodies. |
| Dynamic mass | 0.01 to 10,000 kg subject to engine inertia validation. Debug reports computed inertia. |
| Material | Friction 0 to 4 and restitution 0 to 1. The Bounce button cycles a preset. |
| Sensor and CCD | Sensors observe passages continuously. Physical CCD applies only to dynamic bodies. |
| Gravity, rate | Each component within +/-10,000 m/s2. Frequency 30 to 240 Hz. |
| Solver | 1 to 16 velocity passes, 0 to 3 position passes, warm start switch and four restitution combination policies |
| CCD | Global or causal group advancement, 1 to 32 advances and 0 to 1,000 m minimum travel. Large participation can still reject ticks. |
| Execution | Optional parallel angular geometry and velocity islands. 1 to 24 workers with one using the caller. Threads and extra diagnostics can cost more than serial execution on small scenes. |

Debug shows the current pose, motion, object type, material, inertia, last observed event, most recent successful contact count, last attempted step time, callback interval and run totals. Crosses mark centers. Velocity lines project 0.2 s. Other switches show collider outlines, observed contact witnesses with 0.35 m normal markers, normal impulse at 1 m per N s, CCD impact crosses and connections between dynamic bodies in inspected solver contacts. Contact and impulse overlays require World > Detail. Island links additionally require parallel velocity islands. A tick with no corresponding observations draws no marks. Sensor rectangles use dashed outlines. The engine exposes no Studio sleep indicator. Observation windows can be shorter than one displayed frame.

## Files, history and preferences

A star indicates committed changes compared with the saved document. An inspector draft is tracked separately. Preview geometry is cancelled on close. Runtime changes, selection and workspace preferences stay outside dirty tracking. Save includes a valid pending object draft and keeps history. New, Open and Close offer Save, Discard and Cancel on dirty state. A failed save blocks the pending action. The active file survives failed Open. New and successful Open clear history. History stores up to 128 earlier document values with a combined undo limit of 65,536 object records. Undoing back to saved values clears the star. See the [versioned scene grammar and replacement guarantees](STUDIO_SCENES.md).

The retained inspector has Scene, Object, World and Debug tabs. Scroll inside it to reach later fields. Native DPI converts physical to logical pixels. UI scale changes the controls. Camera zoom is independent and ranges from 0.001 to 2,000 logical pixels per metre. Resizing maintains the world point at viewport center. The OS chooses the monitor and location.

Preferences are written on a close request under `Gamorama5000/studio.prefs` in `LOCALAPPDATA` or `XDG_CONFIG_HOME` when available. Override with `GAMORAMA_STUDIO_PREFS`. They track restore size, maximization, UI scale, theme, panel width and visibility, snapping and increments. Missing or malformed settings fall back to defaults. No absolute desktop position is saved. Preferences are best-effort, independent of scene files.

## Building a tool window

```rust
use gamorama5000_engine::ui::{
    gcss::{Length, Property, Stylesheet},
    tree::{Widget, WidgetId, WidgetTree},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ui = build()?;
    Ok(())
}

fn build() -> Result<(WidgetTree, WidgetId), Box<dyn std::error::Error>> {
    let mut tree = WidgetTree::new();
    let toolbar = tree.add(tree.root(), Widget::new("panel", "tools").class("toolbar"))?;
    let apply = tree.add(toolbar, Widget::new("button", "apply").label("Apply")
        .property(Property::Width(Length::Px(92.0)))?)?;
    tree.stylesheet(Stylesheet::parse("app.gcss",
        b".toolbar { flex-direction: row; gap: 8px; } #apply { height: 32px; }")?)?;
    tree.layout([800.0, 600.0])?;
    // During an application callback, for each ordered input event:
    // if tree.route_scaled(event, design_scale, dpi) == Some(Action::Activate(apply)) {
    //     document.apply_draft();
    // }
    // Recompute changed layout, then painter.paint(&tree, &mut frame.overlay()).
    Ok((tree, apply))
}
```

Application code owns document data and interprets actions. The hierarchy owns widget IDs, parent/child relationships, state-dependent style, capture, modal containment and focus. Draw order and pointer order follow the same tree. A focusable field can use `TextBuffer::handle` and `WidgetPainter::paint_field`; use `field_byte_at` for pointer selection. `NumericControl` owns range, step and committed value. Invalid drafts stay editable until a successful commit. `controls::show` keeps hidden sections alive, and `select_one` selects an exclusive radio or tab. Route overflow, focus loss and native capture loss through the existing ordered input API.

The component laboratory has Controls and Layout tabs. Layout shows measured and constrained boxes and a selectable production widget hierarchy with property, source, specificity, variable and box information. The editor's Inspect mode lets you click to highlight the border box, content box and clip without activating the inspected widget. The lab includes a resizable split, checkbox, radio group, slider, validated magnitude, collapsible multiline notes and a sortable 100,000-item collection. Its 64 reusable row slots map to document keys independent of sort order. Select a widget to see bounds, computed font and padding, matched selectors and the winning background declaration. External rules and the two palettes drive both windows. [GCSS language reference](GCSS.md)

## Layout, drawing and event routing

Each widget's allocated width and height include its padding and border. Margins and the parent gap are outside that box. Percentages resolve against parent content. Flow children use their parent's row or column axis. Explicit absolute bounds are relative to content and participate in clipping and scroll extents. Parent content rectangles intersect down the tree. `WidgetTree::layout` applies dirty cascade and geometry before painting and before routing events that depend on changed rectangles.

| API | Use |
| --- | --- |
| `new`, `root`, `add`, `reparent`, `remove` | Own a tree on the application thread. IDs are copyable references. Lookup returns `None` after removal. |
| `edit`, `set_label`, `stylesheet`, `layout_measured` | Mutate widgets, install validated styles, then update computed style and geometry. Set labels independently of geometry. Invalid inline values are reported at layout. `layout_measured(size, &mut painter)` caches intrinsic border-box sizes for auto-sized labeled widgets. `layout(size)` keeps the legacy estimate-based sizing path. |
| `order`, `bounds`, `clipped`, `hit` | Paint parent before descendants and siblings in insertion order. Hit testing traverses that order in reverse and intersects effective clip rectangles. Rounded widgets also test their own corners. |
| `route_scaled` | Convert native logical coordinates by design scale and physical wheel deltas by both DPI and design scale. Use `route` when the wheel pixels are already in logical units. Activate on valid captured release or first keyboard press. |
| `scroll_by`, `scroll_into_view`, `visible_rows` | Clamp scrolling, reveal focused targets, or map logical data indices to a buffered visible range. Retain application data keys separately from row widget IDs. |
| `set_modal`, `set_focus`, `cancel_capture` | Contain input to a modal subtree, move focus, or recover a cancelled gesture. Applications show the modal, choose initial focus, and close it explicitly. |
| `WidgetPainter::paint`, `paint_widget`, `paint_field` | Record commands in the existing overlay. Use per-widget paint order when composing an editable field or viewport. Glyph clipping adjusts coverage quads and their UVs before transformation. |

Call `route_scaled` once for each ordered event and consume the resulting action before running gameplay bindings for that event. Pointer release on a different target ends capture without activation. Native focus or capture loss cancels a gesture. Handle overflow before applying ordinary events from a damaged batch. Keep application lifecycle requests in the owning window callback. The engine's legacy button and region APIs remain available. An application can adopt the retained tree for a new panel while continuing to use existing presentation and input APIs. [Native input and lifecycle](NATIVE_INPUT_LIFECYCLE.md)

## Text, input and resource bounds

The approved optional text dependency is `unicode-segmentation = 1.13.3`, MIT OR Apache-2.0, with default features disabled. Cursor movement, replacement and deletion use extended grapheme boundaries. IME preedit stays separate from committed text. Ctrl/Cmd+A selects all. C/X/V use the existing platform clipboard and Z/Y use field history. Ctrl/Cmd+Left or Right moves by Unicode word boundaries, and adding Shift extends selection. Ctrl/Cmd+Backspace or Delete removes to the adjacent boundary. Word boundaries use default Unicode segmentation without language dictionaries or custom identifier conventions. A buffer admits up to 64 KiB and 32 undo states. The painter keeps at most 512 measured layouts and uses the existing engine font catalog and glyph atlas. Unsupported script clusters display a question mark while retaining their original UTF-8 in the buffer. Font shaping follows the engine's Latin left-to-right contract. Bidirectional visual cursor movement, full complex-script shaping, OS accessibility exposure and IME candidate-window positioning remain open. [Unicode text segmentation](https://www.unicode.org/reports/tr29/)

## Verification and boundaries

See [STUDIO-004 verification and smoke test](STUDIO_004_ACCEPTANCE.md) and [interaction and performance notes](STUDIO_004.md). See [STUDIO-003 verification and smoke test](STUDIO_003_ACCEPTANCE.md) for release measurements, owner checks and limitations. Historical reports cover the [STUDIO-002 baseline](STUDIO_002_ACCEPTANCE.md) and [STUDIO-001 framework](STUDIO_ACCEPTANCE.md). Their old peg-only workflow and live editing semantics have been superseded.
