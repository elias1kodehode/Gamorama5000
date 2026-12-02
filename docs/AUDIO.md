# Production audio foundation

`gamorama5000_engine::audio` is available with `audio`. It provides reusable PCM, independent voices, fixed effects and music groups, and listener-relative stereo playback. `audio-files` adds synchronous WAV and Ogg Vorbis loading through the existing `AssetRoot` and `AssetPath` APIs. Both features are opt-in and independent of graphics initialization and `asset-png`. The sandbox forwards both features.

## Startup and playback

`AudioSystem::open()` opens the default native device without creating a window or GPU. Device initialization may block. A strict application propagates the typed error. An optional-audio application can log it once and construct `AudioSystem::disabled()`. Disabled mode still registers, decodes, caches and unloads assets. Playback returns `AudioError::Unavailable`. The capture backend is a test fixture for device-free validation. Native output has been exercised on Windows. On WebAssembly, native open returns `Unavailable`.

```rust
use gamorama5000_engine::audio::{AudioSystem, PlayOptions, SoundClass};

fn start() -> Result<AudioSystem, Box<dyn std::error::Error>> {
    let mut audio = AudioSystem::open()?;
    let pcm: Vec<f32> = (0..4800)
        .map(|i| 0.03 * (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin())
        .collect();
    let sound = audio.insert_pcm(48_000, 1, &pcm, SoundClass::Effect)?;
    let voice = audio.play(sound, PlayOptions { gain: 0.5, ..Default::default() })?;
    audio.set_pan(voice, -0.5)?;
    Ok(audio)
}
```

With `audio-files`, load a logical path during startup or another explicit loading boundary.

```rust
use gamorama5000_engine::assets::{AssetPath, AssetRoot};
use gamorama5000_engine::audio::{AudioSystem, PlayOptions, SoundClass, VoiceHandle};

fn play_chime(audio: &mut AudioSystem) -> Result<VoiceHandle, Box<dyn std::error::Error>> {
    let root = AssetRoot::open("sandbox/assets")?;
    let (sound, _) = audio.load_sound(&root, AssetPath::new("audio/chime.wav")?, SoundClass::Effect)?;
    Ok(audio.play(sound, PlayOptions::default())?)
}
```

Keep the `AudioSystem` alive in the application. Call `poll()` in ordinary updates to recycle occupancy and drain diagnostics. `status()` reports initialized output, disabled mode or shutdown state. `sound_info` describes a live asset. `stats` is a snapshot that can include work awaiting the next maintenance pass. `voice_state` exposes observed pause and position plus requested pause. Use `set_paused`, `set_looping`, `set_gain`, `set_pan`, `set_rate` and `stop` on the returned voice. Linear gain is finite `[0, 1]`, rate is finite `[0.25, 4]`, and stereo pan is finite `[-1, 1]` from left to right. Multiple voices sum and can clip.

Successful commands communicate a request. The CPAL stream schedules Kira's rendering independently of game updates. Parameter commands can coalesce to their latest values before consumption. Pause and resume preserve the latest desired state across transition states. Backend observations can lag requests. Static playback has no sample-accurate control guarantee.

## Routing and static music

The master output receives two ordinary Kira child tracks. `SoundClass::Effect` uses effects and `SoundClass::Music` uses music. There are zero direct playback slots on the master. The child capacities match the engine limits of 30 and 2. When steady, a voice's level includes its own gain, its group gain and master gain. The mute control applies the backend's existing short volume transition to silence. Modifying gain during mute remembers the value without submitting an audible change. Unmuting restores that remembered setting. `mix_settings` returns requested values. It does not query the device or report ramp progress. Kira maps `−60 dB` and quieter to digital silence. This cutoff also applies to very small positive gains. Group mute affects the mix while voices continue advancing unless explicitly paused. Disabled output records the same settings and rejects audible voice requests. `set_master_gain` remains the shorthand for the master group's gain and now records settings in disabled mode too.

```rust
use gamorama5000_engine::audio::{AudioSystem, MixGroup, PlayOptions, SoundClass, VoiceHandle};

fn start_music(audio: &mut AudioSystem, pcm: &[f32]) -> Result<VoiceHandle, Box<dyn std::error::Error>> {
    let theme = audio.insert_pcm(48_000, 1, pcm, SoundClass::Music)?;
    audio.set_master_gain(0.5)?;
    audio.set_group_gain(MixGroup::Music, 0.35)?;
    Ok(audio.play(theme, PlayOptions { looping: true, ..Default::default() })?)
}
```

Music uses the same static PCM and voice controls as effects. A one-shot uses `looping: false`. To crossfade, a game can start a second music voice at zero gain, update both voices from elapsed time, and stop the old one. The old voice remains charged until backend collection, so even a short fade or stop can temporarily prevent a third start. The sandbox uses a 750 ms application-side crossfade of two short generated phrases. Loop quality depends on the source and codec. Streaming, sample-accurate sequencing and exact Vorbis trimming remain deferred.

## Listener-relative 2D playback

Use `Listener2d::new(position, right)` with a finite nonzero right direction. The engine scales the direction by its largest absolute component before normalizing in `f64`, which also handles very small and very large finite directions. `SoundSource2d::new(position, range, base_gain)` validates finite coordinates, positive finite range and gain. Position and range use the same world units as the game, such as meters and Y up in physics. Audio has no dependency on the window, DPI, rendering camera or viewport. A zero displacement is centered with full base gain. A displacement or projection that overflows the supported numeric range returns `AudioError::InvalidSpatial`.

```text
displacement = source_position - listener_position
attenuation  = clamp(1 - length(displacement) / range, 0, 1)
pan          = clamp(dot(displacement, normalized_right) / range, -1, 1)
voice_gain   = base_gain * attenuation
```

`Listener2d::levels` calculates these values without a device. `play_positional` returns `Ok(Some(voice))` on admission, `Ok(None)` for a one-shot at the boundary, beyond it, or otherwise at the voice's digital-silence floor, and `Err` for an invalid handle, invalid input or failed admission. The silent skip still checks that the sound handle is live. Group and master mute do not affect this geometric admission decision. A loop can start silent and continues using a voice while silent. `update_position` recomputes gain and pan from the supplied source's original base gain and leaves transport intact. A positional update replaces direct gain and pan requests for that voice. Stereo pan and distance attenuation have no acoustic or surround simulation.

```rust
use gamorama5000_engine::audio::{AudioError, AudioSystem, Listener2d, SoundHandle, SoundSource2d, VoiceHandle};

fn request_impact(audio: &mut AudioSystem, sound: SoundHandle, player: [f64; 2], impact: [f64; 2]) -> Result<Option<VoiceHandle>, AudioError> {
    let listener = Listener2d::new(player, [1.0, 0.0])?;
    let source = SoundSource2d::new(impact, 8.0, 0.7)?;
    audio.play_positional(sound, listener, source, false)
}
```

## Physics events and scene ownership

Applications choose sounds and own voice handles. After each successful runtime update call, use `report.event_batches` to consume its committed batches in ascending tick order. Treat an update with zero reported batches as no new delivery, even when the runtime still exposes an earlier window. If a catch-up update reports later failure, process only its reported committed batches. An application that may consume a report repeatedly can keep a last-tick watermark scoped to the current runtime. The demo handles `PhysicalBegin` and `SensorEnter`, checks live body associations, and uses the current moving body's center when the other body is static, or the midpoint of two moving bodies. These are current world positions, with fixed base gain and no estimate of collision strength. The runtime's event delivery supplies no historical contact witness or impulse magnitude. Full or unavailable audio is counted as rejected and the event is consumed once. [Physics event contract](PHYSICS_INTERACTION.md#using-contact-events)

Keep positional scene loops with the active scene and global music outside it. Build the replacement runtime and assets first. On successful activation, swap it in, stop the old scene's loop, discard its tick watermark, and start any replacement loop. If staging fails, continue updating the existing scene, loop and music. Entity destruction does not affect an unrelated voice. No engine-level audio serializer or automatic ECS emitter tracking is required. The demo implements this pattern with two programmatically staged configurations and one intentionally invalid candidate. [Sandbox scene handoff](../sandbox/src/audio_spatial.rs)

```text
candidate = stage_and_validate(next_scene)?
old_scene = replace(active_scene, candidate)
stop(old_scene.loop_voice)
active_scene.loop_voice = start_active_scene_loop()
```

## Stream diagnostics and availability

`Native` records successful initialization. `poll()` drains up to 16 stream diagnostics, returning the count, latest message and the backend's cumulative dropped-error count when available. Registration, loading and playback maintenance leave diagnostics for explicit polling. A device-invalidated or unavailable message may precede an internal restart or an idle stream. The patched Kira interface exposes neither a running-state worker observation nor the outcome of an ordinary restart to this engine. It only exposes a confirmed worker panic through explicit shutdown. An unobservable stopped worker can accept queued commands at the application boundary without processing them. The engine does not classify diagnostic text as a terminal fault or attempt to replay prior gameplay sounds. A future separately reviewed backend change could expose a nonblocking worker-completion query and an explicit stream state. These would allow the engine to block admissions on confirmed faults and safely retain reloadable samples while releasing confirmed renderer ownership. Physical removal, recovery and channel routing remain unverified.

## Sound data, file policy and budgets

Input PCM is nonempty interleaved finite `f32` in `[-1, 1]`, with complete mono or left-right stereo frames and rates from 8,000 through 96,000 Hz. Registration converts mono to stereo once. All retained samples use eight bytes per stereo frame. Each voice shares the same immutable allocation through `Arc<[Frame]>` and has its own playback state.

| Budget | Limit |
| --- | --- |
| Sound records | 256, including live and retired records |
| Combined decoded payload | 128 MiB, including retired payloads |
| Per-sound decoded payload | 64 MiB |
| Duration | Up to 15 seconds for effects and 120 seconds for music, subject to the byte limits |
| Voices | 32 total, up to 30 effects and 2 music, including paused and unreclaimed voices |
| Encoded input | 64 MiB per file |
| Decoder iterations | At most 1,000,000 packets per load |

Voice admission rejects the newest request at capacity. The sound class provides routing and admission policy for every use of that asset. An application that needs distinct class admission can load or register separate assets. Occupancy counts cover engine records, and byte counts cover retained sample payload. Encoded buffers, transient conversion copies, codec and metadata allocations, backend state and allocator overhead have separate costs.

File loading checks the actual container, codec, layout and sample rate. It supports ordinary little-endian RIFF/WAVE PCM with unsigned 8-bit, signed 16-, 24- or 32-bit, or 32-bit float samples, and a single logical Ogg Vorbis stream. Decode bounds are enforced incrementally, so wrong or missing metadata cannot bypass them. WAV requires matching RIFF/data lengths, complete frames and finite in-range decoded samples. Ogg validates page checksums, chronology, continuity and end-of-stream, and rejects chained streams. Small finite Vorbis amplitude overshoot is clamped to `[-1, 1]`. Unexpected decoder errors, channel or rate changes and empty results fail the load without publishing partial audio. Codec-internal allocations are governed by Symphonia. Container validation and successful decoding cannot detect every possible corruption.

The cache uses the contained canonical path and sound class, after resolving the file on each request. While a live entry exists, a hit uses its original samples even if file contents change. Unload invalidates the entry. Load again to see updated contents. Missing or unreadable uncached files report errors, and failures are uncached. `SoundLoadStats` reports bytes read and application-side read and decode times on a miss. Generated PCM has no path identity.

## Identity, reclamation and shutdown

`SoundHandle` and `VoiceHandle` are separate small types with a per-owner stamp, slot and generation. Foreign and stale handles are rejected. A generation that cannot advance retires its slot. Runtime handles belong in applications, including ECS storage, and persistent data should use logical asset keys.

`unload` invalidates the handle immediately. Active voices continue using the same samples, and the retired slot and payload remain charged. Stop also invalidates external control immediately. Natural completion invalidates it when observed. The application holds a weak witness for each backend voice. A renderer notification that playback stopped and expiry of that witness are distinct events. The app-side collector drains each child track, releasing its retired sounds, witnesses and sample references before engine accounting frees the slots and any fully unreferenced retired sample buffers. The engine holds its protective sample ownership throughout.

Call `shutdown(timeout)` at an orderly exit. The system enters `Closing` and rejects new work. `Complete` and `WorkerPanicked` both confirm teardown for ownership purposes. A reported worker panic still indicates an operational failure. `Pending` and `Unconfirmed` preserve protective sample ownership and allow the caller to try again. The timeout governs the wait for confirmation. Native startup itself has no such bound.

Ordinary Rust `Drop` uses a zero-duration shutdown attempt. A pending or unconfirmed session transfers its mixer, child handles and assets into a single bounded process-wide closing slot. After confirmation, child handles and the manager are destroyed before protective samples. The native permit is released after manager destruction. `poll_abandoned_native_shutdown()` or a later `open()` can check the slot without waiting for the backend. `open()` returns `NativeSessionBusy` while another session owns the permit. If confirmation never arrives, the one slot can remain occupied until process exit. Early returns and partial track initialization rely on the same ownership rules. The engine uses safe Rust, `Box` for the owned mixer, and `Arc` for immutable shared samples. There is no first-party device callback or custom queue.

The workspace overrides only Kira 0.12.6 with the reviewed local lifecycle patch. It adds the confirmation, app-side collection and diagnostic behavior required by this contract. Kira and CPAL handle mixing, resampling and native output. Symphonia decodes the two approved file formats. Applications that consume the crate from a different Cargo workspace must reproduce this root patch or use a separately verified upstream replacement before enabling audio. [Dependency licensing and patch provenance](DEPENDENCY_LICENSING.md) · [Original design and procedural audio extension path](AUDIO_ARCHITECTURE.md)

## Windows demonstration and verification

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio --strict-audio
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio --disabled-audio
cargo test --offline --locked -p gamorama5000-engine --features audio-files audio::
```

Without either policy flag, the sandbox reports failed native initialization and falls back to disabled audio. Run from the workspace root for the demonstration's asset paths. Fixture source is `sandbox/tools/generate_audio_fixtures.py`. The original 510 Hz left and 710 Hz right stereo tone is 9,600 signed 16-bit PCM frames at 48 kHz in the WAV file. The checked-in Ogg fixture is a shorter encode of that tone made with VLC's Vorbis plugin. Its terminal granule is 4,755 and the tested decoder produces 4,672 frames. The headless test checks stereo energy and allows 256 frames of tolerance against the granule. Re-encoding the Ogg can change its bytes and serial number.

The Windows release smoke exercised native initialization, overlapped the generated effects with an active loop, requested both files, observed pause/resume, changed gain and pan, reclaimed stopped voices, and closed with a loop active. Disabled mode loaded the same assets and reported unavailable playback. A separate real-device test gated renderer destruction and verified that drop retained the samples, refused premature replacement, and could reopen after a confirmed reap. No physical loopback or human listening was performed. The earlier lifecycle probe measured a default endpoint of 44,100 Hz, eight channels and a 441-frame supported buffer range. Those dimensions do not establish speaker routing or latency.

For listening verification, try keys 1–5 individually at low device volume. Check the rising coin, falling laser and decaying impact, and listen to the distinct left and right chime frequencies on 4 and 5. Start the quiet tone with L, pan it toward either side using arrows and adjust overall gain with Up/Down. Pause and resume with Space, layer another effect over the tone, then stop with X. Close the window with the loop active on a final run. Check left/right speakers or headphones explicitly, including when Windows uses the eight-channel endpoint, and record the endpoint and what was heard. Cross-check disabled mode for silence and unavailability diagnostics.

The 010B.2 release observation measured 1, 8 and 30 voices sharing 38,400 bytes of registered PCM. One pass through the capture fixture rendered 48,000 stereo output frames in 0.495, 2.963 and 9.887 ms respectively, including capture overhead. Aggregate play requests took 13.4, 25.7 and 66.3 µs. One native smoke read and decoded the WAV in 88 and 229 µs, and the Ogg in 55 and 1,473 µs. [Raw headless observations](../evidence/010b2/production/audio-baseline.txt) · [Native log](../evidence/010b2/production/native-release/native-stdout.txt)

## Spatial sandbox verification

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio-spatial --strict-audio
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio -- --audio-spatial --disabled-audio
cargo test --offline --locked --release -p gamorama5000-engine --features audio baseline -- --ignored --nocapture --test-threads=1
```

The strict Windows test observed admitted physical impacts and sensor enters, out-of-range one-shot skipping, gain and mute requests in all groups, music crossfade and one-shot transport commands, failed and successful scene replacements and confirmed shutdown with active voices. The stationary scene's pixels matched before and after rejection. Successful activation visibly changed the scene. Disabled mode rejected voice requests while accepting mix settings. Headless tests checked actual stereo levels and silent-loop recovery. [Controls](../README.md#spatial-audio-and-music-sandbox) · [Native Windows observations](../evidence/010b3/native/checks.json) · [Native console log](../evidence/010b3/native/strict-stdout.txt)

For listening, start at a low device volume and press M while the disks are falling. Listen for separate effects and music, then mute each group independently and try the master mute. Change gain while muted and check the new level after unmute. Move the listener through the emitter's range and change its orientation to check left/right balance. Press N during the loop, then pause, resume and stop music. With music playing and the emitter loop active, try F6 and F5, then close with sound active. Repeat with explicit disabled audio. These checks concern physical output and remain for the owner. Device recovery and surround mapping were not verified.

The 010B.3 release capture repeated the same 1/8/30 effects-only fixture with routed playback. Rendering took 0.664, 2.919 and 10.125 ms for the same 48,000 output frames. A separate 8-effect/2-music capture median over three batches was 8.567 ms, with noncentral panning and different gain settings. The median batch of 10,000 operations took 33.7 µs for positional math, 181.1 µs for positional voice updates, 77.4 µs for mix gain requests and 380.5 µs for maintenance. The requests run on the application side and may coalesce before rendering. The captures include harness overhead. The measurements do not establish native callback deadlines, device latency or underruns. [Raw routing and capture measurements](../evidence/010b3/audio-baseline.txt)

Streaming, real-time procedural sources and automated device recovery remain future work.

## Laboratory and occupancy

The interactive sandbox uses `occupied_voices(SoundClass)` to read charged slots by class from the same engine records as admission. An occupied slot includes paused, stopping and unreclaimed voices. `AudioStats` continues to expose total occupancy, controllable voices and retained payload. [Interactive audio laboratory](AUDIO_LAB.md)

The laboratory compares experimental pan and attenuation models with the production formula. The production formula remains range-relative with linear attenuation. Runtime terminal health remains an open milestone item. [Backend-health proposal](AUDIO_BACKEND_HEALTH.md)
