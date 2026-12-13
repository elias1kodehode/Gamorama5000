# Native Studio and retained UI

From the repository root on a desktop with a supported graphics adapter:

```powershell
cargo run --locked --release -p gamorama5000-sandbox --features text -- --studio
cargo run --locked --release -p gamorama5000-sandbox --features text -- --ui-lab --watch
```

Studio starts maximized. Use `--studio --windowed` to start at a 1280 × 720 logical restore size, or `--studio --ui-scale=1.25` to increase control and text size. The accepted UI scale range is 0.75–2.0. Both modes accept `--watch` for external GCSS and `--trace` for verification. The editor trace includes typed scene names, counters, tick counts and callback stage times. Use fixture documents when collecting trace files. Set `GAMORAMA_STUDIO_STYLES` to a directory containing the supplied palette and component files to work on disposable copies.

## Workspace and window placement

The editor lays out the toolbar, viewport, inspector and status strip against the current client dimensions. The toolbar wraps on narrow clients. Drag the divider to resize the inspector or focus it and use Left and Right. Scroll within the inspector to reach controls below the fold. Hide or reopen it from the toolbar or with `I` when a text field is out of focus. At narrow widths the inspector opens as a drawer over the viewport. Hiding it reveals the entire viewport again.

The workspace uses three independent quantities. Native DPI converts physical pixels to client-logical pixels. The optional UI scale sets control and text sizes within those logical pixels. Camera zoom sets logical pixels per world metre in both axes. Ordinary resizing moves the pixel anchor of the camera to the new viewport centre while preserving the world point at that centre and zoom. The world therefore shows more or less area without distortion. Cursor-centred zoom preserves the world point under the pointer. Resizing during a captured gesture abandons the preview while leaving the live world and history intact.

Startup and restore placement are owned by the native window manager. Studio stores no window rectangle across launches. On each launch, Windows chooses the display and maximized work area. A future saved-placement implementation should retain logical restore dimensions separately from maximized state, use a monitor-relative location, and revalidate the full title bar and a useful portion of the client against the current work areas before applying a saved rectangle. If a previous display disappears, the window should fall back to a current work area. There is no saved absolute coordinate in the current launch path that can strand Studio on a disconnected display.

## Editing a physics scene

Select a peg in the scene list or viewport. Drag the peg with Move, Rotate or Resize selected. While held, the solid shape shows the committed geometry and a dashed outline shows the proposed geometry. The status shows clearance feedback. Release inside the viewport to validate and commit the final geometry. An accepted gesture creates one undo entry and reports the applied operation. A rejected edit retains the committed geometry and identifies the blocking object when available. A click without movement creates no edit.

| Input | Action |
| --- | --- |
| Tool dropdown or `1`, `2`, `3` | Move, Rotate, Resize |
| Right-click a peg, or Shift+F10 on the focused viewport | Open the tool context menu |
| Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z | Undo or redo scene changes. A focused text field handles its own editing shortcuts. |
| Escape | Cancel a held gesture, dismiss an open menu, or cancel a numerical-field draft |
| Wheel over viewport | Zoom around the pointer |
| Arrows or Home in the viewport | Pan or restore the camera |
| Enter in the numerical angle field | Validate and commit a complete angle between −180° and 180° |
| Apply / Cancel edit | Commit or discard explicit inspector drafts such as names and material settings |

The angle field keeps incomplete or invalid input while focused. Escape or departure from the field restores the committed value. Changes to the name remain explicit drafts so a close request preserves them. A viewport gesture commits geometry independently of those property drafts. Focus or capture loss, cancellation, minimize, resize, accepted GCSS reload during a drag, and release outside the viewport abandon the draft. A synthetic release cannot commit a gesture. Preview clearance is advisory. The final public physics transaction reruns clearance against the current live world.

The editor owns stable document IDs. Its lookup table maps each surviving peg to live body and collider handles. Add and Remove update the world and history together. Next pair navigates larger scenes. The last peg is protected. Undo and Redo restore definitions through inverse edits, preserving the simulation clock and marble. A clearance rejection keeps the history cursor in place. History holds 128 accepted edits. An undone deletion creates fresh physics handles for the same document ID.

Run, pause, single-step and relaunch operate independently of editing. The scheduler advances the live world at 240 Hz. Each ordered input batch is routed once per application callback before physics stepping. Predictions start from a fixed launch snapshot in a worker-owned fork. Workers rebuild the draft peg definitions, remap the marble, and sample 600 steps (2.5 s). Scene revision, draft revision and horizon determine which result the editor may display. The editor clears obsolete paths and reports calculation, draft or committed results, and failures independently of edit feedback. Closing with unsaved definitions or a draft opens a modal confirmation. Keep editing preserves the current draft.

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

The approved optional text dependency is `unicode-segmentation = 1.13.3`, MIT OR Apache-2.0, with default features disabled. Cursor movement, replacement and deletion use extended grapheme boundaries. IME preedit stays separate from committed text. Ctrl/Cmd+A selects all. C/X/V use the existing platform clipboard and Z/Y use field history. Ctrl/Cmd+Left or Right moves by Unicode word boundaries, and adding Shift extends selection. Ctrl/Cmd+Backspace or Delete removes to the adjacent boundary. Word boundaries use default Unicode segmentation without language dictionaries or custom identifier conventions. A buffer admits up to 64 KiB and 32 undo states. The painter keeps at most 512 measured layouts and uses the existing engine font catalog and glyph atlas. Unsupported script clusters display a question mark while retaining their original UTF-8 in the buffer. Font shaping follows the engine's Latin left-to-right contract. Bidirectional visual cursor movement, full complex-script shaping, OS accessibility exposure, word navigation and IME candidate-window positioning remain open. [Unicode text segmentation](https://www.unicode.org/reports/tr29/)

## Owner smoke test

1. Rotate both pegs in the viewport. Watch the solid geometry stay fixed under the dashed preview until release. Check successful feedback, then use Ctrl+Z and Ctrl+Y while the live clock runs.
2. Move one peg into the other and release. Check the overlap reason and unchanged history. Cancel with Escape, release outside the viewport and switch focus away during a drag. Resize successfully with the Resize tool.
3. Enter a complete numerical angle, commit with Enter, and exercise incomplete input and Escape. Rename a peg with combining text and emoji. Close twice, Keep editing, and check the retained name. Reopen and discard to exit.
4. Pause, Step, Relaunch, zoom and pick the same object. Move rapidly while predictions run and check that the displayed path matches the current revision.
5. Use an explicitly authorized fixture clipboard to test copy, cut, paste, Unicode and multiline editing. Check IME preedit and candidate selection on physical hardware.
6. Change tools through dropdown, context menu and keyboard. Open Layout in the lab, inspect a widget, use the scrollbar and return to Controls. Check row selection, numbers, notes and scroll state. Drag outside the scrollbar track.
7. Resize and maximize both applications at different native DPI scales. In Studio, shrink the viewport, drag the inspector divider, reveal its last controls by scrolling, and hide/reopen it. Confirm the world-space point at the viewport centre and the zoom survive the resize. Launch with `--ui-scale=1.25` and compare control sizes. Add a 16px radius and 2px border to the button styles and increase the font to 20px. Inspect the border and content boxes of Add, Remove and Next pair.
8. Save valid and malformed external GCSS with Watch enabled. Check selection, text and history. Save a valid layout change during capture and verify the gesture cancels.

## Current boundaries

The editor authors static rectangular pegs in one in-memory scene with a dynamic marble. It has no scene-file save/load, general asset hierarchy or multi-object selection. The lab exercises retained rows, sorting, a disclosure, split, tabs, draggable scrollbar and a widget hierarchy. The popup API supports flat menus and reusable context invocation. General hierarchical data/tree-grid widgets, nested menus, searchable commands, temporary inspector style overrides and accessibility adapters require further work. Studio and the lab reflow their panels. Studio uses a drawer in narrow windows. The native window manager owns restore placement and cross-session placement is deferred. Intrinsic sizing covers labels at their natural unwrapped size. Width-dependent wrapped sizing and container intrinsic aggregation are deferred. Hardware IME, physical trackpad and mixed-monitor checks require owner testing. Reproduction commands, measured stage costs and machine-specific limitations are recorded in the review archive. [STUDIO-002 acceptance audit](STUDIO_002_ACCEPTANCE.md) and [STUDIO-001 baseline audit](STUDIO_ACCEPTANCE.md)
