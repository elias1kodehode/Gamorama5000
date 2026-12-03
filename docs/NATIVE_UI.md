# Minimal native UI

Enable the engine's `text` feature to use `gamorama5000_engine::ui`. The
application owns its font catalog, layouts, screen, game state, actions and
one `UiState` per configured window. The UI composes existing overlay
primitives and text. Layouts remain shareable and immutable, and the
normal renderer owns coverage and GPU resources.

## Rectangles, scaling and drawing

`UiRect::new([left, top, width, height])` accepts finite, representable
client-logical bounds. Y increases down. Left and top edges are inclusive.
Right and bottom edges are exclusive. Zero extents have no hit area.
Uniform insets saturate at the midpoint of each axis. Use `UiRect::window`
for the full client, or `UiRect::content` with a viewport mapping for the
continuous world content converted from physical pixels to logical units.
Either can anchor a UI rectangle. A button may sit in a bar.

`UiScale::place` applies the application scale to the requested design-unit
size and offset once. Use the same scale with `UiPainter` for text, padding
and borders. Hit testing and panel drawing use the resulting logical
rectangle directly. OS DPI stays in the existing presentation and text
paths. World camera motion has no effect on UI anchors.

`label_at` draws from a logical top-left origin. `label_in` aligns the
layout's advance box. Ink can overhang or extend beyond the container.
Labels have no rectangle clipping, wrapping or ellipsis. Panels compose
background and optional inward border. Button labels center inside an
inset. Paint returns typed placement, geometry or text submission errors.
A text submission error can leave an already submitted button background.

## One update

1. Choose the screen and modal policy and calculate the logical rectangles.
2. Call `state.begin(screen_id, modal)`. Register buttons and optional
   blocking rectangles back to front, matching visual order. Keep button
   IDs stable across updates and unique within the current registration.
3. Resolve once with `registration.resolve(frame, input)`. Read button
   responses and use `world_available(index)` before applying world picking
   to a transition in the original event slice.
4. Paint the resolved scene in the same order with `UiPainter`. Apply
   application actions and use the resulting screen and controls at the
   next update. Keep resolver and drawing paired even on redraws where
   the screen is unchanged.

A primary press goes to the frontmost enabled button or explicit blocker
at that event's captured logical position. Disabled buttons are ineligible.
A captured button activates on release inside its own rectangle. Dragging
outside hides the pressed state and keeps ownership. A release outside or
with invalid capture is consumed without activation. The latest cursor
position drives visual hover only. Activation counts preserve multiple
complete pairs per button in one update. The result carries no callbacks.

Modal registration blocks world events across the whole client. Nonmodal
blocking regions consume presses inside. A consumed primary press keeps
its release out of world routing, including after cancellation. Secondary
button presses can reach the world only outside modal and blocking regions.
Their releases reach the world only if the matching world press was
recorded and survived cancellation. Applications use the routing result
for world actions and retain authoritative held-state access through
`InputState`. The closing click belongs to the old modal.

## Validity and limits

The state compares the ordered region definitions and the screen ID at
each update. It discards pending interaction when focus was lost, events
overflowed, required event positions or snapshots are absent, generations
conflict, or the captured control disappears or becomes disabled. A layout,
screen, or metrics change cancels the old interaction and requires a newer
successful presentation before accepting events. A batch containing an
ambiguous event is fully consumed. A repeated resolve in the same update
reports no actions. This is a conservative stability check and keeps no
historical widget geometry. Keep each `UiState` scoped to the same window.

Both transient region lists hold at most 128 records. They reuse storage
and retain only IDs, flags and logical bounds. Up to 64 forwarded secondary
presses and the single primary owner are tracked. Duplicate IDs or excess
registration leave the rejected record out and suppress actions for that
update. `reset` invalidates the previous layout while retaining the
current update stamp and consuming a pending primary release. Existing
text frame budgets apply to labels and buttons.

## Application-owned menu

```rust
use gamorama5000_engine::{Color, InputState};
use gamorama5000_engine::presentation::PresentationFrame;
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextLayout, TextStyle, VerticalAlign};
use gamorama5000_engine::ui::{ButtonId, ButtonStyle, UiPainter, UiRect, UiScale, UiState};

fn make_label(fonts: &mut Fonts, face: FontHandle)
    -> Result<TextLayout, gamorama5000_engine::text::LayoutError>
{
    fonts.layout(face, "Start", TextStyle {
        size: 18.0, line_align: HorizontalAlign::Center,
    })
}

fn menu(state: &mut UiState, input: &InputState, frame: &mut PresentationFrame,
    title: &TextLayout, button: &TextLayout, style: ButtonStyle)
    -> Result<bool, Box<dyn std::error::Error>>
{
    let mut registration = state.begin(1, true);
    let Some(window) = frame.metrics().and_then(UiRect::window) else {
        registration.resolve(frame, input);
        return Ok(false);
    };
    let scale = UiScale::ONE;
    let Some(rect) = UiScale::label_size(button, style.padding).and_then(|size|
        scale.place(window, size, [0.0, 36.0], HorizontalAlign::Center, VerticalAlign::Middle))
    else {
        registration.resolve(frame, input);
        return Ok(false);
    };
    let id = ButtonId(1);
    let registered = registration.button(id, rect, true);
    let routed = registration.resolve(frame, input);
    registered?;
    let response = routed.button(id).expect("registered button");
    let mut painter = UiPainter::new(frame.overlay(), scale);
    painter.label_at(title, [20.0, 16.0], Color::WHITE)?;
    painter.button(response, button, style)?;
    Ok(response.activations > 0)
}
```

## Owner smoke test

```powershell
cargo run --locked --offline --release -p gamorama5000-sandbox --features text -- --ui-demo
```

1. Hold **Start**, drag outside and release. The screen should stay in
   place. Click **Start** to begin.
2. Click in the arena to place a marker and increment **World clicks**.
   Arrow keys pan the arena while the HUD stays in place.
3. Open **Shop**. On a wide client the button sits in the right bar. Click
   outside the panel and try the locked shield. The world count should
   stay fixed. Buy the boost and check the new balance and disabled state.
4. Click **Close** and check that its release did not reach the arena.
   Toggle **UI scale**, resize to a moderate client size, and use
   **End run** and **Restart**.

The demo uses the approved Noto Sans fixture and static layouts for fixed
labels. It rebuilds numeric text when the displayed value changes. Very
small clients can crop the fixed-size demo panels at the window edge.
The application can choose smaller or differently placed rectangles.
The UI scope ends at labels, panels, buttons and pointer routing.
