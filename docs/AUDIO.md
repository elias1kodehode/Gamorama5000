# Production audio foundation

`gamorama5000_engine::audio` is available with `audio`. It provides reusable PCM sounds and independently controlled voices. `audio-files` adds synchronous WAV and Ogg Vorbis loading through the existing `AssetRoot` and `AssetPath` APIs. Both features are opt-in and independent of graphics initialization and `asset-png`. The sandbox forwards both features.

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

Keep the `AudioSystem` alive in the application. Call `poll()` in ordinary updates to recycle occupancy and drain diagnostics. `status()` reports initialized output, disabled mode or shutdown state. `sound_info` describes a live asset. `stats` is a snapshot that can include work awaiting the next maintenance pass. `voice_state` exposes observed pause and position plus requested pause. Use `set_paused`, `set_looping`, `set_gain`, `set_pan`, `set_rate` and `stop` on the returned voice. `set_master_gain` controls the common output track. Linear voice and master gain are finite `[0, 1]`, rate is finite `[0.25, 4]`, and stereo pan is finite `[-1, 1]` from left to right. Multiple voices sum and can clip.

Successful commands communicate a request. The CPAL stream schedules Kira's rendering independently of game updates. Parameter commands can coalesce to their latest values before consumption. Pause and resume preserve the latest desired state across transition states. Backend observations can lag requests, and the system supplies no sample-accurate control guarantees. Explicit `poll()` calls drain up to 16 errors and expose a count of dropped diagnostics when available. Maintenance during sound registration and playback leaves diagnostics for the application to observe. `Native` indicates initialization succeeded. Inspect `PollReport` for observable stream errors. Device removal and route recovery were not verified, and the engine submits no replays of prior game events.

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

Voice admission rejects the newest request at capacity. Both classes use the main track. The sound class provides admission policy for every use of that asset. An application that needs distinct class admission can load or register separate assets. Occupancy counts cover engine records, and byte counts cover retained sample payload. Encoded buffers, transient conversion copies, codec and metadata allocations, backend state and allocator overhead have separate costs.

File loading checks the actual container, codec, layout and sample rate. It supports ordinary little-endian RIFF/WAVE PCM with unsigned 8-bit, signed 16-, 24- or 32-bit, or 32-bit float samples, and a single logical Ogg Vorbis stream. Decode bounds are enforced incrementally, so wrong or missing metadata cannot bypass them. WAV requires matching RIFF/data lengths, complete frames and finite in-range decoded samples. Ogg validates page checksums, chronology, continuity and end-of-stream, and rejects chained streams. Small finite Vorbis amplitude overshoot is clamped to `[-1, 1]`. Unexpected decoder errors, channel or rate changes and empty results fail the load without publishing partial audio. Codec-internal allocations are governed by Symphonia. Container validation and successful decoding cannot detect every possible corruption.

The cache uses the contained canonical path and sound class, after resolving the file on each request. While a live entry exists, a hit uses its original samples even if file contents change. Unload invalidates the entry. Load again to see updated contents. Missing or unreadable uncached files report errors, and failures are uncached. `SoundLoadStats` reports bytes read and application-side read and decode times on a miss. Generated PCM has no path identity.

## Identity, reclamation and shutdown

`SoundHandle` and `VoiceHandle` are separate small types with a per-owner stamp, slot and generation. Foreign and stale handles are rejected. A generation that cannot advance retires its slot. Runtime handles belong in applications, including ECS storage, and persistent data should use logical asset keys.

`unload` invalidates the handle immediately. Active voices continue using the same samples, and the retired slot and payload remain charged. Stop also invalidates external control immediately. Natural completion invalidates it when observed. The application holds a weak witness for each backend voice. A renderer notification that playback stopped and expiry of that witness are distinct events. Main-track collection drains the backend's retired sounds on the application side, releasing their witnesses and sample references before engine-side accounting frees the slots and any fully unreferenced retired sample buffers. The engine holds its protective sample ownership throughout.

Call `shutdown(timeout)` at an orderly exit. The system enters `Closing` and rejects new work. `Complete` and `WorkerPanicked` both confirm teardown for ownership purposes. A reported worker panic still indicates an operational failure. `Pending` and `Unconfirmed` preserve protective sample ownership and allow the caller to try again. The timeout governs the wait for confirmation. Native startup itself has no such bound.

Ordinary Rust `Drop` uses a zero-duration shutdown attempt. A pending or unconfirmed session transfers its backend and assets into a single bounded process-wide closing slot. Its native permit remains held until confirmed teardown and manager destruction. `poll_abandoned_native_shutdown()` or a later `open()` can check the slot without waiting for the backend. `open()` returns `NativeSessionBusy` while another session owns the permit. If confirmation never arrives, the one slot can remain occupied until process exit. Failed initialization, early returns and partial application startup rely on the same ownership rules. The engine uses safe Rust, `Box` for the owned backend manager, and `Arc` for immutable shared samples. There is no first-party device callback or custom queue.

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

The small release performance observation times 1, 8 and 30 voices sharing 38,400 bytes of registered PCM. One pass through the capture fixture rendered 48,000 stereo output frames in 0.495, 2.963 and 9.887 ms respectively, including capture overhead. Aggregate play requests took 13.4, 25.7 and 66.3 µs. One native smoke read and decoded the WAV in 88 and 229 µs, and the Ogg in 55 and 1,473 µs. These are individual observations. They do not quantify device output latency, callback deadlines or underruns. [Raw headless observations](../evidence/010b2/production/audio-baseline.txt) · [Native log](../evidence/010b2/production/native-release/native-stdout.txt)

Streaming, grouped gain, listener positioning and real-time procedural sources remain future work.
