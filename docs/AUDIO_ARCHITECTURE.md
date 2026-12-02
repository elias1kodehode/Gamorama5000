# Audio architecture and feasibility proposal

010B.2 implements the initial asset and voice lifecycle described in the
proposal. 010B.3 adds fixed group routing and listener-relative stereo
playback. The current API and verified behavior are documented separately.
The procedural audio extension path below remains a proposal.
[Production audio](AUDIO.md)

Assignment 010A.0. Reviewed upstream evidence on 2026-12-01 (Europe/Oslo).
This is a source and metadata comparison. No candidate was fetched through
Cargo, resolved in the workspace, built or run. Windows playback, disconnect,
shutdown and listening checks remain conditions of implementation approval.

## Candidate comparison

| Candidate and release | Public capabilities | Integration consequences |
| --- | --- | --- |
| CPAL **0.18.2**, 2026-08-16, Apache-2.0 | Low-level hosts, device enumeration, stream configuration, output data and error callbacks. Windows WASAPI, optional ASIO, native CoreAudio and ALSA among other targets. Device availability and rerouting depend on the host. | Smallest audio-specific layer but it supplies no file decoding, voice ownership, mixer, transport, positioning or resampling policy for games. The engine would have to write and maintain these real-time systems. |
| Rodio **0.23.0**, 2026-10-11, MIT OR Apache-2.0 | CPAL-backed device sink with a pull-based source mixer. Decoder, generated sources, looping/repeat, independent players, stop/pause/volume/rate/seek with source-dependent seek, and `SpatialPlayer` with emitter and ear positions. Native desktop support follows the enabled CPAL platform backend. | Good fallback for straightforward playback. Group routing would need application-owned group controls or composed mixers. The wrapper would need its own explicit voice admission and lifetime policy. Shared sample storage can use a small source backed by shared PCM if the available buffer type does not meet the intended ownership. |
| Kira **0.12.6**, 2026-10-28, MIT OR Apache-2.0 | Game-oriented mixer with a main track, bounded sound/track capacities, shared static frames, independent voice handles, loop regions, gain, pan, rate, position, and spatial sub-tracks/listeners. Desktop streaming with optional decoder integration. Custom sound and mock backend APIs. With CPAL, Windows uses the native output path. | It owns mixing, stereo rendering, sample-rate adaptation and voice transport. Stable engine signatures can hide its types. Track ownership and asynchronous state need a wrapper and focused tests. Adds data structure/math crates alongside CPAL. |

Sources for CPAL platform support and errors: [release metadata](https://docs.rs/crate/cpal/0.18.2) ·
[native backends](https://docs.rs/crate/cpal/0.18.2/source/README.md) ·
[error kinds](https://docs.rs/crate/cpal/0.18.2/source/src/error.rs) ·
[license and target dependencies](https://docs.rs/crate/cpal/0.18.2/source/Cargo.toml).

Sources for Rodio: [release metadata](https://docs.rs/crate/rodio/0.23.0) ·
[device sink](https://docs.rs/rodio/0.23.0/rodio/stream/index.html) ·
[player controls](https://docs.rs/rodio/latest/rodio/struct.Player.html) ·
[spatial player source](https://docs.rs/rodio/latest/src/rodio/spatial_player.rs.html) ·
[feature graph](https://docs.rs/crate/rodio/0.23.0/features) ·
[repository and license](https://github.com/RustAudio/rodio).

Sources for Kira: [release metadata](https://docs.rs/crate/kira/0.12.6) ·
[manifest and license](https://docs.rs/crate/kira/latest/source/Cargo.toml.orig) ·
[sound APIs](https://docs.rs/kira/latest/kira/sound/) ·
[static sample fields and cloning](https://docs.rs/kira/latest/kira/sound/static_sound/struct.StaticSoundData.html) ?
[static playback source](https://docs.rs/kira/latest/src/kira/sound/static_sound/sound.rs.html) ·
[track setup](https://docs.rs/kira/latest/kira/struct.AudioManager.html) ·
[backend diagnostics](https://docs.rs/kira/latest/kira/backend/cpal/struct.CpalBackend.html).

Both higher-level libraries have upstream rustdoc and recent published
releases. Rodio's device sink owns its CPAL stream. Inspect its error
callback and recovery policy if reconsidering it. The list of release
dependencies shows CPAL, dasp_sample and mixing/math utility dependencies
for Rodio, with various decoders behind features. CPAL alone is a smaller
device dependency but replaces readily available game-audio behavior with
engine development work. No build-size, reliability, latency or CPU
ranking follows from this comparison. Windows is the acceptance target.
Linux system libraries, macOS deployment requirements and web/mobile
support need separate validation. Desktop Kira streaming is gated out on
wasm32. Platform support in CPAL does not imply an engine guarantee.

## Recommendation and dependency approval

Recommend **Kira with its CPAL backend**, plus **Symphonia for bounded file
decoding**. Kira's track and voice capacities, shared static data,
per-instance controls, headless mock and backend CPU/error observations
make it the tighter fit for the first game. A single sound load adapts to
Kira once. Own no custom mixer, resampler, codec or device backend.

The proposed direct dependencies are exact initial review pins, all
optional and with default features disabled. These are manifest sketches.

```toml
[features]
asset-png = ["dep:png"]
audio = ["dep:kira"]
audio-files = ["audio", "dep:symphonia"]

[dependencies]
png = { version = "=0.18.1", optional = true, default-features = false }
kira = { version = "=0.12.6", optional = true, default-features = false, features = ["cpal"] }
symphonia = { version = "=0.6.1", optional = true, default-features = false, features = ["wav", "pcm", "ogg", "vorbis"] }
```

| Direct proposal | License and expected impact |
| --- | --- |
| PNG 0.18.1, released 2026-02-14, for 010B.1 | MIT OR Apache-2.0. Published dependencies include bitflags, crc32fast, fdeflate, flate2 and miniz_oxide. No zlib-rs feature requested. |
| Kira 0.12.6, for 010B.2 | MIT OR Apache-2.0. Published ranges include CPAL ^0.18.1, atomic-arena, glam, mint, pastey, rtrb and triple_buffer, with target-specific helpers. Expect CPAL 0.18.2 to be a compatible candidate, plus Windows bindings and dasp_sample. Other targets have different system dependencies. No direct CPAL, realtime priority options or Kira decoder features requested. |
| Symphonia 0.6.1, released 2026-08-13, for 010B.2 file decoding | MPL-2.0. Expect core, metadata and shared format services, the RIFF reader for WAV, the Ogg reader and PCM/Vorbis decoding packages. Review the complete graph and MPL redistribution obligations before accepting the feature. WAV/PCM supports simple authoring and sound effects. Ogg/Vorbis supports distribution of compact music files. |

[PNG metadata](https://docs.rs/crate/png/0.18.1) ·
[PNG release manifest and license](https://docs.rs/crate/png/latest/source/Cargo.toml.orig) ·
[Kira 0.12.6 features](https://docs.rs/crate/kira/0.12.6/features) ·
[Symphonia package and formats](https://docs.rs/crate/symphonia/0.6.1) ·
[Symphonia feature matrix](https://docs.rs/crate/symphonia/0.6.1/features) ·
[Symphonia license declaration](https://github.com/pdeljanov/Symphonia/blob/main/Cargo.toml).

Package pages establish declared ranges and upstream features. They cannot
establish Cargo's final workspace diff, reuse, unification or checksums.
Before any adoption, get permission for retrieval and lockfile changes,
then record Windows and intended CI target feature trees, resolved package
versions, checksums, toolchain compatibility, licenses and distribution
notices. Reject unexplained changes and stop for review. A CPAL backend
or Kira-version substitution requires approval. The `audio` feature
must be optional. Test the runtime with a device-free backend even when
the native feature is compiled.

Symphonia packet-level use gives the engine a place to reject oversized
decoded output before appending each packet. Kira's convenience static
loader returns a fully decoded buffer. A small compressed input can
expand beyond policy before that call returns. Prefer the checked
decoder loop even though it adds a direct manifest entry. The first
release plays bounded music from decoded memory. Later desktop
streaming can use a Kira decoder adapter with its own cursor or a
separately approved Kira feature set. Confirm seek, buffered memory,
error reporting and teardown before exposing it. A playback instance
owns its streaming decoder, read cursor and buffers. The reusable
stream asset would hold metadata and a validated source description.
[Symphonia packet-decoding example](https://docs.rs/crate/symphonia/0.6.1/source/examples/getting-started.rs) ·
[Kira streaming decoder contract](https://docs.rs/kira/latest/kira/sound/streaming/trait.Decoder.html)

## PCM and shared ownership

Use native `f32` normalized PCM, interleaved at the public boundary. A
frame is one sample per channel at the same instant. Accept one or two
channels, a finite value for every sample in [-1, 1], 8,000 through
96,000 Hz, positive integral frame count and a length divisible by the
channel count. Check arithmetic and configured limits before allocation.
Reject invalid application data with the offending field. Decoders
convert supported PCM/Vorbis data to normalized floats, use metadata
as a hint and validate actual format and length throughout decode.
Accept mono and conventional left/right stereo. Reject unexpected
layouts and format changes. Handle decoder faults via an explicit
error, and distinguish confirmed end-of-stream from failure where the
decoder exposes that distinction. Validate corrupt and truncated fixtures
to establish what the chosen decoder detects. Decoder-owned scratch is
reviewed separately from the engine's explicit output cap.

Convert to Kira's stereo frame layout once at load, duplicating mono
channels, retaining the source rate and sharing the immutable collection
via `Arc`. Keep no redundant engine PCM copy after normalization.
Account using actual allocation or documented payload estimate. Rate
conversion to the output device and per-voice rate changes use the
backend. A voice starts with independent settings and shares only the
sample allocation. The first adapter must verify data construction and
cheap clones with the approved crate version on Windows and in headless
tests. In Rust, an `Arc` clone adds a reference to the allocation and
does not clone its samples. A generational handle is a separate lookup
token. Applications can generate a waveform out of band and insert it
with the same registry as file-backed audio.

## Playback API and lifetime

Sketch the app-owned boundaries as follows.

```text
SoundAssets::load(root, key) -> Result<SoundHandle, AssetError>
SoundAssets::insert_pcm(PcmRef) -> Result<SoundHandle, AssetError>
SoundAssets::unload(SoundHandle) -> Result<(), AssetError>
AudioEngine::open(AudioConfig) -> Result<AudioEngine, AudioInitError>
AudioEngine::disabled(reason) -> AudioEngine
AudioEngine::play(&SoundAssets, SoundHandle, VoiceOptions) -> Result<VoiceHandle, PlayError>
AudioEngine::stop / set_volume / set_paused(VoiceHandle, ...) -> Result<(), VoiceError>
AudioEngine::poll() -> bounded status and diagnostics
```

Keep sound loading usable without a device. Gameplay passes an explicit
store to play. The runtime owns the backend manager, main/music/effect
tracks and a bounded table of private voice controls. `VoiceOptions`
starts with group, linear gain in [0, 1], optional full-sound loop and
pan in [-1, 1]. Provide stop, pause/resume, gain and state first.
Expose approximate position if needed for diagnostics. Positive
bounded rate and checked seek or custom loop regions can follow when
needed. Backend rate changes also affect pitch. State/value setters
express requests and observed state can lag.

Publish a voice only when the backend admits it. When stopped explicitly,
invalidate the external handle immediately and keep an internal stopping
slot until the backend has finished it. A natural finish or backend
failure invalidates the identity when observed during poll or resolution.
A reused slot has a new generation. Stale or foreign controls are typed
errors. A failure never returns a misleading successful voice handle.
The playback result acknowledges admission. It does not acknowledge
audibility, exact start time or sample delivery.

On sound unload, remove the cache key and invalidate the sound handle.
Existing voices finish or stop using their retained frames. New plays
using the old ID fail. Move the store's strong reference to a retired
entry until backend clones are gone, then release it on the application
thread. Keep retired bytes and slots charged until reclamation. A
reload is a distinct allocation and must pass capacity checks. Verify
exclusive ownership at retirement using the adapter's private reference
contract. Confirm backend reclamation with mock tests before using the
result for budgeting. Retain the final engine-owned frame reference
across backend release to avoid shifting a large deallocation into the
callback. The contract covers engine-controlled frame storage. Backend
allocator behavior requires its own evidence.

## Cadence, communication and shutdown

The application thread constructs/validates resources, handles voice
admission and control, polls bounded backend state and logs errors.
The backend-driven audio stream processes sample buffers at the device
cadence even when game updates are late or paused. CPAL owns the
device callback and Kira does the rendering. The 60 Hz game loop
only submits requests and observes status. Backend-managed streaming
workers may later decode and prebuffer ahead. Future general asset
workers may decode input and deliver owned data to the app thread.
Audio processing must never wait for gameplay, file I/O, developer logs
or asset registration.

Kira implements bounded resources and uses latest-value triple-buffer
channels for parameter commands. Repeated writes to one command slot
can coalesce. The source consumes distinct controls in its own order.
Expose latest-state changes, with stop terminal, and resolve conflicting
pause/resume requests on the app side into a single desired state per
flush. Validate successive contradictory requests across backend blocks.
Do not offer a sample-accurate ordered command stream. No engine
command queue is proposed. Set backend track/sound capacities and
bound how much diagnostic work `poll` will drain per update.
Kira/driver implementation details cannot establish a hard real-time
guarantee. App-side submission may allocate small voice objects, while
the adapter keeps game allocations and locking out of the callback.
[Kira command implementation](https://docs.rs/kira/latest/src/kira/command.rs.html) ·
[Kira track capacity](https://docs.rs/kira/latest/kira/track/struct.TrackBuilder.html#method.sound_capacity)

Initialize optional audio at a startup/load boundary outside hot updates.
Keep ownership in application state, independent of the renderer, and
let the game select disabled or strict startup. Native initialization
failure defaults to a visible diagnostic and explicitly disabled audio.
A disabled manager reports disabled on play. Sample loading and authored
validation stay available. Headless mode has no device initialization.
At native close or failed initialization, drop/release audio on the app
thread before releasing its retained frame owners. Stop accepting work,
invalidate voices, drop the backend manager to stop output, and finish
resource cleanup. Ending the game may cut active sounds. Verify actual
drop latency and backend teardown with active and idle streams.

Drain backend error and dropped-error counters at bounded cadence. For
reported recoverable device/route changes, record the event and observe
backend behavior. 010C.1 implements separate worker and renderer health
observations and rejects new admissions during known unavailability.
After confirmed terminal teardown the audio owner preserves live assets
and requested mix settings while invalidating obsolete voices. A later
full shutdown releases the catalog. Kira retains its existing restart
and idle behavior. Explicit backend replacement could be considered in
a separate assignment. [Implemented health and teardown](AUDIO_BACKEND_HEALTH.md)
[Kira CPAL backend source](https://docs.rs/kira/latest/src/kira/backend/cpal/desktop.rs.html) ·
[CPAL stream contract](https://docs.rs/cpal/latest/x86_64-pc-windows-msvc/cpal/traits/trait.StreamTrait.html)

## Groups, position and gameplay

Use Kira's main track for master gain and two sub-tracks for effects
and music. Convert linear gain to dB at the backend boundary (20 log10
for positive gain, backend silence for zero). Keep mute and remembered
gain distinct. Smooth changes with short backend ramps where supported.
Reserve headroom in production assets and keep conservative group and
voice defaults. Summed signals can still clip. Measure peaks in the
headless mix or via an approved output capture, and listen to busy
fixtures before tuning. Automatic loudness normalization, compression,
priority stealing and advanced effects are deferred.

Start with a small pure 2D mapping in world units. Take a listener
position, a unit right vector, a source and a positive audible range R.
Compute displacement d, gain clamp(1 - length(d) / R, 0, 1) and pan
clamp(dot(d, right) / R, -1, 1). Apply base gain separately. Coincident
positions are centered. A source at or beyond the range is silent and
does not need a new one-shot voice. Validate finite inputs and use wide
intermediates. Choose the player/world listener in the game. Pixel
coverage, DPI, camera zoom and internal resolution play no role.
Update sustained voices' desired controls as the app moves them. A
future 3D listener can use Kira's spatial tracks, coordinate conversion
and explicitly chosen units. That backend already offers panning and
distance attenuation. A future engine layer would still own the listener
and emitter lifecycle, orientation conventions and policy. HRTF,
Doppler, occlusion and acoustic simulation stay deferred.
[Kira spatial tracks](https://docs.rs/kira/latest/kira/track/struct.SpatialTrackBuilder.html)

Gameplay chooses the sound and consequences. A coin pickup or harpoon
fire requests a one-shot; damage, background loops and ambient emitters
are game decisions. After a physics update, use only the batches
reported by that call. Consume them in tick order once. No-tick and
failed-first updates report zero batches even though the old window is
still readable. Partial success exposes only its committed batches.
Check the current runtime and bound entity liveness before taking game
actions. Use PhysicalBegin for initial collision triggers and
SensorEnter for pickups. Where a pair can start again legitimately,
gameplay may apply a cooldown separately from delivery deduplication.
If processing can be invoked twice, track the last handled committed
tick per runtime instance and clear that watermark on scene replacement.
Current contact transitions carry IDs and classifications. They do not
carry impulse magnitudes. Sound selection and any future impact
measurement sit on opposite sides of the gameplay boundary. Physics
and audio do not depend on each other's implementations.
[Physics batch contract](PHYSICS_INTERACTION.md#using-contact-events)

## Admission limits and failure policy

These are provisional first-game budgets for the probe and initial
implementation. They are content/admission choices. At 48 kHz, stereo
f32 uses 384,000 payload bytes per second, so a two-minute track uses
about 44 MiB. That makes bounded decoded music practical if the actual
soundtrack fits. Revisit streaming with measured memory rather than
raising limits by default.

| Resource | Proposed initial budget |
| --- | --- |
| Sound records | 256 slots total including retired records awaiting collection. Texture limits are 4,096 and 256 MiB RGBA payload in the existing store. |
| Static audio | 128 MiB shared resident plus retired frame payload. Effects: up to 15 seconds, within 64 MiB per individual decoded asset. Music: up to 120 seconds and the same independent byte cap. Apply the smaller limit at high rates. A cache hit must satisfy the requested usage limit as well. |
| Encoded load and conversion | Up to 64 MiB per encoded sound, bounded actual input, decoder iteration and frame limits. One synchronous decode at a time. Bound packet iterations and reject no-progress loops. Charge both old and new buffers during a transient copy or growth. Check transient conversion buffers separately and tune the decoder scratch budget against malformed fixtures. |
| Voices | 32 total possible, comprising 30 SFX and two music slots, including paused and stopping voices. Reject newest play on saturation and keep already active voices. Avoid one warning per rejected sound and expose counted diagnostics. |
| Backend capacity | Two child tracks, no auxiliary effects or arbitrary dynamic tracks. Match sound capacities to each group. Use backend bounded buffers and coalesced controls. Poll at most a configured small diagnostic batch (start at 16) per update and report dropped backend errors if available. |
| Streaming | Zero in the first implementation. Proposed first probe if needed: one active stream and one decoder, fixed read-ahead and bounded encoded bytes, no automatic prefetch. Establish a numeric read-ahead cap with backend evidence before adoption. |

Missing, unsupported or corrupted required asset files fail their load
and publish no resource. Backend/device errors do not invalidate
already validated asset handles. An unavailable voice is explicitly
reported. Active unload, stale controls, device loss and closing with
playing audio follow the ownership and teardown contracts above.

## Validation plan

- **Approval checkpoint.** Resolve only the approved feature set.
  Capture versions, checksums, active graph, licenses and measured
  platform prerequisites. Keep a failed attempt visible. Use a small
  isolated Windows probe if a dependency/toolchain issue threatens
  integration before touching the production manifest.
- **Headless.** Check invalid identities, duplicate file/cache hit,
  new handles on generation changes, path/root failures, decode
  limits, bad file recovery and no partial publication. Test generated
  PCM, shared frame allocation, retirement budgets, saturated voices,
  independent volume/pause/stop, looping, natural finish, bad handles,
  fault transitions and disabled mode. With Kira's mock backend,
  advance known audio buffers and compare expected PCM/routing and
  duration tolerances. Verify different game update rates do not
  control mock buffer progression.
- **Native Windows.** Open the default endpoint and record actual
  format if exposed, play known PCM and known file assets, overlap
  voices, check independent stops, volumes, pan and loops, and close
  while active. Test missing output, output disable/disconnect and
  explicit reinitialization in a controlled session. Record real
  outcomes and any platform differences. A successful API call is
  admission evidence. Owner listening observes glitches, clipping,
  channel placement and looping transitions separately.
- **Measured release observations.** Use a small fixed fixture at
  1, 8, 16 and 30 SFX voices with a music loop. Record sample rate,
  channel/config if available, OS/backend, selected endpoint, warm-up
  and duration. Time file read, decode, upload or asset registration,
  and voice admission separately. Report decoded/retired bytes,
  update-thread request and poll CPU times, active/peak voices, errors
  and dropped diagnostics. Kira's available desktop CPU ratio is
  elapsed callback rendering time divided by the buffer-time budget.
  Drain bounded samples and state their coverage. That ratio,
  command submission timings and log counts each answer different
  questions. Label underrun observations unavailable if the endpoint
  or library provides no reliable counter. No benchmarks or playback
  were run in this architecture review.
[Mock backend](https://docs.rs/kira/latest/kira/backend/mock/struct.MockBackend.html) ·
[Backend CPU metric and error API](https://docs.rs/kira/latest/kira/backend/cpal/struct.CpalBackend.html)

## Procedural extension

Pre-generated waveforms use ordinary checked PCM and require no special
voice behavior. Kira's custom `SoundData` creates per-play `Sound`
state and its buffer processing API provides a path to future bounded
synthesis. A potential engine adapter would supply preallocated
per-voice state and validated parameters, with no app interactions
from the callback. Approval and separate tests are required for the
callback contract, timing, determinism and allocation behavior.
Oscillators, noise, ADSR envelopes, modulation, collision synthesis,
algorithmic music, sample-accurate sequencing and a node-based visual
sound editor remain future proposals.
[Kira custom sound traits](https://docs.rs/kira/latest/kira/sound/)
