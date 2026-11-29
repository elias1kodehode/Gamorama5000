# ECS query code generation

Assignment 007B.6 reproduced the four-component integration slowdown.
The strongest evidence points to a specific generated row loop that
depends on compilation context and callback formulation. The public
query also produced a loop comparable to direct typed slices with the
original arithmetic. The investigation supports application guidance
and no production ECS changes.

## Reproduce on Windows

Run from the workspace root in PowerShell. The starting revision was
`e1b14ad456a43506970d76783d349823b44555a0` with a clean working tree.
Measurements used an i9-12900KF, Windows x86-64 build 26300, Rust
1.100.1, and LLVM 23.1.5. Process affinity, scheduling and machine
power policy were inherited. All timing uses optimized Release builds.

```powershell
$out = 'target/007b6'
New-Item -ItemType Directory -Force $out | Out-Null
cargo build --offline --locked --release -p gamorama5000-ecs-experiment
cargo test --offline --locked --release -p gamorama5000-engine --doc -vv 2>&1 |
    ForEach-Object { $_.ToString() } | Set-Content "$out/engine-link.txt"
$line = Get-Content "$out/engine-link.txt" |
    Where-Object { $_ -match 'rustdoc\.exe .*--test .*--extern gamorama5000_engine=' } |
    Select-Object -Last 1
$engine = [regex]::Match($line, '--extern gamorama5000_engine=(\S+\.rlib)').Groups[1].Value
$search = foreach ($match in [regex]::Matches($line, '-L ((?:dependency|native)=\S+)')) {
    '-L'
    $match.Groups[1].Value
}
$prototype = 'target/release/libgamorama5000_ecs_experiment.rlib'
$rustArgs = @('--edition','2024','-C','opt-level=3','-D','warnings',
    '--extern',"gamorama5000_engine=$engine",
    '--extern',"gamorama5000_ecs_experiment=$prototype") + $search
$original = 'sandbox/tools/ecs_comparison.rs'
$local = 'evidence/007b5/adapter-pair-diagnostic.rs'
$harness = 'investigations/ecs-codegen/main.rs'

rustc @rustArgs --crate-name ecs_comparison --emit "link=$out/paired-original.exe,asm=$out/paired-original.s" $original
rustc @rustArgs --crate-name ecs_comparison --emit "link=$out/paired-local.exe,asm=$out/paired-local.s" $local
rustc @rustArgs --crate-name ecs_comparison -C no-vectorize-slp --emit "link=$out/paired-no-slp.exe,asm=$out/paired-no-slp.s" $original
rustc @rustArgs --emit "link=$out/isolated.exe,asm=$out/isolated.s" $harness
rustc @rustArgs --cfg inline_steps --emit "link=$out/inlined.exe,asm=$out/inlined.s" $harness
rustc @rustArgs -C no-vectorize-loops --emit "link=$out/no-loop-vectorization.exe,asm=$out/no-loop-vectorization.s" $harness
& "$out/paired-original.exe" | Tee-Object "$out/paired-original.txt"
& "$out/paired-local.exe" | Tee-Object "$out/paired-local.txt"
& "$out/paired-no-slp.exe" | Tee-Object "$out/paired-no-slp.txt"
& "$out/isolated.exe" | Tee-Object "$out/isolated.txt"
& "$out/inlined.exe" 10000 | Tee-Object "$out/inlined.txt"
& "$out/no-loop-vectorization.exe" 10000 | Tee-Object "$out/no-loop-vectorization.txt"
cargo rustc --offline --locked --release -p gamorama5000-ecs-experiment --lib -- --emit=asm
rg --files --hidden --no-ignore target/release -g 'gamorama5000_ecs_experiment*.s'
```

The local paired source is the archived diagnostic from 007B.5, also
included in the review appendix. If the archive is unavailable, copy
the unchanged adapter and replace its integration callback body with
the local-velocity example below, using the adapter's `advance` helper.
Compile it under the same crate name. The separate harness can build
and run without the archive.

## Timings and correctness

All paths use the experiment's `Position`, `Velocity`, `Force` and
`InverseMass` types. They start from identical values for each row and
use the same ordered floating-point operations at `DT = 1/64`.
The paired observer tests integration at 10,000 rows using the original
32 warm-up steps, 409 measured steps, and five alternating-order
trials. It also runs its existing movement controls. The matched
prototype always calls its original precompiled integration kernel.

| Paired build, 10,000 rows | Public query ns/row | Prototype ns/row |
| --- | ---: | ---: |
| Original adapter | 5.335 [5.328–5.428] | 0.606 [0.509–0.607] |
| Archived local-velocity adapter | 0.375 [0.374–0.383] | 0.500 [0.499–0.517] |
| Original adapter, only SLP disabled | 0.854 [0.778–0.873] | 0.561 [0.546–0.681] |

All table entries are median [min–max]. The three fresh integration
builds matched the historic position checksum `1459705026683394240`.
The original adapters verified every position and velocity against
their scalar reference. Historical results and the fresh reproduction
are separate measurements. [007B.5 baseline](ECS_BASELINE.md#paired-experimental-comparison)

The shared-context harness uses 32 warm-up steps at each size followed
by 4,096, 409 or 40 timed steps at 1k, 10k or 100k rows respectively.
That is about four million measured row visits per sample. It creates
fresh state for each sample and rotates variant order across five
repetitions, so each variant runs once in each position. Setup,
verification and printing are outside timing. The public paths
include query preparation and the callback. Direct typed slices avoid
query preparation, and the prototype uses fixed columns. Count
assertions are timed consistently. The callback ignores the entity
handle. Position and velocity are checked bitwise against independent
scalar arithmetic for every row.

| Variant | 1,000 ns/row | 10,000 ns/row | 100,000 ns/row |
| --- | ---: | ---: | ---: |
| A. Typed slices, original arithmetic | 0.579 [0.490–0.591] | 0.653 [0.509–0.669] | 0.783 [0.621–0.848] |
| B. Experimental archetype | 0.569 [0.490–0.640] | 0.641 [0.505–0.648] | 0.672 [0.649–0.806] |
| C. Public query, original | 0.571 [0.537–0.643] | 0.638 [0.628–0.747] | 0.681 [0.626–0.774] |
| D. Public query, use locals for motion then assign velocity | 0.422 [0.421–0.428] | 0.381 [0.376–0.401] | 0.591 [0.480–0.634] |
| E. Public query, assign whole velocity then read it for motion | 0.763 [0.755–0.770] | 0.719 [0.719–0.728] | 0.799 [0.776–0.851] |

| Rows | Steps measured | Position checksum | Velocity checksum |
| ---: | ---: | ---: | ---: |
| 1,000 | 4,096 | 1178683600681824896 | 10675786156847136768 |
| 10,000 | 409 | 1459705026683394240 | 14074344033867661312 |
| 100,000 | 40 | 2715362968981403168 | 4584986602192764928 |

The default harness uses out-of-line step functions so its timed bodies
have recognizable symbols. Two single-variable probes ran at 10,000
rows and produced the same checked values. Forcing inlining of the
typed and public step wrappers changes their surrounding compilation
context. Disabling loop vectorization keeps the wrappers and removes
cross-row vectorization while allowing packing operations within one
row. The linked experimental kernel stays unchanged in both probes.

| Variant | Forced-inline ns/row | Loop vectorization off ns/row |
| --- | ---: | ---: |
| Typed slices | 0.649 [0.507–1.247] | 0.507 [0.506–0.568] |
| Prototype | 0.522 [0.512–0.839] | 0.547 [0.538–0.603] |
| Original public | 0.521 [0.514–0.841] | 0.564 [0.509–0.620] |
| Local public | 0.378 [0.374–0.655] | 0.589 [0.532–0.618] |
| Whole-value public | 0.813 [0.716–0.857] | 0.718 [0.716–0.796] |

The forced-inline run has overlapping ranges and does not isolate a
reliable timing benefit from removing the call. Neither harness
boundary reproduced the five-nanosecond path. The loop-vectorization
probe removed the local form's four-row loop and its advantage at
10,000 in this harness. The separate SLP probe targets LLVM packing
straight-line scalar operations together. It removes the problematic
memory sequence in the exact paired build.

## Timed loops

Assembly is in AT&T order, with source operands first. The excerpts
come from the timed step bodies, reached from the warm-up and
measurement loops. The original full files are in `evidence/007b6/`. They retain labels, column binding
and surrounding control flow.

The slow paired original, `.LBB1_41` in `paired-original.s`, contains
two 4-byte velocity stores followed by a single 8-byte load that
overlaps both. `movsd` here moves bits without floating-point conversion.

```asm
movss  %xmm0, (%rsi,%rcx,8)     # write x
# arithmetic for y
movss  %xmm1, 4(%rsi,%rcx,8)    # write y
movsd  (%rsi,%rcx,8), %xmm0     # reload x and y together
mulps  %xmm15, %xmm0           # scale both for position
```

A processor can often satisfy a load from a recent buffered store.
The wider load above needs bytes from two different stores, so it
may incur a partial store-to-load forwarding penalty. The assembly
and the timing changes establish the memory sequence and its
association with the slowdown. They do not identify a specific
hardware stall on this CPU. Windows exposed general hardware
counters but no store-forwarding event through the available WPR
interface. No PMU measurements were taken.
[Intel optimization reference, store forwarding](https://cdrdv2-public.intel.com/821614/356477-Optimization-Reference-Manual-V2-050.pdf)

The paired SLP-disabled build still writes the two scalar lanes
but uses their registers for position. The wide reload is gone.

```asm
movss  %xmm0, (%rsi,%rcx,8)
# arithmetic for y
movss  %xmm1, 4(%rsi,%rcx,8)
mulss  %xmm14, %xmm0
addss  (%r14,%rcx,8), %xmm0
# analogous scalar update for the second position coordinate
```

The isolated original public query, `query_step<0>` at `.LBB0_35`,
instead computes both lanes together and keeps the updated velocity
in an XMM register. The typed control at `.LBB26_2` and prototype
integration branch at `.LBB65_81` of its compiled `execute` have
the same store-and-reuse shape. These are packed operations on one
entity per iteration.

```asm
addps  %xmm1, %xmm0           # new pair in the register
movlps %xmm0, (%rbp,%rcx,8)   # store both velocity lanes in 8 bytes
mulps  %xmm10, %xmm0          # reuse new pair for position
```

The local form in the shared harness, `query_step<1>` at
`.LBB1_44`, has a vector path with 16-byte `movups` loads and
stores. It processes four two-coordinate rows using lane shuffles
and advances its 4-byte-scaled loop index by eight. It feeds the
velocity update directly to the position calculation in registers.
Memory-span overlap checks before that path can select a one-row
fallback, and a one-row tail handles the remainder. The build with
loop vectorization off retains the one-row form.

```asm
movups (%rbp,%r8,4), %xmm2
movups 16(%rbp,%r8,4), %xmm0
# shuffle lanes and compute new velocity and position
movups %xmm0, 16(%rbp,%r8,4)
movups %xmm2, (%rbp,%r8,4)
addq   $8, %r8
cmpq   %r8, %rdx
jne    .LBB1_44
```

Whole assignment before position calculation, `query_step<2>` at
`.LBB2_35`, also avoids the reload in this harness. Its loop
extracts both lanes into integer registers, packs them with a shift
and OR, stores the 8-byte value with `movq`, and uses the original
vector register for position. It does more work than the local form
in this build.

Signatures, downcasts, slice length checks and zip bounds are resolved
before the examined row loops. The loops contain the loop-limit branch
and no per-row callback call, indirect dispatch or bounds panic call.
The public callback is specialized and inlined into the step.
Type-erasure calls in column preparation are outside the inner loop.

## Application guidance and scope

For a measured hot callback with this shape, try computing the next
velocity as one local value, use it to compute position, then write
velocity back. Keep the arithmetic order to preserve floating-point
behavior. Check the optimized build and inputs used by the application.

```rust
let [x, y] = velocity.0;
let next = Velocity([
    x + (force.0[0] * inverse_mass.0) * dt,
    y + (force.0[1] * inverse_mass.0) * dt,
]);
for (coordinate, speed) in position.0.iter_mut().zip(next.0) {
    *coordinate += speed * dt;
}
*velocity = next;
```

The large slowdown is reproducible in the original context. Context
alone can remove it, and a small callback rewrite can avoid its
generated sequence in that original context. Public typed queries can
generate the same basic row loop as the direct and prototype controls.
These observations support retaining the current architecture. They
do not establish one universally faster callback pattern or estimate
query costs with many tables, nontrivial components or entity handles
used in the callback. One CPU and compiler version were tested. Keep
the exact harness for regression investigation if another application
reproduces the problem.

## Owner native acceptance carried forward

The owner accepted 007B.5 native behavior, including the 50,000-entity
preset. The owner reported median CPU simulation of about 0.431 ms,
drawing submission of 0.213 ms, and CPU renderer/redraw of 2.248 ms
across 13 steady-population reporting intervals. These are separate
phase measurements. A total frame time was not directly measured
from those intervals. This investigation changed no runtime code
and ran no additional native smoke session.
