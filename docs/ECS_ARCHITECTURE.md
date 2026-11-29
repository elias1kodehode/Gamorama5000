# Production ECS architecture

The owner approved the architecture from Assignment 007B.0 for staged
development. Assignments 007B.1 and 007B.2 implement entity identity,
registration, dynamic archetype storage, the entity lifecycle and typed
point access. The query and command sections describe later assignments.

## What carries over from the prototype

The controlled comparison favors archetype storage for heavy multi-component
traversal. It also measures higher costs for membership edits, some point
accesses, and retention after world contraction. Retain contiguous typed columns,
generational locations, swap-removal with displaced-row repair, and integer-only
identity checks. The eleven-bit signature, 2,048-entry direct lookup, named
column fields, fixed kernels and Copy-based bundle rely on the experimental
schema. General storage and query preparation need runtime metadata. Recheck the
prototype's advantages once those costs are present.
[Controlled comparison](../experiments/ecs/EVALUATION_RESULTS.md) ·
[Prototype design](../experiments/ecs/ARCHETYPE.md)

## Public API and registry

A `Component` implements `Any + Send + Sync` through a blanket implementation. A game
developer can declare an ordinary Rust struct and register it using
`world.register::<MyType>()`. It may own a `String`, file, or another suitable
resource. It needs no engine source changes, macro, `Copy`, `Clone`, or
`Default`. The `'static` requirement of `Any` rules out temporary borrowed
data. A value can still be removed and dropped at any time. `Send` and `Sync`
allow safely moving components and sharing references when scheduling is added.
Thread-affine objects stay in their owning application or subsystem, with an
ordinary handle stored as a component. An `Any`-only registry would allow
`Rc` and similar local data, at the cost of separate storage or a more
restrictive future scheduler boundary. The implemented API uses one bound
for all worlds.
[Rust Any](https://doc.rust-lang.org/std/any/trait.Any.html)

The world owns a `HashMap<TypeId, ComponentId>` and a descriptor vector.
`ComponentId` is a private, checked `u32` allocated in registration order.
The same type gets the same ID in one world. Each descriptor stores
`TypeId`, a diagnostic type name, size, alignment and a typed column
factory. The ID indexes that
type's descriptor. Registering reserves space in both collections before
committing the new entry. The registry's logical contents survive a limit
or reserve error, though a successful earlier reservation can grow capacity.
The factory allocates one erased owner of an empty `Vec<T>` when a table
or scratch column needs it. IDs and names describe the running world. Future persistence
needs explicit versioned keys and schema migrations supplied by the scene
layer.
[Rust TypeId](https://doc.rust-lang.org/std/any/struct.TypeId.html)

The corresponding Rust documentation example is compiled and run by
the test suite.

```rust
use gamorama5000_engine::ecs::World;

struct QuestLog {
    entries: Vec<String>,
}
struct Active;

let mut world = World::try_new()?;
world.register::<QuestLog>()?;
world.register::<Active>()?;
let player = world.spawn((QuestLog { entries: vec![] },))?;
assert!(world.get::<QuestLog>(player)?.unwrap().entries.is_empty());
world.get_mut::<QuestLog>(player)?.unwrap().entries.push("Explore".into());
world.insert(player, Active)?;
assert!(world.remove::<Active>(player)?.is_some());
world.despawn(player)?;
assert!(!world.is_alive(player));
# Ok::<(), Box<dyn std::error::Error>>(())
```

`World::try_new` returns `WorldCreationError::TokenExhausted` at token
exhaustion. `World::register` returns `Result<(), RegistrationError>` with
`CapacityExhausted` or `ReservationFailed`. The latter exposes the standard
collection error through `Error::source`. Public registration reports
success without exposing a runtime ID. `Entity` is an opaque handle type.
The sealed `Bundle` trait accepts `()` and tuples with one through
eight values, including the single-element syntax `(value,)`.

Entity operations return `EntityError` for foreign, invalid-index or stale
handles, unregistered types, duplicate bundle types, slot/table/row ID
limits, and recoverable reservation failure. As with registration, a
reservation error exposes a standard error source. `is_alive` returns
false for any invalid handle, including handles from another world.
`get`, `get_mut` and `remove` return `Ok(None)` for a registered type
absent from a live entity. A replacement or removal returns the old
value by ownership. If a spawn or insertion fails during preparation,
the input values are dropped without posting any live row changes.

## Archetype storage

| Signature representation | Implication |
| --- | --- |
| Sorted slice of component IDs | Space follows the types present in each table. Sorting and duplicate checking give a canonical hash key. Small queries can binary-search it or merge sorted ID lists. A transition copies the key to insert or remove one ID. |
| Growable bitset | Fast word-wise inclusion for densely used type ranges. Space and comparison scale with the highest registered ID represented in a signature. Canonicalization must remove redundant trailing zero words. |
| Set of IDs per table | Membership tests are direct. A canonical hash key still needs ordered or equivalent canonical encoding, while per-table bucket placement adds memory. |

The implementation uses sorted compact IDs and a
`HashMap<Vec<ComponentId>, u32>` that can look up an existing table from a
borrowed signature slice. A table owns its sorted signature alongside
the corresponding column entries. Both copies are prepared before they
are published. Tables append to a vector with stable checked `u32` IDs.
An empty signature gets a table on demand. Entity columns
contain local index/generation pairs. Component columns are
`Box<dyn ErasedColumn>` in signature order, each backed by a typed
`Vec<T>`. Other libraries receive typed references through access methods.
A zero-sized type still has a value and one logical row entry per entity.
Use the vector's length to preserve alignment, including for markers with
destructors. Its capacity sentinel does not count as reserved payload bytes.
[Rust Vec guarantees](https://doc.rust-lang.org/std/vec/struct.Vec.html#guarantees)

For a transition, construct the target signature and use the world lookup.
A future measured need could
justify a map keyed by (source table, component, add/remove). Resolve or
create tables in creation order. Later query traversal can use that order
with current dense row order. Swap-removal changes row order. No simulation
contract relies on hash map iteration, and public APIs promise no stable
entity iteration order.

```mermaid
flowchart LR
    Handle["Entity handle"] --> Slots["Slot and generation check"]
    Slots --> Row["Archetype ID and row"]
    Registry["Registry and column factories"] --> Tables["Archetype tables"]
    Signatures["Canonical signature lookup"] --> Tables
    Row --> Tables
    Tables --> Ids["Dense local identities"]
    Tables --> Columns["Typed Vec columns behind erased owners"]
    Columns --> Query["Checked typed slices, then row loop"]
```

## Entity allocator and API guarantees

An opaque `Entity` contains a nonzero `u64` world token and a local pair
of `u32` index and generation. The token is issued once when the world
is created. Moving or dropping a world preserves the counter's history.
A checked increment followed by an atomic compare-and-exchange publishes
only the next token number. Relaxed ordering makes the counter update
atomic and is sufficient for uniqueness because the counter publishes no
world data. Even the highest nonzero token can be issued once. Any later
creation fails. A matching local pair from another world still fails the
foreign-handle check. Dense rows carry the eight-byte local
identity and recover the public handle using the world's token.
[Rust atomic ordering](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html)

Each slot stores generation and a live location `{ table, row }` or an
explicit vacant/retired state. Reuse slots from a free list. Advance the
generation on release and permanently retire a slot whose generation
cannot advance. All handle lookups validate the world, bounds, live
state and generation. Changing a validated location preserves the handle.
An empty live entity occupies the empty-signature table.
Issue at most `u32::MAX` entries per ID domain or table row domain,
with valid indices below that value. Return limit errors before
mutation, also respecting platform and vector allocation bounds.
Runtime handles can be copied and compared across frames within their
world. These runtime identities have no serialization format. Persistence
and inter-world transfers need separate identities and explicit remapping.

The allocator prepares allocation or release under an exclusive borrow.
An allocation preflight selects a reusable slot or reserves a new one.
A release preflight validates the location and reserves free-list space
if the slot will be reusable. Canceling a preparation changes at most
capacity. Consuming one commits without further allocation or a
recoverable error. The world checks the table row and local identity before
performing structural operations. The allocator checks identity and stores
the location without owning the table.

| Implemented type | Size in bytes | Alignment in bytes |
| --- | ---: | ---: |
| `Entity` | 16 | 8 |
| `LocalEntity` | 8 | 4 |
| Allocator slot | 16 | 4 |
| `Location` | 8 | 4 |
| `ComponentId` | 4 | 4 |
| Component descriptor | 56 | 8 |

These are observations on Windows x86-64 with Rust 1.100.1. The public
handle adds a world token to the experimental two-integer identity while
preserving the compact local pair. The production location uses a
32-bit table ID and row. Slot state is an explicit enum rather than a
reserved table number. The descriptor's factory adds eight bytes to the
007B.1 layout. The measured `World` header is 256 bytes, exclusive of
its heap allocations. No layout is a public ABI.

## Mutation and ownership

Spawning validates registered bundle types, rejects duplicates, resolves the
final signature and reserves space. Append each typed value once to its final
column and publish identity/location. An insertion for a present type uses
`mem::replace` and returns the old value. Removing an absent registered
component returns `None`. Inserting an absent type or removing a present
type changes signatures. Return a removed value by ownership. Public
operations take new values by value. A rejected operation drops its input
outside any partially edited table. A caller that needs recovery of rejected
values can be considered once there is a concrete API use.

Migration preflights the handle, row, common component types, inserted or
removed type, row limits, destination capacities, and any metadata or scratch
growth. Resolve source and destination table IDs before borrowing them
disjointly. Check both tables' column types and lengths and validate the
last row's allocator location if it will be displaced. During commit,
each source column swap-removes the same row. The erased source hook can
downcast the destination to `Vec<T>` and push the owned value into reserved
space. This performs one dynamic dispatch and check per transferred column
per row, without cloning or allocating a box for each component. A removed
column yields its value to the caller, and a newly added column takes the
new value. Move the identity with the same row operation, repair the
source's displaced row if present, and publish the destination location.
Commit has no ordinary error path after preflight. The current transition
uses a temporary contiguous signature vector. Each moved value goes
directly between the typed columns.
[Rust Vec allocation guarantees](https://doc.rust-lang.org/std/vec/struct.Vec.html#guarantees)

Mismatched internal types or rows indicate an implementation defect.
The private transfer hook assumes its whole-row preparation succeeded.
Game code and component destructors run outside the commit window.

Despawn uses reusable typed scratch columns with room for one detached
value per component. It prepares scratch and the free list, transfers
the row, repairs any displaced entity, and commits release. Cleanup
then pops the pending ID and value before invoking the destructor.
Queued destruction follows descending runtime component ID while draining
scratch. If the caller catches a destructor panic, the destroyed handle
is already invalid and unfinished values remain owned by scratch.
Spawn, insert, remove and despawn resume pending cleanup before changing
live rows. Point access remains available after the unwind. Dropping the
world directly also owns and releases live and pending columns. Repeated
destructor panics can prevent progress. A double panic during unwinding
or an aborting panic remains outside this guarantee.

Where the stable container API permits it, reserve vector and map growth
with `try_reserve` and return errors before logical mutation. Capacity can
have grown on an unsuccessful preflight. A fully constructed empty
table can remain available after a later reserve error. `Box::new` used
for erased column objects can terminate the process on allocation failure.
The recoverable contract covers supported collection reservations.
[Mutation tests and observations](#production-storage-verification)
[Rust Box allocation APIs](https://doc.rust-lang.org/std/boxed/struct.Box.html#method.try_new)

## Planned typed access and query boundaries

Implemented point lookups validate through the allocator first. Lookup of a registered
component on a live row returns `Ok(Some(&T))` or `Ok(None)`. Missing
registration, stale handles and foreign worlds are explicit errors. Mutable
point access requires an exclusive world borrow. The future typed queries
will resolve columns once per matching archetype before entering its row loop.

Start with closure-based queries over a small set of supported tuple
arities. Treat `Read<T>` and `Write<T>` as proposed access declarations.
Resolve requested IDs once, reject repeated types in the first API, and
bind column indices per matching table. This rejects read/write and
write/write conflicts and gives a simple rule for duplicate reads. A
read-only query takes shared column references. For a mixed or mutable
query, safely borrow distinct entries with `get_disjoint_mut` using a
fixed array and reborrow read entries as shared slices. Downcast each
entry once. Zip slices and the entity column, with no per-row downcast,
dispatch through a trait object, or type check. Validate column
length invariants outside the loop. Use a callback bound over the
borrow lifetime of each row. When it returns, iterate the next row or
bind the next table.
[Checked disjoint borrowing](https://doc.rust-lang.org/std/primitive.slice.html#method.get_disjoint_mut)

An immutable iterator over archetypes is a reasonable later ergonomic
addition. An iterator returning mutable references across table boundaries
must own a valid disjoint borrowing plan for every reference that the
caller can retain. Prototype that lifetime shape before exposing it.
The standalone proof covers a selected mixed tuple and shows that a
short-lived callback borrow cannot escape. It does not validate a
generic query trait or public mutable iterator. Future filters can match
signature presence (`With<T>`, `Without<T>`) or bind optional columns at
table preparation. Filters must share the same access-conflict rules.

### Illustrative application API

The `for_each` calls illustrate intended APIs for later assignments.

```rust
struct Position(f32);
struct Velocity(f32);
struct Health(u32);
struct Player;

world.register::<Position>()?;
world.register::<Velocity>()?;
world.register::<Health>()?;
world.register::<Player>()?;
let target = world.spawn((Position(0.0), Velocity(12.0), Health(100), Player))?;

world.for_each::<(Write<Position>, Read<Velocity>), _>(|_, (p, v)| {
    p.0 += v.0 * dt;
})?;
world.for_each::<(Write<Health>, Read<Player>), _>(|_, (health, _)| {
    health.0 = health.0.saturating_sub(1);
})?;

let target_position = world.get::<Position>(target)?.map(|p| p.0);
world.for_each_read::<(Read<Position>, Read<Health>), _>(|entity, (p, health)| {
    inspect(entity, p.0, health.0);
})?;
```

## Deferred structural commands

Growing, relocating, or swap-removing rows can invalidate borrowed column
references. While a query borrows a world, record owned commands in a
separate application-owned buffer. The initial proposal uses a single FIFO
list for spawn, despawn, insertion and removal. Apply it after the query
returns and the application chooses a structural boundary. Changes become
visible to subsequent queries. Revalidate an existing entity's generation
when applying each command. Earlier commands remain committed on a later
failure. Report per-command outcomes, including stale targets after an
earlier despawn. A panic follows the world mutation policy.

Type-erased commands can own arbitrary typed input in a boxed command or
payload. This allocation is per queued command and distinct from moving
existing columns. Spawn can return the real handle in the flush report,
matched by enqueue order or a buffer-local ticket. The first API should
target only existing handles. Same-buffer dependencies on newly queued
entities can be considered separately. The serial query and command
boundary leaves room for a future scheduler to use declared access sets
and defined merge order.

## Capacity, diagnostics and extension

Keep table IDs, empty tables and capacities for the lifetime of the world
initially. Reuse allocations without periodic shrinking. Track encounter
and empty counts so long-lived worlds show growth rather than hiding it.
An explicit maintenance operation could trim idle table capacities at a
quiescent point while retaining IDs. Removing tables or compacting
diagnostic IDs needs explicit location/cache rules before exposure.
Scene separation and world teardown provide a clear initial ownership
boundary for releasing store allocations.

For repeated membership edits, prefer stable component values where
membership does not need to change. Genuine membership changes still
move all shared component values. Measure capacity and movement cost for
large payloads, and let applications use subsystem handles when ownership
fits better outside a hot row. A point lookup pays slot validation,
signature lookup and one typed binding. Measure this path before adding
column-index or transition caches.

Diagnostics should report live, vacant and retired slots, populated and
empty tables, total encountered signatures, rows per table, logical live
payload, reserved/unused column and identity bytes, slot/free-list bytes,
registry/signature/index metadata, and scratch and future cache estimates.
Add bounded migration counts, moved inline bytes, and table creation
counts when implementing profiling. Heap allocations owned by components,
allocator metadata and process working set are separate quantities.

## Module boundaries

Game code imports `gamorama5000_engine::ecs`. Storage types and runtime IDs
stay internal. The world coordinates preparation and commit through the
registry, allocator and table modules.

| Area | Responsibility |
| --- | --- |
| `mod.rs`, `world.rs` | Public surface, typed point access and structural operation orchestration |
| `entity.rs`, `entity/allocator.rs` | Runtime entity tokens, generational slots, free list and locations |
| `component.rs` | Public component bound and internal type registration and descriptors |
| `column.rs`, `archetype.rs` | Private typed storage hooks, canonical signatures and table ownership |
| `bundle.rs` | Sealed tuple descriptions and typed value appends |
| `detached.rs` | Scratch ownership and post-commit destruction |
| Planned query and command modules | Typed callback bindings and explicit structural flush |

World, entity and query concepts should remain independent of the window,
renderer, physics, scenes and editor. Provide future scene metadata through
explicit component keys and adapters.

## Verified feasibility and open issues

The isolated proof uses ordinary user-defined components, runtime IDs and
typed factories. It verified binding multiple columns with two distinct
mutable accesses and one shared access, rejected duplicate and mistyped
requests, and moved an owned string while retaining its original buffer.
Each resource dropped once. Swap-removal preserved the surviving row across
identity and component columns. A zero-sized marker with a destructor kept
row and drop counts. A detached destructor panic left the small example's
live row aligned. These cases support the proposed building blocks.

On three bounded Release processes, median hot-loop step times were
1,203–1,211 ns for statically bound slices and 1,214–1,219 ns for
slices recovered through type erasure before timing. The dynamic binding
batch reported median 3.69–3.88 ns per bind and the direct control 0.92 ns.
This measures a narrow two-column case with one matching table. Real
queries pay registry resolution, table matching, and table-dependent binding.
Those results describe the standalone proof. The production checks and
bounded timings below exercise the integrated storage and ownership paths.
[Reproduction and raw observations](../experiments/ecs/production-feasibility/README.md)

## Production storage verification

Two deterministic traces run 4,096 operations each through the production
world. The bounded reference model stores expected memberships and values
separately. After each operation the test compares every live entity and
checks the registry index, sorted signatures, table lookup, column types
and lengths, the row/allocator bijection and generations, free-list
uniqueness, and detached ownership. Dedicated tests use an owning string,
a 1 KiB inline component, zero-sized destructors, first/middle/last/only
rows, and a caught destructor panic with multiple surviving entities.
Bounded reserve-overflow fixtures exercise table preparation, spawn,
migration and detachment. They do not stress system memory.

### Bounded Release observations

Reproduce from the workspace root with:

```powershell
cargo test --offline --locked --release -p gamorama5000-engine ecs::world::observations::storage_observations -- --ignored --nocapture
```

Windows x86-64, Rust 1.100.1, i9-12900KF, inherited scheduling. One
warm-up plus three recorded trials use 4,000 entities. The cold spawn
includes first table creation and growth after registering types. Reuse
spawn measures 3,800 vacated slots and retained rows. Point access and
replacement each use one existing `u64` per entity. A marker is added to
all entities and removed in a separate phase, with one untimed round of
the same transitions before timing. Small migrations move a shared
`u64`. Large migrations also move a shared 1 KiB inline value. Despawn
times 3,800 releases with scratch and free-list capacity already grown.
Inputs, checksums, unaffected byte checks and report formatting stay
outside measured work except for the running point or replacement sum.

All units below are nanoseconds per entity operation.

| Operation | Trial 1 | Trial 2 | Trial 3 |
| --- | ---: | ---: | ---: |
| Cold spawn | 54.4 | 55.2 | 51.8 |
| Reuse spawn | 46.8 | 40.5 | 40.7 |
| Point read | 11.5 | 10.8 | 10.5 |
| In-place replacement | 13.0 | 12.1 | 12.0 |
| Small migration | 70.0 | 72.1 | 70.9 |
| Large migration | 136.0 | 145.3 | 143.0 |
| Despawn | 18.6 | 18.6 | 18.8 |

Across all three trials, small-table reserved row storage was 131,072
bytes before and after contraction from 4,000 to 200 live entities.
Detached component payload capacity was 32 bytes. Large-table rows
reserved 8,519,680 bytes across both involved signatures. These estimates
count vector element capacities and exclude registry, table headers,
allocator slots, metadata, heap allocations in components and
process overhead. The checksum was 7,998,000 each time.
The largest cost in this fixture was membership migration with the
1 KiB payload. 007B.5 can investigate the contributions of copying
inline data, constructing signatures and validating rows. These short
observations do not establish a performance comparison with the
fixed-schema experimental archetype. Raw output is in
`target/007b2/release-observations.txt`.

## Proposed implementation assignments

### 007B.1 — Entity allocator and registration, implemented

- **Scope** covers runtime component registration and generational identity
  with the minimal internal location contract.
- **Deliverables and correctness** include allocator, opaque entities, runtime
  world tokens, descriptors and error contracts. Registration is idempotent.
  Invalid, stale, retired and foreign handles are rejected consistently.
- **Tests and acceptance** cover slot reuse, forced overflow, empty entities,
  distinct world tokens, repeated registration and fake capacity limits.
  Build and test through the public entry points relevant to this milestone.
  Record handle and slot sizes for later measurements. Dynamic tables,
  queries and command buffering are excluded.

### 007B.2 — Dynamic columns and migration, implemented

- **Scope and dependencies** build on the allocator and registry. Implement
  canonical signatures, typed erased columns, point access and typed bundles.
- **Deliverables and correctness** include spawn, insert, replace, remove,
  despawn and validated migrations with capacity preflight, location repair
  and the agreed detached-drop policy. No borrow can observe partial rows.
- **Tests and acceptance** exercise arbitrary types, non-Copy ownership,
  marker destructors, duplicate bundles, migration from first/middle/last/only
  rows, limits and injected reserve errors, and a caught destructor panic.
  Check table invariants against a simple oracle. Record representative
  structural cost and allocation behavior. Typed multi-column queries,
  caches and automatic reclamation are excluded.

### 007B.3 — Typed queries

- **Scope and dependencies** require the dynamic table and point-access
  invariants. Add shared and mutable callback queries over approved tuples.
- **Deliverables and correctness** include a read/write access declaration,
  prevalidated component indices, multi-table iteration and entity IDs.
  Conflicting accesses fail before invoking game code.
- **Tests and acceptance** cover mixed and multiple writes, multiple reads,
  unequal and empty signatures, closure escape and expected rows after moves.
  Measure setup separately from typed traversal at several table sizes.
  Borrow checks, workspace checks and ordinary tests must pass. Scheduling,
  opaque mutable iterators and unapproved filters are excluded.

### 007B.4 — Deferred commands

- **Scope and dependencies** build on queries and committed structural
  operations. Add a serial command buffer and explicit flush.
- **Deliverables and correctness** include FIFO semantics, per-command
  outcomes, generation revalidation and safe ownership of values even if
  a buffer is dropped without flushing or a command fails.
- **Tests and acceptance** demonstrate flush visibility, stale targets after
  ordered commands, resource destruction, rejected commands and application
  use through query callbacks. Compare buffered and direct mutations for
  representative costs. Parallel merging and referencing not-yet-spawned
  entities within the same buffer are excluded.

### 007B.5 — Integration and performance validation

- **Scope and dependencies** require the tested production ECS APIs and an
  approved narrow engine integration. Demonstrate them in the sandbox.
- **Deliverables and correctness** include a small ECS-driven example,
  diagnostics and reproducible production measurements, with an explicit
  baseline for storage, binding, point lookup, edits and retention.
- **Tests and acceptance** verify equivalent workload results and compare
  measured performance with the prototype using labeled boundaries.
  Verify engine update, rendering and sandbox behavior. Review regressions
  before adding optimizations. Parallel execution, full scene formats,
  editor integration and specialized storage remain separate decisions.

Before 007B.3, review the existing typed column binding and table
invariants. Keep query initialization separate from iteration and retain
the Rust borrow boundary around structural operations. Later assignments
still need concrete query arities and command result shapes. Evaluate
type-erasure cost, signature growth and structural churn before
committing to a cache or capacity reclamation policy.
