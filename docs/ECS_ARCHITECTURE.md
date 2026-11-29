# Production ECS architecture

The owner approved the architecture from Assignment 007B.0 for staged
development. Assignment 007B.1 implements entity identity, private allocation
and component registration. Storage, migration, queries and commands in
later sections describe the approved direction for future assignments.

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
`TypeId`, a diagnostic type name, size and alignment. The ID indexes that
type's descriptor. Registering reserves space in both collections before
committing the new entry. The registry's logical contents survive a limit
or reserve error, though a successful earlier reservation can grow capacity.
007B.2 will add a typed factory when it introduces the erased-column
interface. IDs and names describe the running world. Future persistence
needs explicit versioned keys and schema migrations supplied by the scene
layer.
[Rust TypeId](https://doc.rust-lang.org/std/any/struct.TypeId.html)

Game code can create a world and register types today. This example is
tested as a Rust documentation example.

```rust
use gamorama5000_engine::ecs::World;

struct QuestLog {
    _entries: Vec<String>,
}

let mut world = World::try_new()?;
world.register::<QuestLog>()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

`World::try_new` returns `WorldCreationError::TokenExhausted` at token
exhaustion. `World::register` returns `Result<(), RegistrationError>` with
`CapacityExhausted` or `ReservationFailed`. The latter exposes the standard
collection error through `Error::source`. Public registration reports
success without exposing a runtime ID. `Entity` is an opaque handle type.
Entity allocation and location errors are internal until valid storage rows
can be created.

## Planned archetype storage

| Signature representation | Implication |
| --- | --- |
| Sorted slice of component IDs | Space follows the types present in each table. Sorting and duplicate checking give a canonical hash key. Small queries can binary-search it or merge sorted ID lists. A transition copies the key to insert or remove one ID. |
| Growable bitset | Fast word-wise inclusion for densely used type ranges. Space and comparison scale with the highest registered ID represented in a signature. Canonicalization must remove redundant trailing zero words. |
| Set of IDs per table | Membership tests are direct. A canonical hash key still needs ordered or equivalent canonical encoding, while per-table bucket placement adds memory. |

Start with sorted slices of compact IDs. Resolve each canonical signature
through `HashMap<Box<[ComponentId]>, ArchetypeId>`. A table keeps its own
ordered key alongside the corresponding column entries. Duplicating the key
once per table makes ownership clear and can be revisited with measurements.
Append tables in a vector with stable checked `u32` IDs. Entity columns
contain local index/generation pairs. Component columns are
`Box<dyn ErasedColumn>` in signature order, each backed by a typed
`Vec<T>`. Other libraries receive typed references through access methods.
A zero-sized type still has a value and one logical row entry per entity.
Use the vector's length to preserve alignment, including for markers with
destructors. Its capacity sentinel does not count as reserved payload bytes.
[Rust Vec guarantees](https://doc.rust-lang.org/std/vec/struct.Vec.html#guarantees)

For a transition, construct the target signature and use the world lookup
above. No per-edge cache is needed initially. A future measured need could
justify a map keyed by (source table, component, add/remove). Resolve or
create matching tables in creation order. Query traversal uses that order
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
foreign-handle check. Future dense rows can carry the eight-byte local
identity and recover the public handle using the world's token.
[Rust atomic ordering](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html)

Each slot stores generation and a live location `{ table, row }` or an
explicit vacant/retired state. Reuse slots from a free list. Advance the
generation on release and permanently retire a slot whose generation
cannot advance. All handle lookups validate the world, bounds, live
state and generation. Changing a validated location preserves the handle.
In the later storage stage, an empty live entity will occupy an
empty-signature table.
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
recoverable error. A private error distinguishes foreign tokens, invalid
indices, stale or non-live slots, ID exhaustion and reservation failure.
The allocator does not validate a location against a table yet.

| Implemented type | Size in bytes | Alignment in bytes |
| --- | ---: | ---: |
| `Entity` | 16 | 8 |
| `LocalEntity` | 8 | 4 |
| Allocator slot | 16 | 4 |
| `Location` | 8 | 4 |
| `ComponentId` | 4 | 4 |
| Component descriptor | 48 | 8 |

These are observations on Windows x86-64 with Rust 1.100.1. The public
handle adds a world token to the experimental two-integer identity while
preserving the compact local pair. The production location uses a
32-bit table ID and row. Slot state is an explicit enum rather than a
reserved table number. The descriptor size covers registration metadata,
with the factory still pending. No layout is a public ABI.

## Planned mutation and ownership

Spawning validates registered bundle types, rejects duplicates, resolves the
final signature and reserves space. Append each typed value once to its final
column and publish identity/location. An insertion for a present type uses
`mem::replace` and returns the old value. Removing an absent registered
component returns `None`. Inserting an absent type or removing a present
type changes signatures. Return a removed value by ownership. Public
operations take new values by value. A rejected operation drops its input
outside any partially edited table. A caller that needs recovery of rejected
values can be considered once there is a concrete API use.

For migration, preflight the handle, row, common component types, inserted or
removed type, row limits, destination capacities, and any metadata or scratch
growth. Resolve source and destination table IDs before borrowing them
disjointly. Compare column descriptors before the first move. During commit,
each source column swap-removes the same row. The erased source hook can
downcast the destination to `Vec<T>` and push the owned value into reserved
space. This performs one dynamic dispatch and check per transferred column
per row, without cloning or allocating a box for each component. A removed
column yields its value to the caller, and a newly added column takes the
new value. Move the identity with the same row operation, repair the
source's displaced row if present, and publish the destination location.
The commit should have no ordinary error path after preflight.
[Rust Vec allocation guarantees](https://doc.rust-lang.org/std/vec/struct.Vec.html#guarantees)

The proof checks each individual transfer before touching its source.
Production must check the **whole** row first. A chain of fallible transfer
calls is insufficient if a later column can fail after earlier columns
move. Keep unchecked assumptions within private storage code with debug
invariants and tests. User code and user destructors stay outside commit.

For despawn, propose reusable typed scratch columns with room for one
detached value per component type being removed. Construct them lazily,
reserve before detaching, transfer the row into scratch, repair remaining
rows, invalidate the generation and update the free list. Then drain
scratch with pop-before-drop. A destructor panic may propagate after the
entity is already gone. If the caller catches it, unfinished values are
still owned by scratch. Drain pending values before reusing scratch for
another structural operation. Repeated panics can prevent progress. Read
access to live rows stays coherent and prior mutation is committed.
A design that drops while shrinking each live column can leave columns
misaligned on unwind. The proof tests a detached destructor panic on
small columns. It does not establish this policy for a complete world,
recursive cleanup, process abort, or two panics during unwinding.

Where the stable container API permits it, reserve vector and map growth
with `try_reserve` and return errors before logical mutation. Capacity can
have grown on an unsuccessful preflight. `Box::new` used for new erased
column objects and other infallible standard allocations can terminate
the process on allocation failure. Do not promise recoverable OOM for
all engine allocations. Production still needs tests for failed reserves,
typed ownership on rejected operations, and unwind behavior across multiple
columns and both allocator locations.
[Rust Box allocation APIs](https://doc.rust-lang.org/std/boxed/struct.Box.html#method.try_new)

## Planned typed access and query boundaries

Validate point lookups through the allocator first. Lookup of a registered
component on a live row returns `Ok(Some(&T))` or `Ok(None)`. Missing
registration, stale handles and foreign worlds are explicit errors. Mutable
point access requires an exclusive world borrow. Resolve typed columns once
per matching archetype before entering its row loop.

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

These examples show the intended call shape for later assignments.
World creation and registration are already available, as shown above.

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

## Proposed module boundaries

Game code imports `gamorama5000_engine::ecs`. The module's internal type names
and IDs stay private. World creation and registration are implemented in
`mod.rs`, `world.rs`, and `component.rs`. `entity.rs` owns handles and the
token source. `entity/allocator.rs` and its test module contain the staged
allocator. Remaining paths describe later work.

| Area | Proposed responsibility |
| --- | --- |
| `mod.rs`, `world.rs` | Public World and Entity operations, errors and typed access; coordinate mutation |
| `entity.rs` | Generational slots, token validation, free list and locations |
| `component.rs` | Public component bound and internal type registration and descriptors |
| `column.rs`, `archetype.rs` | Private typed storage hooks, canonical signatures and table ownership |
| `query.rs` | Public query declarations and callback entry points, private access and binding validation |
| `commands.rs` | Public queue and per-command result, private ownership and flush |
| `diagnostics.rs` | Capacity and lifecycle statistics, test-only invariant checking |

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
Many small tables, large non-Copy moves, typed point access and whole-world
panic recovery remain performance or engineering questions.
[Reproduction and raw observations](../experiments/ecs/production-feasibility/README.md)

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

### 007B.2 — Dynamic columns and migration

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

Before 007B.2, review how the typed factory, whole-row reservation and
detached-drop invariants integrate with the prepared allocator operations.
Later assignments still need concrete query arities and command result
shapes. Evaluate type-erasure cost, signature growth and structural churn
before committing to a cache or capacity reclamation policy.
