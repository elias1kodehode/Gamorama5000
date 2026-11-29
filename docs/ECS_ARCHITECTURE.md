# Production ECS architecture

The owner approved the architecture from Assignment 007B.0 for staged
development. Assignments 007B.1 through 007B.4 implement entity identity,
registration, dynamic archetype storage, the entity lifecycle, typed point
access, typed callback queries and deferred structural commands.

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
create tables in creation order. Queries currently traverse tables in
creation order and rows in dense order. Swap-removal changes row order.
The public API leaves iteration order unspecified.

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
live rows. Point access and queries remain available after the unwind. Dropping the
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

## Typed query API

`World::for_each::<Q, _>(callback)` takes `&mut World` and supports
mixed, all-write or all-read tuples. `World::for_each_read::<Q, _>(callback)`
takes `&World` and accepts only reads. `Q` is a tuple of one through eight
`Read<T>` or `Write<T>` declarations. Use a trailing comma for one
component, as in `(Read<Position>,)`. The engine supplies all
implementations of the public `Query` and `ReadQuery` bounds. The callback
receives an `Entity` and an ordered tuple of component references. Each
method returns `Result<usize, QueryError>` with the number of visited
entities on success.

The engine validates tuples from left to right before invoking game code,
including when the world is empty. For each declaration it checks
registration and then checks whether that type appeared earlier in the
tuple. The first error is returned. `QueryError` reports the type name
and distinguishes `UnregisteredComponent`, `DuplicateRead`,
`DuplicateWrite` and `ReadWriteConflict`. Separate internal read and
write modes also leave an access declaration that a future scheduler
could inspect.

A query scans current archetypes and selects nonempty exact signatures
and supersets. Each matching live row is visited once. Each invocation
resolves runtime IDs before scanning tables. Each populated table
uses its sorted signature to look up column indices in declaration
order. In the shared path, each column is borrowed immutably. In the
exclusive path, `get_disjoint_mut` checks the fixed index array and
returns separate borrows. A read declaration reborrows its column
immutably. Each typed binding downcasts once and checks that the slice
length equals the dense identity column length.
[Checked disjoint borrowing](https://doc.rust-lang.org/std/primitive.slice.html#method.get_disjoint_mut)

Inside the row loop, ordinary typed slice iterators zip the components
with each dense identity. The loop constructs the public handle using
the world token and calls the generic callback. Registry hashing,
signature searches, dynamic dispatch, downcasts and allocator lookups
belong outside that loop. The engine uses fixed-size preparation arrays
and query iteration allocates no heap memory.

The `Query::Item<'row>` generic associated type expresses a tuple of
references for a caller-independent lifetime. The higher-ranked bound
`for<'row> FnMut(Entity, Q::Item<'row>)` prevents the callback from
storing a component borrow in outer state. Entity handles and independently
owned values can be stored. The outer borrow of the world prevents
structural changes and conflicting borrows during a query. A callback panic
propagates with completed writes intact and identities, locations and
column lengths unchanged. Queries leave pending detached values alone
after a caught destructor panic.

Optional access, filters, persistent plans, and iterators are potential
later extensions. A mutable iterator would need a disjoint borrowing
plan that remains valid across archetypes for every reference retained
by the caller. Deferred commands let a callback queue owned values
for later structural changes to the world.

### Application example

The ECS module includes a compiling and tested version of this example.

```rust
use gamorama5000_engine::ecs::{Read, World, Write};

struct Position(f32);
struct Velocity(f32);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut world = World::try_new()?;
    world.register::<Position>()?;
    world.register::<Velocity>()?;
    let player = world.spawn((Position(0.0), Velocity(12.0)))?;
    world.for_each::<(Write<Position>,), _>(|_, (position,)| position.0 += 1.0)?;
    world.for_each::<(Write<Position>, Read<Velocity>), _>(|_, (position, velocity)| {
        position.0 += velocity.0 * 0.25;
    })?;

    let shared = &world;
    let mut seen = Vec::new();
    let count = shared.for_each_read::<(Read<Position>,), _>(|entity, (position,)| {
        seen.push((entity, position.0));
    })?;
    assert_eq!(count, 1);
    assert_eq!(seen, [(player, 4.0)]);
    Ok(())
}
```

## Deferred structural commands

`CommandBuffer::new()` and `Default` create an application-owned
queue. `len()` and `is_empty()` inspect pending commands. Use
`spawn(bundle)`, `despawn(entity)`, `insert(entity, value)` or
`remove::<T>(entity)` to append a command. A buffer owns its inputs,
so it can be borrowed inside a query callback. The application chooses
when to call `flush(&mut world)` after the query releases the world.

`flush` uses the same World operations as direct calls, in FIFO order.
The target world, entity generation, component registration and
bundle validity are checked at execution time. The zero-based index in
`FlushReport::outcomes` corresponds to position in the queue at the
start of that flush. A `CommandOutcome` identifies its kind, existing
target where applicable, and a typed result. Spawn returns its live
handle. Despawn returns unit on success. Insertion distinguishes
`Inserted` and `Replaced`. Removal distinguishes `Removed` and
`Absent`. An ordinary `EntityError` is recorded and subsequent
commands continue. An empty flush returns an empty report.

The queue is a `VecDeque` of private commands. Spawn and insert own
their payloads in engine-created boxed operations. Despawn needs a handle
and removal stores a handle and a typed function pointer. Box allocation
for queued payloads is distinct from moving components between columns.
Enqueue and flush return `TryReserveError` for queue growth and report
reservation, respectively. On an enqueue reservation failure the rejected
input is dropped and earlier commands stay queued. Report space is reserved
before any command is consumed. Box allocation can terminate the process
on allocation failure. Unflushed owned values drop with the buffer.

Direct replacement and removal return owned values. Deferred operations
drop those values after the successful World operation. A destructor panic
propagates. The current command has been popped and will not replay.
Earlier operations remain committed. Remaining commands keep their order
and can be flushed later if the caller catches the panic. The interrupted
flush returns no report, even for earlier commands. A command may already
have changed the world when its destructor panics. A panic during pending
World cleanup can instead interrupt the operation before it changes
the current target. The World owns any remaining detached values under
its existing despawn contract. Recovery from abort or a second panic
during unwinding is outside this guarantee.

The compiling doctest on `CommandBuffer` demonstrates the same boundary
from a shared query.

```rust
use gamorama5000_engine::ecs::{CommandBuffer, CommandOutcome, Read, World};

struct Health(u32);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut world = World::try_new()?;
    world.register::<Health>()?;
    let expired = world.spawn((Health(0),))?;
    let mut commands = CommandBuffer::new();
    world.for_each_read::<(Read<Health>,), _>(|entity, (health,)| {
        if health.0 == 0 {
            commands.despawn(entity).unwrap();
        }
    })?;
    assert!(world.is_alive(expired));
    let report = commands.flush(&mut world)?;
    assert!(matches!(
        report.outcomes.as_slice(),
        [CommandOutcome::Despawn { entity, result: Ok(()) }] if *entity == expired
    ));
    assert!(!world.is_alive(expired));
    Ok(())
}
```

Parallel buffering and merge order are future scheduler decisions.
The current command targets are existing, copied entity handles.

### Bounded Release command observations

Reproduce from the workspace root.

```powershell
cargo test --offline --locked --release -p gamorama5000-engine ecs::command::observations::command_observations -- --ignored --nocapture
```

Windows x86-64 build 26300, i9-12900KF, Rust 1.100.1 and inherited
scheduling. A warm-up pair preceded five measured pairs for each
configuration, alternating the path that ran first. Each path used
a fresh world with the same setup. Spawn adds rows with one `u64`.
Edit inserts a `u32` into each existing `u64` row and then removes it,
so half the operation count is the number of rows. Despawn removes
one `u64` per operation. Setup, final state comparisons, report checks
and teardown are outside the measured intervals. Direct edit checks the
values returned by insertion and removal inside its loop. Enqueue
includes queue growth and applicable payload allocations. Flush includes
report reservation, construction and retaining outcomes until the timing
boundary. Report destruction occurs afterward. There are no separate
allocation counts.

Values are median [minimum–maximum] nanoseconds per operation.
Combined times are measured per trial and summarized independently.

| Workload | Operations | Direct | Enqueue | Flush | Combined |
| --- | ---: | ---: | ---: | ---: | ---: |
| Spawn | 1,000 | 46.2 [44.8–50.0] | 37.1 [34.9–38.0] | 59.7 [58.9–93.9] | 97.0 [96.0–128.8] |
| Spawn | 10,000 | 50.7 [47.9–59.8] | 30.1 [28.0–43.5] | 63.1 [61.7–65.4] | 95.2 [92.1–105.3] |
| Edit | 1,000 | 73.8 [73.0–75.7] | 28.3 [21.9–32.4] | 96.3 [95.4–109.2] | 124.7 [117.3–138.8] |
| Edit | 10,000 | 80.4 [76.6–90.1] | 27.7 [26.1–35.0] | 94.9 [92.9–103.7] | 126.1 [120.8–131.4] |
| Despawn | 1,000 | 20.0 [19.6–31.6] | 15.3 [9.0–18.5] | 29.7 [29.4–31.3] | 45.0 [38.9–49.8] |
| Despawn | 10,000 | 20.9 [19.5–22.9] | 14.6 [14.5–16.9] | 27.0 [26.0–27.2] | 41.6 [40.8–43.9] |

Final component state matched exactly across both paths. The timings
include queue and reporting overhead and do not isolate dynamic dispatch
or individual allocation costs. Small primitive payloads, fresh worlds
and one host limit generalization. This was not a comparison with the
experimental ECS candidates. Raw timings and environment are in
`evidence/007b4/release-observations.txt` and `evidence/007b4/environment.txt`.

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

`World::diagnostics()` returns a read-only `WorldDiagnostics` snapshot.
It reports live entities, allocated, vacant and retired slots, slot and
free-list capacity, registered types, total and populated archetypes,
retained empty archetypes, dense rows and detached scratch. Slot state
counts come from the allocator metadata. Collection scans retained
tables and signatures, their column metadata and scratch owner slots.
It does not iterate live rows, call component user code or allocate.

`StorageBytes` estimates capacity by element size. It distinguishes slot,
free-list, dense identity and inline payload bytes, table and signature
backing buffers, column owner arrays and boxed vector headers, registry
descriptors and scratch backing buffers. Signature index key buffers
are counted. Hash buckets, allocator bookkeeping, World and other
embedded headers, component-owned heap allocations, graphics and
application resources are outside the estimate. Boxed vector headers
are included as their own allocation. A zero-sized component contributes
rows but zero inline bytes. Aggregate arithmetic saturates at
`usize::MAX`. Live inline payload is reported separately and excludes
detached values. [Storage retention measurements](ECS_BASELINE.md#retention)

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
| `query.rs` | Sealed tuple declarations, alias validation, table matching and typed iteration |
| `command.rs` | Owned FIFO commands, explicit flush and typed outcomes |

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
`evidence/007b2/release-observations.txt`.

## Production query verification and observations

The query suite checks empty and incomplete signatures, exact and superset
matches, declaration order, read/write conflicts, traversal across tables,
arities through eight, slot reuse and distinct worlds. It tests zero-sized
components with custom destructors, over-aligned and owning values, and
queries after callback and component destructor panics. An independent model
runs 2,048 edits and queries for each of two deterministic seeds. It
checks the exact visited sets and all live component values and invokes the
whole-world invariant validator after each step. Compiler tests exercise
escaping shared and mutable references, attempts to mutate or conflict with
the world borrow, writes through the shared API and external implementations.

Reproduce the bounded Release observation from the workspace root.

```powershell
cargo test --offline --locked --release -p gamorama5000-engine ecs::query::observations::typed_query_observations -- --ignored --nocapture
```

The i9-12900KF host ran Windows build 26300 and Rust 1.100.1
(`x86_64-pc-windows-msvc`, LLVM 23.1.5) with inherited scheduler settings.
Three processes each ran seven trials per path with direct and measured
paths alternating which ran first. Trials batched 8,192, 819 or 81
traversals at 1k, 10k and 100k rows respectively, after 1,024, 102 or 10
warm-up traversals of each path. Time uses the monotonic `Instant` clock.
The table shows the median and full range across 21 trials per path.

Movement uses the same two `f32` position and velocity coordinates,
deterministic inputs and step size of 0.125 in both paths. The control
traverses typed vectors partitioned into the same group sizes as the ECS
tables. Six distinct zero-sized marker types form up to 64 real signatures.
Every public movement fixture adds eight populated nonmatching tables of
one row each and eight empty retained tables. The mixed case updates
position and velocity from separate force and gain columns, with one
matching table, two retained empty tables and no populated nonmatches.
The isolated prebound movement case has one matching table and no
extras. It binds before timing and reuses the typed slices with the same
row traversal helper. Every measured path verifies final positions
element by element against the direct control. The mixed case also
checks every velocity.

| Workload | Rows | Matching tables | Direct µs/step, median [range] | Query µs/step, median [range] | Direct / query ns per row |
| --- | ---: | ---: | ---: | ---: | ---: |
| Movement, public | 1,000 | 1 | 0.11 [0.11–0.14] | 0.16 [0.15–0.19] | 0.11 / 0.16 |
| Movement, public | 10,000 | 1 | 1.51 [1.47–1.80] | 1.63 [1.54–1.94] | 0.15 / 0.16 |
| Movement, public | 100,000 | 1 | 23.53 [21.52–27.48] | 24.96 [22.18–28.53] | 0.24 / 0.25 |
| Movement, public | 10,000 | 16 | 1.58 [1.52–1.77] | 1.86 [1.76–2.26] | 0.16 / 0.19 |
| Movement, public | 10,000 | 64 | 1.71 [1.63–1.92] | 2.79 [2.60–2.93] | 0.17 / 0.28 |
| Movement, public | 100,000 | 64 | 26.07 [22.21–28.76] | 27.40 [25.77–31.59] | 0.26 / 0.27 |
| Mixed, public | 10,000 | 1 | 16.77 [16.37–17.34] | 16.79 [16.38–17.15] | 1.68 / 1.68 |
| Movement, isolated prebound | 10,000 | 1 | 1.48 [1.43–1.78] | 1.50 [1.44–1.81] | 0.15 / 0.15 |

An isolated batch measured registry resolution, matching and checked typed
binding of one known table at 22.5 ns per bind [21.6–24.6]. Each process
warmed 10,000 binds and timed seven batches of 100,000 binds without
visiting rows. This includes harness overhead from the loop and
`black_box`. The three public movement runs gave the same checksum
at each entity count, including across different signatures at the same
size. The mixed and prebound paths also matched their direct controls.
Raw samples, counts, checksums and environment details are in
`evidence/007b3/release-observations*.txt` and
`evidence/007b3/environment.txt`.

The public path measures preparation, visits and count checking. The
direct path starts from typed vectors and has no signature scan. The
prebound case excludes query preparation from traversal. Setup,
post-trial verification and printing are outside the measured intervals.
The callbacks ignore entity handles, so the compiler may eliminate
their materialization. The measurements cover tiny arithmetic kernels
with cache behavior specific to this host. Batched per-row times are
throughput figures. Larger callback bodies, callbacks that consume
handles, colder column layouts and more fragmented worlds warrant
separate measurements. The overlap in the direct and prebound ranges
does not resolve a precise difference. The consistent increase at
10,000 rows across 64 tables is compatible with per-table matching and
binding costs. These runs do not isolate each source of that increase or
rank the production ECS against the experimental candidates.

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

### 007B.3 — Typed queries, implemented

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

### 007B.4 — Deferred commands, implemented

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

### 007B.5 — Integration and performance validation, implemented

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

The implementation and headless and native checks are recorded in the
baseline. The owner accepted the native integration including the
50,000-entity preset. Follow-up investigation found that the four-column
anomaly depended on callback formulation and compilation context.
The evidence supports retaining the current query architecture.
[Production baseline](ECS_BASELINE.md) · [Code-generation investigation](ECS_CODEGEN.md)
