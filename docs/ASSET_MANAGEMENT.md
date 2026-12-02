# Asset management

010B.1 provides reusable synchronous asset access and optional
static PNG textures. Enable engine feature `asset-png` for PNG
decoding and the cache. `AssetRoot`, `AssetPath` and bounded file
reading work without it. The optional audio file loader uses the same
root and logical-path policy. [Production audio file loading](AUDIO.md#sound-data-file-policy-and-budgets)

## Configure and read assets

Choose the deployment or development content directory explicitly.
`AssetRoot::open` canonicalizes it and requires a directory. Once
opened, future reads use that absolute location even if the process
working directory changes. An `AssetPath` borrows a validated logical
string. It accepts 1–512 bytes of lowercase ASCII letters, digits,
underscores, hyphens and dots within nonempty forward-slash-separated
components. It rejects absolute, drive and UNC paths, backslashes,
dot/traversal components, trailing dots, reserved Windows names
including names with extensions, and other characters. It preserves
the supplied spelling.

Every file operation resolves the target to a canonical path, verifies
component-wise containment and requires a regular file. In-root links
can deduplicate when the OS returns an identical path. Links resolving
outside the root are rejected. The cache does not lowercase native paths.
Package spelling should be consistent across filesystems. Case-insensitive
lookup behavior and hard links can produce distinct native cache keys
for the same bytes. Regular-file checks are repeated on the opened
file. Filesystem races, junction changes and concurrent replacements
remain outside the supported developer-managed/package trust boundary.

`AssetRoot::read` checks open-file metadata and reads up to the cap plus
a one-byte overflow probe. Asset byte storage uses fallible reservations.
The encoded-byte budget applies to the actual bytes even when file
metadata understates them. An OS failure returns structured I/O detail.
Recoverable vector/cache/store reservations and texture failures return
typed errors. Allocation by std path operations, diagnostics, PNG
internals and GPU libraries can still abort on allocator exhaustion.
OS termination and devices failing outside recoverable scopes also
sit outside logical rollback.

```rust,no_run
use gamorama5000_engine::assets::{AssetError, AssetPath, AssetRoot};

fn load_intro(content_directory: &std::path::Path) -> Result<Vec<u8>, AssetError> {
    let content = AssetRoot::open(content_directory)?;
    content.read(AssetPath::new("audio/intro.wav")?, 1024 * 1024)
}
```

`AssetError` exposes the operation's stage, matched kind and validated
logical path when available. Match `AssetErrorKind` to route missing
or invalid files, unsupported formats/layouts, limit or reservation
failures, decode errors, GPU failures, and foreign cache ownership.
A first-party caller can keep the typed error until the existing
texture initializer boundary, then convert it into the detailed
diagnostic accepted by that signature.

## PNG decoding and upload

- Supported input includes static RGB/RGBA, grayscale, grayscale-alpha
  and indexed PNG with palettes and tRNS transparency. Eight-bit
  samples are supported. Grayscale and palette additionally support
  one-, two- and four-bit inputs. Adam7 is supported. APNG, 16-bit
  samples and other formats are rejected.
- Output is tightly packed, top-down RGBA8 with straight alpha. The
  renderer treats authored colors as sRGB. Embedded profiles, gamma,
  chromaticity and related metadata do not trigger color conversion.
- Each load uses at most 32 MiB encoded, 4,096 pixels per dimension
  capped again by the upload device, and up to 64 MiB RGBA output. Each
  call is synchronous with one active decode for a mutable cache.
  Separately, the PNG decoder receives a 16 MiB best-effort limit for
  its accounted internals. This is not a process memory ceiling.
- The chunk envelope rejects animation chunk types, malformed lengths,
  unknown critical chunks and trailing bytes after the required empty
  IEND. The decoder validates pixel data and its `finish` reads
  through IEND before an upload is allowed. Critical chunk CRC and the
  decoder's enabled image checks catch corruption. png 0.18.1 can skip
  corrupt or unsupported ancillary chunks. Text and ICC expansion are
  intentionally disabled. This checker is not a full PNG conformance
  checker.
- Expanded RGB/gray data occupies the start of the final RGBA buffer.
  It is expanded backwards in place once. Existing RGBA is reused
  directly. Encoded input is released before upload, and decoded
  pixels are released after registration. Byte counters describe vector
  capacities and payload sizes. Decoder internals, allocator overhead,
  read scratch (8 KiB), and driver staging are separate.

`TextureAssets` caches by canonical file and `TextureFilter`. Cache
hits validate renderer owner and return the same `TextureHandle`.
Binding happens on the first successful load. A second renderer's
registry is rejected before filesystem resolution or lookup. Equal
keys keep the original metadata and handle even if file contents
change. Lookups still resolve the file, so a deleted path fails
resolution. A different sampler can require its own upload.
Atlas regions use the same handle with separate draw coordinates.
The GPU owner is the existing registry and its 4,096 texture and
256 MiB RGBA payload caps still apply. There is no live GPU removal,
eviction or replacement. The cache reserves publication memory and
the registry reserves its append before upload. Failed loads do not
publish successful handles, and are retried normally after repair.

```rust,no_run
# use gamorama5000_engine::{TextureFilter, TextureHandle, TextureRegistry};
# use gamorama5000_engine::assets::{AssetError, AssetPath, AssetRoot, TextureAssets};
fn preload(registry: &mut TextureRegistry<'_>, root: AssetRoot) -> Result<TextureHandle, AssetError> {
    let mut textures = TextureAssets::new(root);
    let path = AssetPath::new("sprites/atlas.png")?;
    let (atlas, first) = textures.load_png(registry, path, TextureFilter::Nearest)?;
    let (reused, second) = textures.load_png(registry, path, TextureFilter::Nearest)?;
    assert!(!first.cache_hit && second.cache_hit && atlas == reused);
    Ok(atlas)
}
```

Generated RGBA8 continues through `TextureRegistry::create_rgba8`.
In authored data, preserve a logical path plus region. During staged
startup or reload, resolve it against the application's preload
catalog and validate the region. A missing required key prevents
activation. The sandbox demonstration checks this at startup,
without changing scene schemas or codecs. Existing scenes keep their
own staged replacement path. New GPU textures outside the preload
catalog require a new run.

## Demo and fixture provenance

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features asset-png -- --assets
cargo run --offline --locked --release -p gamorama5000-sandbox --features asset-png -- --assets --scene-texture sprites/unloaded.png
```

Run from the checkout or set `--asset-root DIR` to a suitable directory
containing `sprites/atlas.png`. The test image loads from disk.
The top panel displays nearest, linear and generated RGBA8 specimens.
The world reuses two atlas regions in 65 independently transformed
sprites. Arrow keys pan. Q/E rotate, Z/X zoom, R resets, and WASD moves
the generated marker. Output reports the real upload count and
asset lookup, read, decode, conversion and registration observations.

The atlas and correctness fixtures are independently authored from
simple pixel geometry and exact sample values. A Python standard-library
generator writes IHDR, IDAT and IEND chunks around zlib-compressed
rows, including an Adam7 fixture. It uses no external artwork.
[Deterministic fixture generator](../sandbox/tools/generate_asset_fixtures.py)

```powershell
python -B sandbox/tools/generate_asset_fixtures.py
python -B sandbox/tools/generate_asset_fixtures.py --baseline evidence/010b1/fixtures
Copy-Item sandbox/assets/sprites/atlas.png evidence/010b1/fixtures/sprites/atlas.png
cargo run --offline --locked --release -p gamorama5000-sandbox --features asset-png -- --assets --asset-root evidence/010b1/fixtures --measure-loads
```

Measurements are release startup observations. Lookup includes
canonicalization and cache search, and cache hits skip file reads
and registration. File reads may use the OS cache. Decode includes
envelope checks, decoding and bounded destination allocation.
Conversion refers to engine-side in-place RGBA expansion; expansion
inside png is included in decode. Registration measures CPU-side
resource creation and queue staging, with no GPU timestamp or GPU
execution measurement. See the preserved evidence for exact samples,
screenshot captures and executable identity.
[Evidence](../evidence/010b1)


### Initial Windows release observations

Two starts with the same RTX 5070/Vulkan executable produced the
following ranges in microseconds. Each row has one uncached
application load and one cache hit per start. The atlas row uses
nearest filtering. The measurement app registered two atlas bindings
(one for each filter), three size probes, and one separately counted
generated texture in each run.

| PNG | Encoded bytes | RGBA bytes | Staging vector bytes | Read µs | Decode µs | Conversion µs | CPU registration µs | Cache-hit lookup µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 64 × 32 RGBA atlas | 260 | 8,192 | 8,452 | 125–3,673 | 51–84 | 1.1–1.2 | 104–119 | 116–137 |
| 64 × 64 RGB | 12,202 | 16,384 | 28,586 | 63–4,266 | 42–44 | 3.8–4.3 | 31–48 | 104–157 |
| 256 × 256 RGB with tRNS | 102,101 | 262,144 | 364,245 | 159–4,193 | 660–787 | 0.1–1.0 | 68–69 | 165–192 |
| 1,024 × 1,024 RGB | 810,583 | 4,194,304 | 5,004,887 | 398–4,925 | 2,715–3,109 | 846–961 | 247–471 | 191–279 |

The file-read variation is observed. The reason was not isolated
and disk-cache state was uncontrolled. Decode and conversion work
rise with pixel count and image layout. Hits still pay for path
canonicalization. These small samples establish scale and stage
boundaries without characterizing tail latency.
[Raw baseline CSV](../evidence/010b1/baseline.csv) ·
[Final native atlas capture](../evidence/010b1/native-final/atlas.png)
