# Asset architecture proposal

Assignment 010A.0 architecture record. The approved 010B.1 portion is
implemented and documented in [Asset management](ASSET_MANAGEMENT.md).
The audio and future resource-lifetime ideas remain proposals.

## Current engine and first-game boundary

The workspace contains the engine, sandbox, benchmark and ECS experiments.
The engine uses winit, wgpu and pollster. The strict scene JSON adapter is
optional and profiling is opt-in. The sandbox remains the integration
application. Its scene mode receives texture handles at initialization and
reuses them across authored scene replacement. Rendering profiles already
distinguish update wall time and renderer CPU scopes. Asset loading and audio
need their own measurement boundaries.
[Workspace](../Cargo.toml) · [Engine manifest](../crates/engine/Cargo.toml) ·
[Application lifecycle](../crates/engine/src/application.rs) ·
[Rendering benchmark](BENCHMARKING.md)

UltraMegaPang needs reusable sprite sheets, generated test imagery, predictable
preload, short reusable effects, concurrent voices and looping music. Start with
file and generated data paths, playback controls, a silent startup option and
separate music and effect volume. Use pan and distance gain for a small number
of world sounds. Arbitrary-length streamed music, import tooling, hot reload,
asynchronous loading and editor dependency tracking can follow demonstrated
need.

## Data, identities and owners

| Representation | Owner and lifetime |
| --- | --- |
| Encoded file | Game content under a configured asset root. Read at a load boundary. |
| Authored reference | Versioned component payload or game configuration. Stores a relative logical path plus semantic options, such as an atlas region. |
| Decoded RGBA8 | Temporary checked CPU buffer during decode and upload. Generated pixels can be borrowed directly from the caller. |
| Uploaded texture | Existing renderer's texture store for the running application. |
| Texture identity | Existing opaque `TextureHandle` validated against renderer ownership. |
| Sprite instance | Game or ECS holds handle and region, with its own pose, tint and other state. |
| Decoded sound | Sound store holds an immutable, atomically reference-counted stereo frame slice. Active voices share that allocation. |
| Playback instance | Audio engine and backend own cursor, state and mix parameters. Application holds a separate voice identity. |
| Authored scene | Checked document with application-owned payloads. Each successful staging transaction constructs its own runtime scene. |

Use opaque distinct types for `TextureHandle`, `SoundHandle` and
`VoiceHandle`. For removable resources, use a slot, generation and
owner stamp. Type checking catches wrong-kind usage, the stamp identifies
the issuing store, and the generation distinguishes an old handle from
a reused slot. Validate at resolution and mutation boundaries. Retire
an exhausted slot and report owner identity exhaustion without wrapping.
The ECS allocator and physics IDs already use these principles. A
copyable handle represents identity. It does not retain a resource.
Reference-counted storage belongs to the sound registry and to active
voices, with no public ability to extend budgeted lifetime invisibly.
[Entity allocator](../crates/engine/src/ecs/entity/allocator.rs) ·
[Physics ownership](PHYSICS_WORLD.md)

Use common path and error rules with small type-specific stores and caches.
A generic public asset registry, dynamic type map or serialized handle
would add work before the first asset types need it. The logical path is
an authored key under the game root. Moving it is an authored reference
change. Future stable editor IDs can map to the same load keys without
changing runtime handle representation. Generated resources are runtime
only unless an application explicitly exports them or authors a stable
recipe and registers it through a future resolver.

## Texture integration

Today `run_with_textures` and its profiled variant lend a registry
after the GPU starts and before the game update loop. `create_rgba8`
checks device dimensions, row and image arithmetic, exact payload
length and the aggregate count and byte budgets. Scoped creation
builds one sRGB texture and one bind group with a shared nearest or
linear sampler. The CPU caller can release its pixels when the call
returns successfully. Sampler choice is part of the uploaded binding.
The store holds an owner, an append-only index and dimensions in
each returned handle. Draw submission verifies the owner and region.
Retained draw commands resolve the corresponding binding on redraw.
Surface resize and ordinary surface recreation preserve this store.
[Texture registry](../crates/engine/src/texture.rs) ·
[Renderer and sprites](ARCHITECTURE.md#immutable-textures-and-sprites)

Keep that store as the one GPU owner. An asset helper borrows the
registry at startup, reads/decodes a PNG, then passes tight top-down
8-bit RGBA with sRGB color and straight alpha to it. Drop the staging
pixels after upload. Preserve source provenance and useful dimensions
as metadata. Treat the first decoder as static PNG with authored
sRGB pixels, including grayscale/palette/alpha expansion as required
and an explicit supported bit-depth policy. Reject animated and
unsupported variants with a diagnostic. Full color-profile conversion
and automatic device rebuild are later work. File assets can be
decoded again if a future device is created. Generated content needs
regeneration from the game or a deliberate separate retained copy.

Cache the existing `TextureHandle` by resolved file key and filter.
This causes no additional upload on an equal key. Alternate filters
currently require a separate GPU texture and binding. Use one sampler
policy per source in first-game content where practical. Sprite
subregions do not add uploads or cache entries. There is no second
registry or mandatory CPU backing store.

A texture lives to shutdown in 010B.1. Cache eviction alone would
leave an uploaded texture allocated and a valid handle, so provide
no texture removal or public refresh operation in the initial API.
Reloading a scene resolves its texture references against the preload
catalog. A new texture requires a fresh run until another upload
boundary is approved. This deliberately preserves the existing
4,096 texture and 256 MiB payload limits.

If needs later justify live texture unloading, first add checked
generation to the existing store and validate it in both sprite
submission and redraw binding. Audit retained command invalidation,
missing-draw policy, same-frame ordering and backend retirement of
in-flight work, then extend the app lifecycle with an explicit GPU
loading boundary. Gate reuse and memory credits on the approved
retirement contract. Keep `TextureHandle` opaque, keep
`create_rgba8` and sprite signatures, and migrate the existing
store in place. Device teardown and reinit must issue a fresh owner
stamp. This migration requires separate approval.

## File keys and trust

Configure the root explicitly at startup from deployment settings.
Resolve it once to an absolute canonical directory. Do not let the
working directory change a loaded game's asset namespace. Authored
references use forward-slash relative paths with a deliberately
portable first-game subset: lowercase ASCII letters, digits,
underscores, hyphens and dots within nonempty components. Reject
absolute paths, drive or UNC paths, backslashes, empty and dot
components, parent traversal, trailing dots, Windows reserved
device names, NUL and oversized paths. Check reserved names before
optional extensions. Use at most 512 bytes for a logical path.

Join only a validated key, canonicalize the existing target, check
containment by path components and require a regular file before
opening. Reject symlink or junction resolutions outside the root.
Use the native canonical result internally to deduplicate aliases
when it is identical. Surface case/spelling collisions as a content
packaging issue and require consistently lowercase names on disk.
Never lowercase a native absolute path for identity. Hard links,
filesystem races, platform-specific canonical-name behavior and
concurrently changing junctions limit this check. The intended input
is a game package or developer-managed root. A hostile filesystem
would need an OS-level confined-open strategy and separate review.
[Standard library path APIs](https://doc.rust-lang.org/std/path/struct.Path.html#method.starts_with) ·
[Canonicalization](https://doc.rust-lang.org/std/fs/fn.canonicalize.html) ·
[Windows naming rules](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file)

Cache keys include asset kind and options that change the resource.
Return a live published handle on a hit. File edits become visible
only after explicit sound unload/reload or application restart for
textures. Avoid negative caching. Generated assets get distinct
handles per successful registration and can be shared explicitly.
Use no timestamp polling, content hashes or dependency database.

## Load and publish

1. Validate root, key and options. Resolve cache entries and check
   file type and encoded-size limits. Bound the actual read as well
   as the metadata check.
2. Decode at a named loading boundary. Check format, dimensions,
   checked multiplication and planned memory before allocating
   output. Track decoder limits and separate expansion or
   conversion scratch. A bounded compressed file alone does not
   bound its decoded output.
3. Validate the full result and reserve cache, slot and accounting
   capacity before committing to a resource. Decode PNG using
   limited decoder internals and separately checked destination
   sizes. For sound, enforce cumulative output limits per packet.
4. Create or upload the type-specific resource on the owning
   thread. Publish the handle and cache entry together after a
   successful creation. A failed decode or resource creation
   releases staging resources and leaves no successful cache entry.
   Reserve publication metadata before the existing append-only
   texture upload so a later recoverable metadata error cannot
   strand an unreachable GPU resource.
5. Track encoded bytes read, peak engine-controlled staging bytes,
   live assets and decoded resident or retired bytes. Account GPU
   RGBA payload using the existing texture store. These figures
   exclude driver padding, staging internals and allocator overhead
   unless measured separately.

Error categories should distinguish invalid path, outside root,
missing file, other I/O, unsupported format/layout, decode failure,
invalid data, exceeded limit, unavailable capacity and backend
resource creation failure. Preserve stage and logical key in
developer diagnostics. A missing preload, unsupported format or
corrupt required asset prevents successful activation. Optional
art or sound may be explicitly omitted with a diagnostic by the
application. Backend startup has its own silent-mode policy.

Proposed 010B.1 decode budgets are 32 MiB encoded per PNG, dimensions
at most 4,096 per axis bounded by the device limit, and 64 MiB
final RGBA per image. Allow one synchronous decode at a time.
Budget engine conversion scratch separately, set the PNG decoder's
limits, and gate the input corpus during validation. These are
project admission limits. The decoder's best-effort limit excludes
the application-owned output buffer.
[PNG decoder limits](https://docs.rs/png/0.18.1/png/struct.Decoder.html#method.set_limits)

### API sketch

The following signatures illustrate ownership. `TextureAssets` is
a cache and the upload borrow cannot escape initialization. The
application can retain detailed load errors at its initialization
boundary. If the existing texture-only initializer result cannot
propagate these precisely, propose a narrowly scoped typed-init
adapter for approval, preserving existing entry points.

```rust
let root = AssetRoot::open(game_data_directory)?;
let mut textures = TextureAssets::new(root.clone());
let atlas = textures.load_png(registry, "sprites/pang.png", TextureFilter::Nearest)?;
let generated = registry.create_rgba8([width, height], &rgba, TextureFilter::Nearest)?;
let pop = sounds.load(&root, "sound/pop.wav")?;
let pulse = sounds.insert_pcm(PcmRef { rate_hz: 48_000, channels: 1, samples: &wave })?;
let voice = audio.play(&sounds, pop, VoiceOptions::default())?;
```

There is no general job scheduler. A future loader can read and
decode on a bounded worker, then pass owned checked CPU data to
the existing owner for publish/upload. Represent pending work with
a separate request ID until the resource is valid, with explicit
cancel and dedup behavior. Successful runtime handles retain their
meaning. A real-time audio callback never becomes an asset worker.

## Authored scenes and editor extension

Keep a durable logical reference in each opt-in, versioned
application codec payload. Parse and validate identity and path
shape without GPU or audio I/O. Existing codecs use `SceneResolver`
for authored entity references. Keep filesystem and device access
outside those callbacks. During staging, resolve deduplicated
asset keys using the prepared app catalog, validate atlas regions
against metadata, and install runtime-only components in the
candidate or an app-owned binding table. The world and the retained
authored document still swap only after complete validation. Do
not start voices while staging. A failed scene must leave the live
world, prior catalog and active audio undisturbed. If a later scene
loader needs new removable assets, track candidate acquisitions and
roll back only those. Initial reloading uses the preloaded catalog
to avoid undoing renderer-owned allocations.

For a successful activation, stop explicitly scene-owned loops
on the old scene and replace their bindings. Global music can persist
when the game asks it to. Headless tests can validate authored
references against a metadata fixture or test sound decoding
without making a device. Distinguish a valid sound whose output
is disabled from a missing required asset. ECS components may store
a sound handle or an optional active voice identity. Entity despawn
does not stop an audio voice automatically. Gameplay owns cleanup
of sustained loops. Use the incoming scene's independent bindings
and invalidate game-held entity/voice associations from the old
scene. A future editor can enumerate logical paths, kind, size,
format, duration and diagnostic status. This plan requires neither
a database nor a reflection system.
[Scene ownership and staging](SCENE_ARCHITECTURE.md#loading-ownership-and-activation) ·
[Physics scene replacement](PHYSICS_SCENES.md)
