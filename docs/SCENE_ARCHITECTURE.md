# Scene architecture

The owner approved the overall scene architecture for 008B.1.
The format-independent document model, structural editing, typed
component codecs and staged instantiation are implemented. The optional
version-1 JSON adapter provides authored document loading and saving.
The sandbox integrates both through a selectable authored arena.

## Requirements and terms

An authored scene describes the persistent entities and component data
needed to build a playable starting state. Applications can define their
own persistent component schemas and choose when to instantiate and
activate a scene. The ECS continues to own storage, registration and
runtime identity.

| Concept | Responsibility and lifetime |
| --- | --- |
| Scene document | Authored entity IDs, component records and schema versions. A document can be edited and instantiated repeatedly. The optional JSON adapter saves supported authored values. |
| Scene instance | One runtime world and its original authored bindings. The application may activate it, rebuild it from the document or drop it. |
| ECS World | Owns runtime entities and typed storage. A game can use it without a scene or a file format. |
| Application resources | Cameras, window state, resource catalogs, renderer handles and services. The application controls their lifetime. |
| Runtime-only state | Generated entities, temporary timers, caches and other state created during play. Ordinary ECS components can hold this data. |
| Editor metadata | Display names, folders, selection, undo history and play-mode controls. A future editor owns these concerns. |
| Saved game | A gameplay checkpoint or snapshot with its own schema and policies for transient state, progress and resources. A separate feature. |

Persist the player start, enemy archetype and patrol data, static
environment transforms and visual asset keys. Persist an authored
enemy-to-player reference if the scenario needs it. A designer can
persist an initial cooldown setting while leaving its running countdown
transient. A camera target can be authored by the application, while
the active viewport follows runtime input and window dimensions.
Particles and render caches ordinarily stay in the running world.

Milestone 8 covers reconstruction, authored document I/O and a narrow
sandbox demonstration. General hierarchies, cross-scene imports and
merges, prefab composition, runtime save games, asset loading,
physics, scheduling and editor features have separate scopes.

## Module boundaries

| Area | Responsibility |
| --- | --- |
| `scene::document` | Standard-library envelope, scene-local entity IDs, component keys and structural validation. An opaque payload parameter lets the first assignments test typed fixtures before choosing a file library. |
| `scene::codec` | App-controlled registry of primary component keys, versions and typed reconstruction adapters. Codec errors carry entity and component context. |
| `scene::instance` | Staged reconstruction, scoped ID resolution and ownership of the reconstructed World and bindings. |
| `scene::json` (optional) | Strict JSON parsing, bounded input, deterministic output and same-directory file replacement. |
| Application | Registers game codecs, selects the document, resolves resources, swaps the active instance and drives simulation and drawing. |

Private scene submodules implement these responsibilities. The loader
uses the public ECS API, and application resource validation happens
after instantiation. The ECS has no scene or file format dependency.

### Implemented document model

The public `gamorama5000_engine::scene` module exposes
`SceneDocument<P>`, `SceneEntityId`, `ComponentKey`, `SceneLimits`,
`SceneEntity<P>` and `ComponentRecord<P>`. Use `new` for default
limits, `with_limits` for custom limits or `from_records` to validate
and take ownership of existing records and a supplied last-issued ID.
The input records have public fields. Access to them through a checked
document is shared. `payload_mut` permits editing an existing opaque
payload without changing the record's key or version.

The document supports format version 1. Component schema versions
must be nonzero. The model checks structural validity, including the
counter, uniqueness and collection limits. Codecs and reconstruction
check payload meanings, reference targets and supported schema
versions. Deleting an entity can therefore leave an opaque reference
that will fail instantiation.

The document owns sorted vectors. Import sorts in place without
cloning payloads. IDs and key order are maintained through edits.
Lookups use binary search, issuance appends, and middle insertions or
removals move the following records. That keeps ordering predictable
without a second index. The document tracks the total component count
with checked additions and fixes the collection limits at construction.
Defaults are 16,384 entities, 64 components per entity and 131,072
components in total. A validated key is limited to 128 bytes.
`gamorama5000` is reserved as a namespace. Component keys accept it
syntactically. Application codec registration enforces ownership.

Missing entities return `None` for entity lookup or removal. Component
operations report a missing entity as an error. On a present entity an
absent component returns `Ok(None)` for lookup, mutable payload access,
or removal. Adding a duplicate is an error. Removals return ownership,
failed adds drop the supplied record, and failed imports drop the
supplied records. Fallible reservation errors leave logical state
unchanged and preserve the last-issued ID. User-defined payload
destructors can panic. General syntax, file sizes and data-specific
limits belong to the later I/O and codec layers.

```mermaid
flowchart LR
    Disk["Authored JSON scene file"] --> Doc["Validated scene document"]
    Doc --> Stage["Staged scene instance"]
    Codecs["Application component codecs"] --> Stage
    Stage --> World["World with reconstructed components"]
    Stage --> Map["Scene-local ID bindings"]
    World --> App["Application activates the instance"]
    Map --> App
```

## Persistent identity and references

`SceneEntityId` wraps a nonzero `u32`. IDs are unique within one
document, and the same document can be instantiated into multiple
worlds. Preserve the ID when editing an entity. A persisted
`last_entity_id` high-water mark separates generation from live
membership, so deletion does not let an allocator reuse an ID within
the same document lineage. Zero is the empty initial counter.
The counter is at least the greatest entity ID. Generation uses a
checked increment and reports exhaustion. Gaps are valid. Duplicate
an entity by issuing a new ID and rewriting references within the
copied selection to their corresponding new IDs. A reference from that
selection to an existing entity in the same document remains unchanged.
Copying across documents needs a future explicit remapping operation.

| Option | Trade-off |
| --- | --- |
| Scene-local integer | Four bytes of numeric data before file encoding, short in JSON, deterministic and easy to inspect. Composition needs an explicit scene or instance scope and remapping. |
| UUID-style entity ID | Typically 16 bytes in memory and longer in text. Good for independently authored merges and globally scoped references. Generation, collision policy and deterministic fixture setup carry extra work. |
| User-selected string or path | Readable by default and easy to hand-author. Name changes, namespace collisions and copy semantics make names awkward as durable identity. Keep human labels separate. |

The scene instance stores a private sorted vector of
`(SceneEntityId, Entity)` pairs outside the ECS. This keeps identity
metadata out of archetype signatures and leaves runtime-only ECS
operations independent of scenes. Initial bindings come from the
staged authored rows. Public lookup checks `World::is_alive` before
returning a handle. Any reverse index for export belongs to that
future feature.

```mermaid
flowchart LR
    Id["Scene A entity ID 17"] --> M1["Instance A bindings"]
    Id --> M2["Instance B bindings"]
    M1 --> E1["World A Entity handle"]
    M2 --> E2["World B Entity handle"]
    E1 --> S1["World A token, slot and generation"]
    E2 --> S2["World B token, slot and generation"]
```

A reference field contains a positive integer ID in its owning scene.
The codec interprets it in context, for example `{"target":17}`.
A mandatory reference accepts a present, in-range ID bound to a
staged entity. A nullable optional reference represents no relationship
with explicit `null`. A missing field is valid only when a schema
defines a default. A malformed number, zero, negative number, string,
fractional token, out-of-range ID or missing target is an error.
Unresolved references fail even in optional fields when a non-null
target was supplied. Duplicate IDs fail before any ECS row is created.
Runtime slots, generations and tokens have no document representation.

All identities are bound before decoding starts. Forward and cyclic
ordinary references need one lookup each and no recursion. Loading a
plain target relationship does not require the target's components to
have been decoded. Validate any cross-component constraints after
construction. Hierarchy is a separate schema with a different rule.
If a later codec adds parent links, validate missing parents,
self-parenting and cycles using a bounded iterative traversal before
any transform propagation. Ordinary links can remain cyclic.

## Codecs and schema evolution

`SceneCodecs<P>` is a format-independent registry for explicit typed
opt-in. Applications call `register::<T>(key, version, decoder)`.
The owned decoder implements
`Fn(&P, &EntityResolver<'_>) -> Result<T, DecodeError> + 'static`.
It can capture owned configuration and the registry can be reused
through a shared borrow. Function pointers also satisfy this contract.
The stored callback must outlive temporary borrows. The payload type
requires no static lifetime, serialization or thread-safety trait,
and the registry does not require thread-safe callbacks. Decoders
should treat their payload as read-only and avoid externally visible
side effects. A staging world cannot roll back such side effects.

The registry stores a sorted vector with one entry per primary key
and a private `TypeId` for each concrete component type. Registration
uses a binary search for the key and a linear scan for an existing
Rust type, then reserves before inserting. Shifting records costs
linear time and avoids a second index. Inspect supported versions
with `version(&key)` or iterate `schemas()` in stable key order.
A failed registration consumes the declaration, drops the decoder,
and leaves existing entries intact. Fallible vector reservation
errors preserve their standard error source. Infallible boxing and
arbitrary destructor panics are outside that guarantee.

Type erasure lets one vector store entries for different types.
Registration creates a typed World registration function and a boxed
reconstruction callable with a common signature. The callable still
knows `T` internally. It calls the application decoder to get a
concrete value, checks whether the runtime target already has that
component using `World::get::<T>`, then moves the value into ECS storage
with `World::insert`. The check and insertion use one exclusive World
borrow. An existing component produces a conflict and remains intact.
An error from the decoder never inserts a partial value. An owned
decoded value discarded after the target check is dropped normally.
Reconstruction uses a key lookup, the decoder's work, and ordinary ECS
point access and insertion.

The callback receives only a shared payload and a read-only resolver.
`EntityResolver::lookup` returns a mapped handle if available.
`EntityResolver::require` returns a typed missing-reference error and
converts to `DecodeError` through `?`. In an optional field, absence
belongs to the schema. Apply `require` to a supplied ID so an unresolved
target cannot be mistaken for absent data. Scene internals construct the
resolver. The staged loader will supply its mapping of already spawned
live entities in the same world.

Decoders can build strings, non-Copy and non-Clone components and
zero-sized markers. A codec for resource-backed data should decode a
stable description or key and let the application bind its resource
separately. Authored-document saving needs no encode callback.

```mermaid
flowchart LR
    Code["Application registers Target codec"] --> Registry["Stable key plus version to typed adapter"]
    Record["Component record and payload"] --> Registry
    Registry --> Decode["Validate payload and build Target"]
    Ids["Read-only authored ID resolver"] --> Decode
    Decode --> Insert["World insert with the concrete type"]
```

Attaching persistence metadata to ECS registration would make
format and schema policy concerns of the storage layer. A Rust trait
can offer convenient defaults later, but a plain trait implementation
does not create the application registry or select a wire key. Explicit
functions let an application adapt a third-party type, map entity or
asset references and choose which fields are authored. A derive
can reduce boilerplate for an approved data-transfer struct later.
The existing `Component` bound remains sufficient and independent
of `Serialize`, `Deserialize`, `Copy` and `Clone`.

Use explicit namespaced keys such as `demo.enemy_target`, composed of
lowercase ASCII segments containing letters, digits or underscores
and separated by dots. Reserve a dedicated engine namespace for any
future engine-provided schemas. Keep the wire key stable when Rust
types or modules are renamed. In v1 each registered Rust type has
one primary key. Reject duplicate keys and duplicate primary
registrations for one type. Application registration also rejects an
exact first segment of `gamorama5000`. A key such as
`gamorama5000_custom.health` is available to applications.
File identity and ordering use keys,
never `TypeId`, diagnostic Rust names, registration order, ECS
component IDs, table IDs or memory layout.

The envelope has a `format_version`. Each component record has a
separate `version`. The registry's `validate_document` checks key and
exact version compatibility against a checked document, in its
canonical entity and component order. It returns the first error
without calling any decoder or creating a World. Errors identify
the authored entity, key and supplied version, and include the
expected version when it differs. Decoders handle payload validity
and application constraints. They can attach a message or an
underlying error through `DecodeError`. Reconstruction distinguishes
decode, runtime target access, conflict and insertion failures.
Future compatibility can add explicit readers for selected old payload
versions that normalize into the current type. Those readers can map
a renamed field, supply a default for a new field, discard a known
removed field or translate a replaced representation. A Rust type
rename needs no wire change. A wire-key rename needs an explicit
format upgrade or legacy-key adapter that rejects both old and new
keys occurring together. Future editor round-tripping of unknown
records can retain opaque data in a separate document workflow with
clear review and validation before play. The initial runtime loader
fails on unknown or future data so it cannot silently change gameplay.

The public ECS APIs already provide registration, empty spawn,
typed insert and typed get. Repeated inserts avoid the eight-value
bundle limit and reconstruct the complete signature. Codec and ECS
registration order need no persistent relationship. For a possible
export, checking the registered codecs with typed get discovers
their present components in predictable key order at a cost
proportional to selected entities times registered codecs. No private
columns, storage pointers or dynamic ECS insertion API are needed.

## Authored format and dependencies

| Format | Authoring and interchange | Schema and execution trade-offs |
| --- | --- | --- |
| JSON | Readable, widely supported outside Rust and diffable with fixed pretty printing. Standard JSON has no comments. | Explicit keyed records and an open payload tree work well for independent application codecs. Text parsing and numbers cost more bytes and work than compact representations in some workloads. |
| RON | Comments and syntax close to Rust types. Human-diffable. Outside-Rust tooling is less common. | Serde integration is useful with typed payloads. RON documents restrictions for self-describing traversal and round-trips through `ron::Value`, which complicate generic component payloads. |
| Postcard binary | Compact wire representation with a documented stable v1 encoding. Editing, debugging and Git diffs need separate tooling. | Uses Serde and depends on a shared schema for decoding. A stable wire encoding leaves component versioning and unknown-data framing to the application. Consider a binary build artifact only if measured startup or size warrants it. |


Strict UTF-8 JSON is the version-1 authored format. JSON is convenient
for text diffs and external tools. Arrays retain authored entity and
component records until their IDs and keys can be checked for duplicates.
The format keeps payload schemas application-defined.

Enable the optional engine feature in an application manifest.

```toml
gamorama5000-engine = { path = "path/to/crates/engine", features = ["scene-json"] }
```

The owner approved exact versions Serde 1.0.229 and serde_json 1.0.154.
Both enable `std` explicitly with default features disabled. serde_json
also enables `float_roundtrip`. Both use MIT OR Apache-2.0 licenses.
The active adapter graph also includes serde_core 1.0.229 (MIT OR
Apache-2.0), memchr 2.8.3 (Unlicense OR MIT), itoa 1.0.19 (MIT OR
Apache-2.0) and zmij 1.0.23 (MIT). The adapter uses Serde visitors and
borrowed serialization wrappers without derive. This keeps serialization
traits out of the ECS and the format-independent scene API.
[Serde source package](https://docs.rs/crate/serde/latest/source/Cargo.toml.orig) ·
[serde_json release](https://github.com/serde-rs/json/releases/tag/v1.0.154) ·
[serde_json features](https://docs.rs/crate/serde_json/latest/features)

Cargo features are additive across uses of the same crate version.
The engine leaves `preserve_order`, `arbitrary_precision`, `raw_value`
and `unbounded_depth` disabled. If another dependency enables
`preserve_order`, the writer still sorts keys at each payload object.
If another dependency enables `arbitrary_precision`, serde_json can
present numbers through the visitor's map callbacks. The adapter checks
whether `Number::from_u128(u128::MAX)` is supported and returns
`UnsupportedNumberConfiguration` before any parsing or file operation
in that configuration. This preserves the meaning of literal payload
objects and makes the incompatibility explicit. Applications that need
serde_json's arbitrary-precision mode in the same dependency graph
cannot use this adapter in that configuration. The focused tests
verified both unifications. The adapter uses no raw-value pathway and
keeps serde_json's internal recursion guard enabled.
[Versioned number parser](https://raw.githubusercontent.com/serde-rs/json/v1.0.154/src/de.rs) ·
[Versioned JSON number API](https://docs.rs/serde_json/latest/serde_json/value/struct.Number.html)

### JSON version 1 example


```json
{
  "format_version": 1,
  "last_entity_id": 3,
  "entities": [
    {
      "id": 1,
      "components": [
        {"key": "demo.player", "version": 1, "data": null},
        {"key": "demo.sprite", "version": 1, "data": {"asset": "demo.hero"}},
        {"key": "demo.transform2d", "version": 1, "data": {"x": 32, "y": 48}}
      ]
    },
    {
      "id": 3,
      "components": [
        {"key": "demo.enemy_target", "version": 1, "data": {"target": 1}},
        {"key": "demo.health", "version": 1, "data": {"initial": 20}}
      ]
    }
  ]
}
```

ID 2 was issued earlier and is absent here. All `demo.*` keys
belong to the application. The shape of a 2D transform is one schema.
A 3D game could choose its own struct and coordinate conventions.

The root requires `format_version`, `last_entity_id` and `entities`.
The document format version describes the complete wire envelope and
must be 1. The high-water mark is the unsigned last-issued ID. It may
be zero for an empty initial document. Each entity requires `id`
and `components`. IDs are positive `u32` values. A component record
requires `key`, `version` and `data`. Keys use the existing
namespaced key syntax. A component's positive `u32` schema version
applies only to its key and is checked by codecs during staged loading.
`data` may be any supported JSON value, including explicit `null`.
Each structural object requires the fields listed above and rejects
unknown fields. The checked document validates duplicate entity IDs
and duplicate component keys. The tracked example fixture adds
references, Unicode and a null payload.
[Golden JSON fixture](../crates/engine/testdata/scene-v1.json)

### Adapter API and parsing

Use `scene::json::{parse_json, read_json, encode_json, write_json}`
with `JsonSceneLimits`. The in-memory functions work with UTF-8 bytes.
File reads and writes accept a path. The document type
`JsonSceneDocument` is an alias for `SceneDocument<JsonValue>`.
`JsonValue` and `JsonNumber` are re-exported for application codecs
and programmatic payloads. The public module has a compiling example
that parses, decodes, mutates an ECS component and saves authored data.
A file reader can preserve unknown application schemas. The application
calls `instantiate` with its registry separately.

Visitors read property names as decoded strings. Structural visitors
track fields as they are read. The recursive payload visitor checks
the current map before reading or inserting a value, including objects
inside arrays. Escaped forms of a property name compare by decoded
name. Checking after conversion to a generic map would lose duplicates.
Excess entity or component records fail in their Serde sequence seed
before the record begins decoding. The parser checks UTF-8 and accepts
only JSON whitespace after one complete root. Malformed data and
adapter policy failures retain parser line and column when available.
Structural fields and array positions are recorded, and entity IDs are
included when the input has supplied them. Checked document validation
also supplies context for authored invariant failures.

Structural numbers require unsigned decimal integer tokens and must
fit in `u32`. Fractional and exponent forms, negative zero, quoted
numbers and out-of-range numbers are rejected. Payload integers within
the signed or unsigned 64-bit range are exact, using the signed range
for negative integers. Larger integer tokens may decode as finite
binary64 and lose integer precision. Fractions and exponent notation
use binary64 rounding and tiny magnitudes can underflow. NaN and
infinity spellings and magnitudes that overflow binary64 are rejected.
`float_roundtrip` preserves the bits of supported finite values,
including negative floating-point zero and subnormals, across
write/read. The file does not preserve numeric token spelling or
arbitrary decimal precision. Application codecs validate domain-specific
ranges. Applications reading large unsigned integers in JavaScript may
need tooling that preserves integers beyond its safe integer range.
[JSON specification](https://www.rfc-editor.org/rfc/rfc8259) ·
[Serde visitor guide](https://serde.rs/impl-deserialize.html) ·
[serde_json Number](https://docs.rs/serde_json/latest/serde_json/value/struct.Number.html)

Default input and output size limits are each 8 MiB. File reads check
the actual bytes and use up to one probe byte beyond the limit. The
default maximum nesting depth is 32 and the maximum configurable
depth is 64. The root object counts as one level. Each nested object
or array adds a level, including empty containers. Scalars do not
add levels. The deepest structural object, a component, is level
five. Parser and writer use this same convention. The existing
`SceneLimits` defaults are 16,384 entities, 64 components per entity
and 131,072 total components. These constraints apply to JSON
files and the checked document, while the ECS has its own limits.
Encoded size measures file data. Parser scratch storage, map nodes,
decoded strings and collection capacity add memory. The adapter uses
fallible reservation for file input and record and payload arrays
where available. Some allocations in Serde, maps, strings and output
buffers are infallible at the API level.


## Loading, ownership and activation

`instantiate(&document, &codecs)` constructs a format-independent
`SceneInstance`. The instance owns its reconstructed components
through one runtime `World` and owns its forward bindings separately.
The source document and registry are shared during construction and can
be dropped afterward. The instance has no payload type parameter, and
the payload may borrow local data. Decoders produce typed components
that satisfy the existing ECS ownership bounds. Components do not need
to implement `Clone`.

1. Preflight the checked document's schemas using `validate_document`.
   Unknown keys and unsupported versions fail before creating a World
   or calling a decoder. Document construction and editing already
   enforce structural invariants.
2. Create a fresh `World` with `World::try_new`, fallibly reserve space
   for every authored binding, and register codec types in key order.
3. Spawn an empty runtime entity for every authored row in ascending
   ID order, including rows with zero components. Append the binding
   for each row.
4. Decode and insert each component through the existing typed codec
   boundary in canonical entity and key order. The resolver borrows the
   completed bindings while the loader mutably borrows the separate World.
   All handles are initially live and same-world. Insertion preserves
   those handles, so construction-time lookup only searches the bindings.
5. Return the instance once every component has been reconstructed. The
   application decides whether and when to activate it.

For `n` authored entities, binding construction takes `O(n)` time and
`O(n)` storage independently of the highest issued ID. Binary search takes
`O(log n)` per reference. With `c` records, `k` registered codecs and `r`
resolver calls, the loader's document and registry traversals, key
lookups and binding work take `O(n + k + c log(k + 1) + r log(n + 1))`
excluding callback and ECS costs. The World owns its own allocation,
registration and migration costs. Each application-defined decoder can
do additional work.

### API and activation

`world()` and `world_mut()` borrow the World for ordinary ECS operations.
`resolve(id)` returns the original runtime handle only while the current
World validates its token, slot and generation. Slot reuse keeps the old
binding invalid. Lookup fails against a replacement World. Deliberately
restoring the original World lets its still-live handles resolve again.
`binding_count()` includes
every authored binding created at instantiation, even after despawning
its entity. Runtime-only spawns have no binding. An in-memory example
with two components, a forward reference and a runtime mutation is
compiled with the `instantiate` API documentation.

Use the same retained document to reset. The application constructs a
candidate, checks game rules and resources, replaces the active instance
at a safe boundary, drops the old instance, and clears or rebinds cached
runtime handles and queued commands. The following application-side
fragment assumes resource validation borrows `app.resources` and uses the
application's error type.

```rust
let candidate = instantiate(&document, &codecs)?;
validate_game_resources(&candidate, &app.resources)?;
let old = std::mem::replace(&mut app.active_scene, candidate);
drop(old);
// Clear or rebind cached runtime handles and queued commands here.
```

Each instance has a distinct World and runtime handles, even when two
instances use the same document. Use authored IDs for persistence and
keep runtime handles within their owning World. Application resources
retain their own lifetimes. For example, a texture handle belongs to its
renderer and an authored scene can refer to a stable asset key instead.

### Recoverable errors and isolation

`SceneInstantiationError` distinguishes schema preflight, World creation,
binding reservation, component type registration, empty entity spawning
and component reconstruction. It retains the typed cause through
`Error::source`. Spawn errors include the authored ID. Codec errors
retain the key and version and include the authored ID for individual
records. A missing-reference cause also contains the target ID.

On a recoverable error, locally staged data drops and no instance is
returned. The loader has no active World to mutate. This guarantee covers
returned errors from the staging operations. It excludes decoder or
destructor panics, infallible allocation failure, and external effects
of application callbacks or payload interior mutability. A destructor
panic while dropping the old World after activation cannot undo the swap.

### Observed intermediate archetypes

Incremental typed insertions move entities through intermediate archetypes.
The 008B.3 headless release observation on Windows used a common signature
of two `u32` components and a marker, and a mixed fixture with position
on every entity, health on every second and the marker on every third.
Setup, checks and drop were outside the timed span. Each row summarizes
three constructions after warm-up. All authored records were checked in
the resulting World.

| Fixture | Entities | Components | Populated / empty | Live inline bytes | Reserved ECS bytes | Observed ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Common | 1,000 | 3,000 | 1 / 3 | 8,000 | 41,856 | 0.398–0.424 |
| Mixed | 1,000 | 1,833 | 4 / 4 | 6,000 | 47,584 | 0.235–0.238 |
| Common | 10,000 | 30,000 | 1 / 3 | 80,000 | 656,256 | 4.034–4.123 |
| Mixed | 10,000 | 18,333 | 4 / 4 | 60,000 | 566,752 | 2.503–3.265 |

Empty counts include the initial empty-world archetype. Reserved ECS
bytes are capacity-derived estimates that exclude the scene binding
vector, heap allocations owned by components and other costs listed in
`WorldDiagnostics`. These are bounded observations. Raw output and the
exact command are in `evidence/008b3/stage-C-release-observations.txt`.
Direct final-archetype construction would need a new initialization and
identity binding design and remains future work.

## Authored saving and file error policy

The writer saves the authored document. Gameplay changes, runtime-only
entities and transient components live in the instance and do not
appear in saved authored data. Applications that need to save gameplay
progress would define a separate snapshot schema and selection policy.

The output is pretty UTF-8 with two-space indentation and a trailing
newline. Structural fields use a fixed order. Entity IDs and
component keys are ascending, payload object keys are explicitly
ordered by decoded string, and array order is retained. Both memory
and file writers validate programmatically edited documents against
the configured collection, depth and byte limits. They use one
bounded serializer. The output is deterministic for supported values
and is intended for authored storage and readable diffs.

File output first validates the document and serializes to a bounded
counting sink. It then exclusively creates a unique file next to the
destination, writes bounded bytes, flushes, syncs and closes that file
before one same-directory rename. The destination stays untouched
through the preflight, write, flush and sync phases. The temporary
file is removed on a recoverable failure where possible. Replacement
never falls back to deleting the destination. A crash, process exit
or cleanup permission error may leave a temp file. Use a destination
directory controlled by the application. Concurrent writers have
no coordination or conflict detection. If their replacements succeed,
the later one can overwrite the earlier result.

On the tested Windows NTFS workspace, saving to a new file and replacing
an existing file both succeeded. Holding the destination open without
delete sharing produced `PermissionDenied` with raw OS error 5 during
replacement. The old bytes remained intact and the temporary was
removed. Retrying after closing the handle succeeded. Network filesystem
and other platform behavior can differ. File sync alone provides no
directory metadata sync or universal power-loss guarantee.
[Rust rename semantics](https://doc.rust-lang.org/std/fs/fn.rename.html) ·
[Rust file sync semantics](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all)

| Failure | Policy and context |
| --- | --- |
| Open or read failure | Report operation, path and underlying I/O error. |
| Invalid UTF-8 or malformed JSON | Report byte offset for UTF-8 failures or parser location for malformed JSON. |
| Duplicate properties, invalid structural fields or depth and count limits | Report the issue, record context and parser diagnostics when available. |
| Unsupported file version or document invariant | Preserve the typed `SceneError`. |
| Output bounds or serialization failure | Fail before replacement. Remember the destination path for file saves. |
| Temporary-file creation, write, flush, sync or replacement failure | Report operation, destination, associated temporary path if available and the underlying I/O error. |
| Unknown component schema, invalid payload or dangling reference | The separate codec and staging API reports schema and authored record context without changing an active instance. |

### Bounded release observations

This in-memory characterization used Windows x86-64 MSVC,
rustc 1.100.1 and an Intel Core i9-12900KF. Fixtures contain integer
health on every row, a short string on every third row and a null
marker on every seventh. Fixture generation, verification and
destruction were outside timed spans. Each range covers three trials
after one warm-up. These samples are exploratory and exclude filesystem
operations.

| Entities | Component records | Encoded bytes | Parse ms | Encode ms | Instantiate ms | Parse then instantiate ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | 1,475 | 217,978 | 0.501–0.584 | 0.470–0.476 | 0.221–0.239 | 0.763–0.773 |
| 10,000 | 14,761 | 2,203,583 | 5.132–5.289 | 4.602–4.776 | 2.217–2.342 | 7.591–8.789 |

Selected retained document storage at 10,000 entities included
320,000 bytes of live entity records, 2,560,000 bytes of component
vector capacity and 36,294 bytes of payload string capacity. This
subset excludes record keys, unused root vector capacity, allocator
overhead, input/output buffers, parser scratch and ECS storage. It
illustrates why the byte limit and total memory are different
quantities. No peak process memory was measured. Logs and the exact
command are in `evidence/008b4/stage-D-release-observations.txt`.



## Sandbox scene integration

The selectable `--scene` mode loads a tracked 14-entity arena or a
path from `--scene-file`. The sandbox enables the engine's existing
`scene-json` feature. An application using the engine independently
still chooses whether to enable it. This mode defines the version-1
position, speed, visual, player, enemy, target and name schemas in the
sandbox crate. A positive persistent target ID can refer forward to a
later row. The target decoder stores the resolved runtime handle.

The application keeps the accepted authored document beside its staged
runtime instance and cached player handle. It reads a candidate,
instantiates it with the existing codecs, then validates its roles,
required components, target positions and visual catalog. Initial
load and reload use this same sequence. Only a successful candidate
is published. Reset reuses the retained document and replaces only
the runtime instance. The saved output is authored data kept at a
separate path. Reset, reload and save are explicit synchronous
operations. A rejected candidate leaves the active scene available.
[Sandbox controls, schemas and smoke steps](../README.md#authored-scene-sandbox)

The camera, pause and target-line controls are application state
outside the accepted document and instance. Player movement uses
normalized input and elapsed time. The enemy pass reads all target
positions, then applies its calculated movements through ordinary ECS
access. A destroyed target is skipped. Scenery is decorative and
has no collision rules.

The sandbox validates stable visual keys before activation.
Window/GPU startup creates one immutable procedural player texture
through the engine texture registry. The existing draw API
uses it alongside the existing primitive commands. The handle is
kept with the drawing resources, so resets and reloads reuse it.
The visual catalog is a small sandbox mapping. All rendering, input,
timing, ECS and scene loader code remain in their existing subsystems.

### Milestone 8 acceptance evidence

The headless tests use the actual authored fixture, codecs and ECS.
They verify exact player and enemy values, sparse and forward
references, candidate validation, preservation after a rejected reload,
fresh bindings, reset without reading disk, authored-only saving and
simulation behavior.

The Windows 96-DPI smoke run showed the arena and controls in a native
1280 × 720 client. It verified motion, pause, camera controls, reload,
screen preservation after malformed input, authored saving, resize,
minimize/restore and clean close. Profile counters stayed at one
texture upload across repeated replacements. The recorded CPU
samples are observations of the update callback and redraw, including
application-side presentation work. Native verification used the local
NVIDIA GeForce RTX 5070 with Vulkan. External review and owner smoke
acceptance are still pending. The raw evidence is under
`evidence/008b5/`.


## Future integration

009B.3B.1 adds `instantiate_physics` as an optional consumer of the
generic staging pass. It transfers the staging world and authored
bindings to a scene instance with one `PhysicsRuntime2d`. Physics
descriptions decode through a reserved engine codec and are consumed
while building physical objects on the existing entities. The ECS
reference resolver, authored document, and generic instance API remain
available. New authored saves can use the no-overwrite `write_json_new`
operation. [Authored physics scenes](PHYSICS_SCENES.md)

Stable asset keys are application-defined strings resolved through
a catalog, even if the first catalog is just a sandbox lookup table.
Project-relative paths can be an application policy later. Resolving
paths, traversal outside project directories, image decoding and
GPU upload should belong to the resource layer, not raw parsing.
Transforms, sprites, camera targets and gameplay values are codecs
appropriate to a particular game. Mesh and texture keys can follow
the same convention when those systems exist.

An editor can edit and duplicate authored records, add display names,
track undo or redo and instantiate a separate play-mode world. Both
editor labels and prefab overrides will need approved schemas rather
than implicit ECS behavior. Future scene instances and prefabs can
introduce an explicit outer namespace or document identity if
cross-document references prove useful. The initial integer IDs
are scoped to the document and leave that choice open.

## Feasibility evidence

The isolated test program uses the standard library and the existing
engine library. Its four in-memory payload shapes are test fixtures,
not a production parser or data format. The registry erases callables
that use concrete types and interacts with the real World only via
public APIs. Six tests passed. They verified numeric, owning string,
marker and reference encode/decode; a forward reference and a cyclic
pair; independent world handles with equivalent relationships; duplicate
and unsupported records; active-world preservation after late staged
failure; ten persistent components on one entity; and omission of
unregistered runtime-only codecs. The encode probe rejected a runtime-only
target and a destroyed target. It does not establish a runtime-export
API, allocation limits, file operations or a metadata schema.

Run from the workspace root in Windows PowerShell:

```powershell
$out = 'target/008a0'
New-Item -ItemType Directory -Force $out | Out-Null
cargo test --offline --locked -p gamorama5000-engine --doc -vv 2>&1 |
    ForEach-Object { $_.ToString() } | Set-Content "$out/engine-link.txt"
$line = Get-Content "$out/engine-link.txt" |
    Where-Object { $_ -match 'rustdoc\.exe .*--test .*--extern gamorama5000_engine=' } |
    Select-Object -Last 1
$engine = [regex]::Match($line, '--extern gamorama5000_engine=(\S+\.rlib)').Groups[1].Value
$search = foreach ($match in [regex]::Matches($line, '-L ((?:dependency|native)=\S+)')) {
    '-L'
    $match.Groups[1].Value
}
rustc --edition 2024 --test -D warnings --extern "gamorama5000_engine=$engine" @search investigations/scene-feasibility/main.rs -o "$out/scene-proof.exe"
& "$out/scene-proof.exe" | Tee-Object "$out/feasibility-test.txt"
```

## Proposed implementation sequence

| Assignment | Scope and dependencies | Acceptance and exclusions |
| --- | --- | --- |
| 008B.1 Document model and identity, implemented | Format-independent model, public ID and key types, structural validation and explicit in-memory ID issuance. Payloads remain opaque. | Tests cover duplicate and zero IDs, high-water mark validation and exhaustion, repeated component keys, deterministic canonical ordering and cap boundaries. No codecs, files or ECS changes. |
| 008B.2 Typed codec registration, implemented | Public registration and schema inspection, read-only resolver and internal typed registration/decoding/insertion. | Tests reject duplicate primary keys and Rust types, unknown keys and versions. They verify owning and marker components, absent or dangling references, typed insertion and conflict preservation. |
| 008B.3 Staged instantiation, implemented | Create a fresh instance after schema preflight. Bind all entities, reconstruct with typed codecs, then return the complete instance to the application. | Tests cover sparse IDs, forward and cyclic links, optional and invalid references, ten component types, independent worlds, stale bindings and failure isolation. |
| 008B.4 JSON and document saving, implemented | Optional JSON adapter, strict bounded parser, deterministic serialization and same-directory file replacement. | Tests cover golden bytes, malformed and excessive input, nested duplicates, exact supported numbers, staged codec integration and Windows locked-destination preservation. |
| 008B.5 Sandbox integration, implemented | Selectable authored arena with application-defined codecs, staged activation, reset, reload, authored saving and application-owned textures. | Headless tests and Windows smoke verification completed. External review and owner acceptance are pending. |

## Remaining owner approvals

- Review the 008B.5 handoff and complete the owner's Windows smoke check
  before accepting Milestone 8.
