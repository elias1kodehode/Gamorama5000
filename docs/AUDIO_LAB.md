# Interactive audio laboratory

The laboratory compares spatial models, tests left/right delivery, and exercises production mixer and resource behavior. The owner heard working playback in 010B.2 and 010B.3 on a laptop and found positional direction somewhat hard to distinguish. The laboratory makes that observation testable on the same source material. It starts quietly with no active voices and a master gain of 0.15.

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio-lab --strict-audio
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio-lab --disabled-audio
```

Omit the policy flag to use the sandbox's native-with-disabled-fallback policy. The `audio` feature alone supports all four modes and the generated channel probes. The WAV probe needs `audio-files` and uses the existing original fixture through `AssetRoot`. The lab reads it relative to the build-time sandbox asset directory and checks a repeat load against the asset cache.

## Controls

| Mode | Keys | Action |
| --- | --- | --- |
| All | F1, F2, F3, R | Cycle Spatial → Stereo → Resources → Physics, print help, print a full snapshot, or reset the active mode. |
| All | 1/2/3, J/K, H | Select master/effects/music, adjust its requested gain by 0.05, or toggle mute. |
| Spatial | W/A/S/D, Q/E, arrows | Move or turn the listener, or move the emitter. The listener's short line shows its right direction. |
| Spatial | Tab, V, C | Toggle the emitter's two-meter orbit, cycle the pan model, or cycle the attenuation curve. |
| Spatial | Z/U, 5/6 | Decrease/increase audible range or near radius. |
| Spatial | F/G, T/Y, I/O | Decrease/increase source base gain, per-voice gain scale, or playback rate. |
| Spatial | 7/8/9, 0 | Force full-left, center, or full-right pan. Press 0 to restore model pan. V also clears the override. |
| Spatial | L, Enter, P, Backspace | Start or toggle looping, request the same source as a one-shot, pause/resume the main voice, or stop local voices. |
| Stereo | 4/5/6, 7/9, F4, Backspace | Play left-only/centered-mono/right-only content, hard-panned mono, or the WAV probe. Backspace stops and clears the queue. |
| Resources | F/G, T/Y | Fill the effects/music group, or attempt one additional effect/music voice. |
| Resources | Tab, Space, U, B, Backspace | Select an active effect, pause/resume it, unload the shared effect asset, register missing bank assets, or stop the bank. |
| Physics | W/A/S/D, Q/E, P, R | Move/turn the listener, pause the simulation, or reset the fixture. |
| Spatial and Physics | M, B, N, Space, X | Start a music loop or one-shot when idle, crossfade, pause/resume music, or stop it. |

Mode changes stop local voices and clear the stereo queue. Entering Stereo or Resources also stops global music to isolate their signals. Stereo waits until occupied slots reach zero before playing a probe. A new request replaces the single queued request. Resets preserve mix settings and any global music. Spatial reset restores [0, 0] for the listener, right along positive X, [2, 0] for the source, an eight-meter range, a three-meter near radius, linear attenuation, and production range-relative pan. Resources reset stops the bank and replaces its asset handles. Physics reset builds a fresh production runtime. Uncommitted ticks produce no sound, and rejected, persistent, or retained deliveries are not retried. The lab reuses the spatial demo's contact-delivery code and uses fixed impact and sensor gains. [Physics event contract](PHYSICS_INTERACTION.md#using-contact-events)

## Controlled spatial comparison

Positions and distances use the physics convention of meters and Y up. Window size changes only the drawing projection. The listener triangle, emitter diamond and range ring are distinct shapes. The gold gain bar and pan dot show target values before master/group mixing.

With displacement `d`, distance `D = length(d)`, audible range `R`, near radius `N`, and unit listener right direction `r`, the three pan models are:

| Model | Formula before clamping to [−1, 1] | Behavior |
| --- | --- | --- |
| Range (A) | `dot(d, r) / R` | The exact production calculation. Near-center sources have modest pan even at a strong side bearing. |
| Direction (B) | `dot(d, r) / D` | Fixed bearing has fixed pan. Returned pan is zero at coincidence, with a possible abrupt change very close to the listener. |
| Near (C) | `dot(d, r) / max(D, N)` | Matches B at and beyond the near radius, fades continuously to center as distance approaches zero. |

`N` is positive and adjustable from 0.5 through 8 meters. At reset the pan values are 0.250, 1.000 and 0.667, with the same calculated voice gain of 0.600. At the range edge A allows strong pan while the linear gain approaches zero. This is one plausible contributor to the owner's listening observation. The lab neither selects nor installs a new production pan model.

`t = clamp(1 - D/R, 0, 1)`. Linear uses `t`, Squared uses `t²`, and Smoothstep uses `t²(3−2t)`. Gain is this result times the original source base and the per-voice gain scale. All panning models use the selected curve and the same source samples. Pan and attenuation can be changed independently during a loop. Updates use original gain settings each time. Spatial one-shots at the digital-silence floor are skipped in the lab. An already playing silent loop retains its voice. These are stereo comparisons, with no surround positioning.

## Stereo probes and mixed playback

Keys 4, 5 and 6 use the same generated 420 Hz, 400 ms signal at amplitude 0.07. Left/right PCM inserts a literal zero in the other source channel and uses a centered backend pan. Centered mono repeats the same content in both channels. Keys 7 and 9 send that mono asset through the backend's hard pan. These tests distinguish source-channel content from panning. Kira's pan law can make the surviving hard-panned channel louder than one-channel PCM. F4 loads the original stereo WAV with different frequencies per channel. The two large indicators in Stereo show the expected channels of the last request. They are not meters.

Music uses the existing generated phrases and application-side crossfade. In Spatial, play the emitter and music together. Select Music or Effects and mute it, then change its remembered gain. F3 prints requested group values and backend-observed transport snapshots separately. A mute preserves transport progression. Actual physical amplitude, speaker mapping, and headphone behavior depend on the listening setup.

## Resource and health diagnostics

The bottom occupancy rows show 30 effect slots and two music slots using authoritative engine counts. The meter includes stopped and paused voices until their backend ownership is released. F3 and resource actions print live/retired sounds, retained decoded PCM bytes, occupied/controllable voices and each group's occupied count. A gold outlined square marks retained retired assets. Parallel bars indicate an observed voice pause or a paused physics fixture. A cross marks disabled audio. A slash on a mixer bar marks requested mute.

1. Enter Resources. Press F and G to reach 30 effects plus two music voices. T and Y attempt another request. Each class uses one shared immutable fixture and each voice runs at a gain of 0.025, with the same quiet 0.07 amplitude source.
2. Tab selects an effect. Space pauses it without releasing its slot. Press U while voices remain live to invalidate their shared effect asset handle. Its decoded bytes remain charged while retired. B can register a replacement separately.
3. Press Backspace to stop the bank. Wait for `Lab poll reclaimed` and compare the retained bytes and occupied counts. Maintenance collects both tracks without a new play request.

`Native` confirms initialization. F3 separates observed availability, typed worker state, renderer release and confirmed teardown from requested settings, observed voice transport and stream diagnostics. Changes in native health are printed once per new snapshot. A gold outline diamond indicates a known unavailable native snapshot, and the neutral cross indicates disabled audio. A lack of errors cannot establish continued output. The Windows endpoint probe reported 44,100 Hz, eight channels and a supported 441-frame buffer. The lab did not re-query endpoint configuration or observe physical speaker routing. [Health states and removable endpoint procedure](AUDIO_BACKEND_HEALTH.md)

## Owner listening on desktop and laptop

1. Start with low device volume and headphones, then repeat with built-in or desktop speakers. Record endpoint, operating system spatial/enhancement settings and which physical channel is heard. In Stereo use 4/5/6 first, then 7/9 and F4. If the PCM probes already mix across sides, document that before comparing the models.
2. Return to Spatial and press R, then L. Leave the positions and curve fixed. Cycle V between A, B and C. Compare near, medium and far bearings with equal gain settings. Use Tab for a constant two-meter orbit and Q/E to change the listener direction. Try near coincidence with B and C, and try C at different near radii. If using C to cycle attenuation, record the curve separately from the pan model.
3. Repeat at a fixed audible level on both machines. Check group mute, unmute after a gain change, music crossfade and quiet resource saturation. Note which model makes direction easiest to distinguish and where it sounds unnatural or abrupt. The new models have not been evaluated by the owner.

The Windows smoke tests cover submitted and observed state, visible UI changes, and resource accounting. Device-free engine capture verifies numerical stereo. No hardware latency, surround mapping, driver recovery, or physical listening result is claimed for 010C. [Native logs and screenshots](../evidence/010c/native-lab) · [Review handoff](../REVIEW.md)
