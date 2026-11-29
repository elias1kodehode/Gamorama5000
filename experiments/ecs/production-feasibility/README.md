# Production ECS feasibility experiment

Assignment 007B.0 tests the proposed storage and borrowing mechanisms in one
standalone Rust file. It uses the standard library and lives outside the Cargo
workspace packages. Read the [architecture proposal](../../../docs/ECS_ARCHITECTURE.md)
for the intended production API, ownership rules and implementation sequence.

## Build and reproduce

From the project root on Windows, run:

```powershell
$src = 'experiments/ecs/production-feasibility/main.rs'
$out = 'target/007b0'
New-Item -ItemType Directory -Force -Path $out | Out-Null
rustfmt --edition 2024 --check $src
rustc --edition=2024 --test -D warnings $src -o "$out/proof-tests.exe"
& "$out/proof-tests.exe"
clippy-driver --edition=2024 --test --emit=metadata -D warnings $src -o "$out/proof-lint.rmeta"
rustc --edition=2024 -O -D warnings $src -o "$out/feasibility.exe"
1..3 | ForEach-Object { & "$out/feasibility.exe" }
```

Use the corresponding executable path on another platform. The proof does
not need a window or GPU. The original output and check logs are preserved
locally under ignored `evidence/007b0/`.

## Verified behavior

| Experiment | Verified result |
| --- | --- |
| Dynamic columns | Registry factories create erased boxes backed by typed vectors. Repeated registration yields the same ID. The selected types are recovered as typed slices. |
| Dynamic borrowing | The test binds two distinct mutable columns and a separate shared column. Duplicate, missing and mistyped accesses are rejected. |
| Non-Copy migration | An owned `String` keeps the same backing buffer while its value moves. The rows remaining in the source stay aligned. Drop counters report exactly one destruction per resource. |
| Checked transfer | A bad type, bad row or insufficient destination capacity leaves the source unchanged. |
| Zero-sized marker | Row count is preserved and every marker destructor runs once. |
| Detached panic | In the observed unwind case, the value is removed from scratch before its destructor panics. The surviving live columns and identities are already aligned. |

The harness manually models one row repair. It exercises the transfer primitive
and rule for destructor timing. Complete-world reservation failure, allocator
updates, multi-column preflight and pending cleanup are production acceptance
tests.

## Compiler restrictions

These intentionally rejected snippets were compiled separately with
`rustc --edition=2024 --crate-type=lib --emit=metadata`. The host recorded the
diagnostics under `evidence/007b0/`. For reproduction, put each snippet in its
own `.rs` file in that directory and pass an output path via `-o`.

Two ordinary dynamic index expressions cannot establish disjoint mutable
borrows. Rust reported `E0499`. Use the slice's checked disjoint access.

```rust,compile_fail
fn pair(values: &mut [i32], a: usize, b: usize) -> (&mut i32, &mut i32) {
    (&mut values[a], &mut values[b])
}
```

A callback with a per-call borrow lifetime cannot store that borrow in its
outer state. Rust reported `E0521`. Keep row use within the callback or
capture an owned result such as an entity handle.

```rust,compile_fail
fn visit(value: &mut i32, mut f: impl for<'row> FnMut(&'row mut i32)) {
    f(value);
}

fn main() {
    let mut value = 1;
    let mut escaped = None;
    visit(&mut value, |row| escaped = Some(row));
    assert_eq!(escaped, Some(&mut 1));
}
```

Rust rejected erasing the temporary reference below because its lifetime
would need to outlive `'static`. An owning string or a handle with
explicit subsystem lifetime management fits the proposed storage.

```rust,compile_fail
use std::any::Any;

fn erase<'a>(value: &'a str) -> Box<dyn Any> {
    Box::new(value)
}
```

## Release observations

The local i9-12900KF ran Windows build 26300 and Rust 1.100.1
(`x86_64-pc-windows-msvc`). The three processes inherited scheduler
affinity. Each executed 100 warm-up steps then nine alternating-order
trials on 8,192 rows. Each traversal trial timed 1,000 steps after
binding slices. Each separate binding trial timed 50,000 bindings.
The controls used the same inputs and kernel and checked all final
positions for equality. The checksum was 704,338,636 in each process.

| Process | Direct traversal ns/step | Resolved traversal ns/step | Direct binding ns/bind | Dynamic binding ns/bind |
| --- | ---: | ---: | ---: | ---: |
| 1 | 1,211.00 | 1,213.80 | 0.92 | 3.88 |
| 2 | 1,206.20 | 1,219.30 | 0.92 | 3.69 |
| 3 | 1,203.20 | 1,214.40 | 0.92 | 3.70 |

Cells are within-process medians. The observed extremes across all trials
were 1,187.80–1,275.20 ns for direct traversal and 1,188.70–1,625.90 ns
for resolved traversal. The highest resolved observation is retained.
Binding medians include loop and `black_box` costs. The binding test uses
already registered IDs and one matching table. It excludes initial
registry lookup and world-wide query matching. The traversal comparison
shows that prebound dynamic data can enter the same typed loop. The
short runs cannot resolve a precise traversal difference or project
costs for a generalized query across many small archetypes.
