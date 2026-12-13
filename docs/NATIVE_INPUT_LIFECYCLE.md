# Native input and application lifecycle

The baseline is `e36c70c530d1da8e19588844f395083261aa35e5` on
`feature/physics-materials-and-impulses`. The engine retains winit
0.30.13, existing callback signatures, and its presentation and
physics timing policies. The former runner exposed held keys and
pointer buttons, edge queries and an inside-client logical cursor.
It ignored repeats, scrolling, text and ordinary close callbacks.

## Input state and delivery

The event loop observes native messages on its window-owning thread.
Before one application update, it mutates persistent state and
appends ordered transient events. During the update, use
`InputState::events()` for ordered interactions and the usual queries
for current held state, modifiers, coordinates and focus. Each
callback sees its own batch. Redraws and physics ticks do not
consume, duplicate or defer that batch. The input state remains
available to every existing runner callback.

The application update cadence remains independent of the fixed
physics scheduler. Handle UI, text and camera interactions in the
application update while physics is paused. To drive a deterministic
simulation, translate relevant native observations into game commands
once per update. Store pending commands in an application-owned
bounded queue. Drain them once when a fixed tick admits them, and
decide whether a pause retains, clears or rejects those commands.
Replay the recorded commands independently of operating-system
arrival and dispatch timing.

The event batch retains up to 256 records, with 32 slots reserved for
focus, capture, window and close notifications. Consecutive pointer
moves can coalesce without crossing a key, button, wheel or text
record. Text is limited to 32 KiB of retained UTF-8 per update.
Oversized or excess text records are rejected whole. If the
lifecycle reserve fills, the newest lifecycle notification displaces
an ordinary record first, then the oldest retained lifecycle
notification. `diagnostics()` reports dropped items and the class of
loss, retained text bytes, queue high water, capacity and coalesced
moves. Held state, focus and pending close are maintained even when
events overflow. The buffer allocates on first use and reuses its
capacity. Ordinary input starts no worker.

## Keyboard and text

`Key` uses supported physical positions. The operating system's
text event represents the current layout. Repeats produce
`KeyTransition::Repeated` without another initial press. Separate
left and right Shift, Control, Alt and Super keys remain queryable.
`ModifiersChanged` and the modifier snapshot on a key, pointer or
wheel event expose aggregate native state. AltGr can appear as
Control+Alt. System-reserved shortcuts may go directly to the window
manager.

Enable text entry with `WindowControl::set_text_input_enabled`.
The request applies after the callback and native IME is enabled
while the window is focused. A focus loss clears in-progress
composition. On refocus the text request can resume. Existing text
control content stays application-owned.

`TextCommitted` carries a valid Rust UTF-8 string independently of
physical key events. The reducer ignores the printable counterparts
of Control and Super shortcuts. It accepts native composition
commits and strips control characters from ordinary text, including
Backspace, Tab and Return. Handle those operations through key
transitions. `TextComposition` reports preedit with optional UTF-8 byte
offsets, and `set_ime_cursor_area` offers the platform a candidate
anchor in client-logical coordinates. Full IME candidate selection
and international IME behavior were not verified on this host.
[Winit WindowEvent](https://docs.rs/winit/0.30.13/winit/event/enum.WindowEvent.html)
[Winit Window::set_ime_allowed](https://docs.rs/winit/0.30.13/winit/window/struct.Window.html#method.set_ime_allowed)

| Path | Verification |
| --- | --- |
| ASCII and Norwegian letters | Delivered through native Windows input injection. |
| Supplementary Unicode scalar in one native key message sequence | 🚀 arrived as a single commit from a grouped Windows UTF-16 message sequence. |
| Split and malformed UTF-16 | The Windows bridge pairs units across VK_PACKET messages. Native injection delivered both supplementary scalars once. The decoder reported two malformed units and still emitted the next ASCII letter. |
| Dead keys and IME commits | Layout-provider text and winit IME events are forwarded. Physical dead keys and candidate interaction require owner smoke testing. |
| Display | The lab displays available glyphs and code points. It substitutes a question mark in the drawing only if the font lacks a glyph. |

## Pointer, scrolling, and coordinates

`PointerLocation` includes signed physical client pixels and the
corresponding logical client coordinates. Both use the top-left
client origin. Positive X is right and positive Y is down.
`WindowState::metrics()` returns the same conversion reference as
presentation when the client has a usable size. The legacy
`cursor_position()` still exposes inside-client logical positions
only. The new pointer API also reports outside positions during
native dragging. A move, DPI change, resize, or focus transition
can invalidate a previously observed pointer before another event
provides an updated sample. Do not transform a stale wheel location
through an unrelated presentation.

`WheelEvent` retains every admitted scroll displacement in order.
Lines and pixels are distinct. The axes are horizontal and vertical.
Positive values are left and up. On Windows the native message
value is normalized by 120 per conventional notch. Fractional
increments remain fractional. A pixel delta represents physical
pixels. Use separate sensitivity settings for the two unit families.
The Windows bridge converts the signed screen position attached to
each wheel message into physical client coordinates at receipt,
using the window's current DPI. The matched location is
`AtMessage`. If the sideband does not have a matching location,
`LastMotion` identifies the most recent client motion and may be
absent. An exact position can differ from the last mouse move.
[Winit MouseScrollDelta](https://docs.rs/winit/0.30.13/winit/event/enum.MouseScrollDelta.html)

Windows winit begins an implicit capture with button presses and
releases it on the last button release. The Windows bridge observes
capture theft and unexpected loss through `WM_CAPTURECHANGED`, and
detects normal button release separately. Programmatic cancellation
releases owned native capture after the callback, clears interaction
state and produces synthetic button releases on the next update.
Another window's capture is left to its owner. Other platforms
can deliver window and pointer events through winit. The Windows
capture behavior and its exact wheel coordinates are platform-specific.
[Winit Windows event-loop source](https://docs.rs/winit/0.30.13/src/winit/platform_impl/windows/event_loop.rs.html)

When focus is lost, the engine clears modifiers, held keys and
buttons, composition and the last pointer position. Each held
control receives a synthetic release tagged with the applicable
`InputOrigin`. Focus and pointer-leave are distinct. Windows also
reports top-level activation separately through `WindowChange::Activated`
and `WindowState::active`. Losing activation and losing keyboard focus
can arrive as separate observations.

The lab uses the wheel-associated logical point to keep a world
point fixed across zoom. Its central equation is
`new_origin = world_under_pointer - client_offset / new_zoom`.
For a world rendered through the engine's viewport camera, choose
the appropriate `ViewportMapping` for the point before adjusting
that camera. Use the same physical-to-logical scale for pointer and
overlay coordinates.

```rust
use gamorama5000_engine::{InputEvent, InputState, WheelDelta, WheelPosition};

fn zoom(events: &InputState, view: &mut [f64; 2], scale: &mut f64) {
    for event in events.events() {
        let InputEvent::Wheel(wheel) = event else { continue; };
        let Some(WheelPosition::AtMessage(at) | WheelPosition::LastMotion(at)) =
            wheel.position else { continue; };
        if !at.in_client { continue; }
        let units = match wheel.delta {
            WheelDelta::Lines(delta) => 0.13 * delta[1],
            WheelDelta::Pixels(delta) => 0.006 * delta[1],
        };
        let next = (*scale * units.exp()).clamp(0.35, 5.0);
        for (origin, local) in view.iter_mut().zip(at.logical.0) {
            *origin += local / *scale - local / next;
        }
        *scale = next;
    }
}
```

## Window and shutdown

Window notifications expose physical client dimensions, scale,
movement, maximize, minimize and occlusion observations. Client
dimensions are physical pixels. Initial configuration uses logical
units. The renderer already gates redraws while the native client
is unavailable and configures a resized surface only when it
presents. The game update keeps running on its normal timer while
minimized. The application decides whether to continue simulating.
Winit 0.30 initializes this Windows process with per-monitor DPI
awareness. Coordinate tests cover fractional DPI conversion. Actual
monitor-to-monitor DPI transitions require a multi-monitor setup.

The opt-in interactive runner delivers an ordinary native close
request to the next application update. By default it accepts that
request after the callback. `defer_close` keeps the same pending ID
across updates, `cancel_close` dismisses it, and `request_exit`
finishes the run after the callback. A repeated native request
increments the attempt counter on the same pending ID. Keeping a
modal confirmation open neither blocks native event processing nor
discards the pending decision. Existing runners still exit directly
on close.

```rust,no_run
use gamorama5000_engine::{InputEvent, Key, WindowConfig, run_presented_interactive};

let mut name = String::new();
let mut dragging = false;
run_presented_interactive(
    WindowConfig { title: "Editor".into(), width: 960, height: 640 },
    Default::default(),
    |_, input, _, window| {
        if input.is_key_pressed(Key::F2) {
            window.set_text_input_enabled(true);
        }
        for event in input.events() {
            if let InputEvent::TextCommitted(text) = event {
                name.push_str(text);
            }
        }
        if input.is_mouse_button_pressed(gamorama5000_engine::MouseButton::Left) {
            dragging = true;
        }
        if input.is_mouse_button_released(gamorama5000_engine::MouseButton::Left)
            || input.focus_lost() {
            dragging = false;
        }
        if dragging && input.is_key_pressed(Key::Escape) {
            window.cancel_pointer_drag();
            dragging = false;
        }
        if window.close_request().is_some() {
            if input.is_key_pressed(Key::F9) {
                // Finish saving application-owned state before requesting exit.
                window.request_exit();
            } else if input.is_key_pressed(Key::F10) {
                window.cancel_close();
            } else {
                window.defer_close();
            }
        }
    },
)?;
# Ok::<(), gamorama5000_engine::ApplicationError>(())
```

An accepted ordinary request returns from the event loop. The
application state and callbacks drop before the renderer and
window handles. Application-owned physics or prediction pools
retain their existing cooperative join semantics. Users can cancel
and join background work during a deferred close. The runner does
not interrupt arbitrary callbacks, and operating-system termination
does not go through the confirmation policy. Actual native
destruction ends callbacks rather than attempting a draw.

## Clipboard

`WindowControl::read_clipboard_text` returns `Ok(None)` for an empty
Windows clipboard and `Ok(Some(""))` for a copied empty string.
Missing Unicode format, temporary contention, malformed text and
system failures have separate errors. The implementation follows
Windows text-format negotiation. It accepts up to 1 MiB of UTF-16
including the terminator and rejects interior NULs when writing.
Callers decide what to copy and how to handle pasted text. The
interactive runner performs no clipboard polling. Platforms without
the Windows provider return `ClipboardError::Unsupported`.
[Windows clipboard operations](https://learn.microsoft.com/en-us/windows/win32/dataxchg/using-the-clipboard)

```rust
use gamorama5000_engine::{ClipboardError, InputState, Key, WindowControl};

fn edit(input: &InputState, window: &WindowControl<'_>, name: &mut String) -> Result<(), ClipboardError> {
    if input.is_key_pressed(Key::F7) {
        window.write_clipboard_text(name)?;
    }
    if input.is_key_pressed(Key::F8) && let Some(text) = window.read_clipboard_text()? {
        name.push_str(&text);
    }
    Ok(())
}
```

## Windows boundary and ownership

All production unsafe code for this work is in
`crates/engine/src/application/native/windows.rs`. The owner approved
the Windows-only direct dependency on `windows-sys` 0.52.0, already
present in the lockfile. The package permits MIT or Apache-2.0.
The dependency manifest and feature tree record the enabled Win32
features. The Windows station APIs are enabled for verification only.
[windows-sys package manifest](https://docs.rs/crate/windows-sys/0.52.0/source/Cargo.toml.orig)

| Boundary | Invariant |
| --- | --- |
| Subclass installation and removal | Installation checks that the current thread owns the winit HWND. The registration owns one native `Rc` reference and the non-Send Rust wrapper owns another. Removal uses the exact installed procedure and identifier. Ordinary exit detaches before dropping the window. If the wrapper still exists at `WM_NCDESTROY`, the callback detaches while a temporary `Rc` protects that invocation. |
| Callback forwarding | Native code observes only the approved messages and calls the next procedure with their original arguments. No borrowed queue cell crosses an OS call that could re-enter the callback. Each message uses bounded staging and the application drains it on the owning thread. |
| Wheel coordinates | The live HWND and initialized `POINT` and `RECT` are borrowed only for their calls. Signed message coordinates, client size and DPI form one observation. Winit still delivers the wheel event, including the modifier snapshot. A bounded FIFO matches one corresponding location. |
| Capture release | `GetCapture` checks the current thread and window before release. The release guard distinguishes deliberate release and last-button release from capture theft. The engine never acquires another window's capture through the public API. |
| UTF-16 and IME | Normal Windows character messages are decoded once after forwarding. Winit delivers physical keys, preedit and IME commits. When winit handles a native IME result, the already delivered character message is suppressed. Malformed halves are counted, discarded and reset on focus loss or deactivation of text entry. |
| Clipboard allocation and transfer | Allocation and lock guards free only application-owned memory and unlock each successful lock. A set operation transfers ownership only on Windows success. Reader locks are scoped to the open clipboard and borrowed handles are never freed. |
| Clipboard reads | The operating system copies at most the size of the locked clipboard allocation from the current process to an initialized Rust buffer. Rust never reads foreign allocation padding through a typed reference. The bounded copy is validated for its NUL terminator and UTF-16 scalar values. |

[Microsoft subclass helpers](https://learn.microsoft.com/en-us/windows/win32/controls/subclassing-overview)
[WM_CHAR UTF-16 semantics](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-char)
[Win32 memory-copy contract](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-readprocessmemory)

Windows denied creation of an isolated test window station on this
host. The guarded interactive test can start from a confirmed empty
clipboard or use replace mode with explicit owner permission. It checks
the clipboard generation under lock before each operation and confirms
native clipboard ownership before accepting the generation after a
fixture write closes. The release test passed in replace mode and used
a second test writer to verify that the stale guard could neither read
nor change the subsequent clipboard. Each fixture's cleanup is guarded
by its own generation. [Clipboard sequence numbers](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboardsequencenumber)

## Platform support

| Configuration | Input and lifecycle | Native extensions and verification |
| --- | --- | --- |
| Windows with the winit runner | Ordered input, window state, text activation and opt-in close control | Exact wheel coordinates, Unicode packet decoding, activation, capture notifications and text clipboard. Release lab, Windows fixtures and hardware checklist are recorded separately. |
| Other winit native backends | Backend-provided wheel, key, pointer, text, focus and window observations through the same interface | Wheel position can use the last motion. Independent Win32 activation and capture notifications are unavailable. Text clipboard returns `Unsupported`. Native runtime verification is Windows-only. |
| Headless build | Standalone input state and deterministic simulation remain usable | The window and clipboard require a native runner. Headless regression tests passed. |

## Laboratory, verification and handover

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --native-input --trace
python -B benchmark/verify_native_input.py gates
python -B sandbox/tools/capture_native_input.py --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe
python -B sandbox/tools/capture_native_input.py --stress --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe
python -B sandbox/tools/capture_native_input.py --rotor-fit --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe
python -B sandbox/tools/verify_private_clipboard.py
python -B benchmark/verify_native_input.py replay
python -B benchmark/verify_native_input.py performance
python -B benchmark/verify_native_input.py rendering
python -B benchmark/verify_native_input.py report
```

The lab invocation covers the focus and UTF-16 recovery checks. To record
an additional focus trace alongside an earlier lab capture, rerun it with
`--out evidence/native-input-lifecycle/focus-validation` before running the
report. If the private station launch is denied, clear the interactive
clipboard before explicitly running the guarded `--interactive empty`
fixture. It briefly writes a sample and clears it afterward.

### Owner smoke test

- Press F1 to pause physics. Scroll over the canvas and check that the world point under the cursor stays fixed. Try fractional vertical and horizontal motion with a precision trackpad. Press F12 to advance one physics step while input remains responsive.
- Press F2, F3 and F4 to try object dragging, rectangle selection and freehand selection. Drag past the client edge and release. Start another drag and press Escape while still holding the button. Switch window focus while dragging and check that no button or selection remains held.
- Press F5 and type æ, ø and å using the physical Norwegian layout. Try uppercase input, a dead-key sequence, and active composition with an installed IME. Confirm candidate selection, cancel a composition, then type another letter. Compare the displayed code points if the font substitutes a missing glyph.
- With a sample name selected for testing, press F7 to copy the field and F8 to paste into the active field. Press F6 to test decimal input and Backspace. Copying intentionally replaces the clipboard contents.
- Resize, minimize and restore. Move the window between displays with different DPI and compare reported client size and scale with the drag and wheel anchor. Check that focus loss clears held input and composition.
- Request close from the title bar, then press F10 to cancel. Request close again, press F11 to defer it and press F9 to exit. The trace should end with `native-input,exit,ok=true`.

The release capture tool injects input through Windows into a real engine
window and records the application's observations. The Rust native tests
use actual HWNDs and Win32 capture and subclass operations. Physical
input, mixed-DPI displays and installed IME candidate interaction remain
owner smoke tests. Other winit targets retain the portable interface,
with no native clipboard provider and position fallback for wheel events.
Host verification used Windows.

Raw reducer measurements, native traces, screenshots, overflow results
and alternating rendering trials are summarized in
`evidence/native-input-lifecycle/comparison.md`.

The previous solver lab's rotational grid now fits its fixture
dimensions in the viewport. This changes the lab camera projection
only. Physics, scene counts and benchmark settings are preserved.

For the next UI assignment, consume the ordered batch once per
update, keep widget focus distinct from window focus, and anchor
interaction to the frame mapping used to present it. Track selection,
grapheme boundaries, editing actions and any undo or paste policy in
the control layer.

Suggested commit message is `Add ordered native input and managed window lifecycle`.

## Studio integration

The safe WindowControl::choose_path API uses an owned, synchronous picker on Windows. Cancel capture before opening. On return the first real button message can restore a missing pointer location even without motion. See [dialog ownership and verification](STUDIO_004.md#windows-dialog-safety).
