# Collision geometry research

Assignment 009A.1 implements an isolated, standard-library-only Rust
investigation under `investigations/physics-geometry/`. It supplies
conservative bounds and contact manifolds for circles and oriented
boxes. The numeric range and interfaces below are research proposals
for production. [Physics architecture](PHYSICS_ARCHITECTURE.md)

## Coordinates and checked shapes

World coordinates use meters, positive X right, positive Y up and
counterclockwise radians. Box-local coordinates put the origin at
the box center and make the sides parallel to the local axes. Let
`c` be the world center, `u = (cos(θ), sin(θ))` the unit local X axis,
and `v = (-u.y, u.x)` the local Y axis. A world point is
`c + u*local.x + v*local.y`. To go back, subtract `c` and take dot
products with `u` and `v`. A direction uses the same axes without a center.

```text
       world +Y
          ^
          |          v  (box +Y)
          |         ↖
          |          c ↗ u  (box +X)
          +------------------------> world +X
```

`Vec2` stores two `f64` coordinates for intermediate arithmetic.
`Circle::new` and `Box2::new` check inputs and return `Result`. Private
shape fields preserve those checks. The box normalizes its X axis
once and caches it and its perpendicular, so a pair test needs no
trigonometry. Normalization scales by the largest component before
computing length so even a nonzero subnormal displacement yields a
usable direction. Exact zero has no direction.

| Quantity | Research contract |
| --- | --- |
| Radius or each box half-extent | Inclusive `[1e-4, 1e4]` m. Minimum diameter or full side is `2e-4` m. |
| World center | Each component in `[-1e6, 1e6]` m. Derived bounds and witnesses may extend farther. |
| Pair displacement | Up to `2e6` m per component and `2e6*sqrt(2)` m in length. Local projections can rotate into a single component. |
| Orientation | Finite radians in `[-TAU, TAU]`. Callers reduce accumulated angles before construction. |
| Small features | The supported shape size is a construction bound. Tiny gaps and overlaps remain testable, but their sign can depend on rounding. |

At a center magnitude of `1e6`, adjacent `f64` values are about
`1.16e-10` m apart. The smallest supported radius is about 859,000
such steps. Subtracting nearby centers first preserves more detail
than rotating or projecting their absolute world coordinates
separately. World witnesses still round when added back to their
centers. The maximum size allows thin boxes with a half-extent ratio
of up to `1e8:1`. This domain keeps products, witness construction and
pair-relative arithmetic far from overflow. It does not guarantee a
reliable sign for a sub-ULP separation or a unique normal at a tie.

| Floating-point operation | Rule |
| --- | --- |
| Geometry classification | Use the sign of the computed distance or separating-axis gap. Zero is contact. There is no proximity margin. |
| Box axis selection | Among axes within `16*EPSILON*S_axis` of the maximum gap, prefer canonical A's X then Y, followed by B's X then Y. `S_axis` is the maximum of tested projection magnitudes and combined projected extents. |
| Contact deduplication | Identical clipped segment parameters represent one point. Two points must carry distinct shape-local feature pairs. No world-distance merge threshold is applied. |
| Reference classification comparison | `E = 4e-18 m + 32*EPSILON*S`, where `S` is the max of the largest shape radius or half-extent and the absolute component magnitudes of pair displacement. Flag reference clearances within `±E` as ambiguous. Dyadic exact-touch fixtures must still agree. |
| World witnesses and round trips | `W = E + 4*EPSILON*C` where `C` is the largest absolute input center component. For unit normals use `8*EPSILON`. Use `8*W` to bracket independent minimum translation. |
| Future solver contact slop | A separate policy requiring later tests and approval. |

Here `EPSILON = f64::EPSILON ≈ 2.22e-16`. The audit tolerances and
axis tie affect different checks. Neither adds distance to the
computed contact set. The polygon oracle also uses rounded numbers.
Exact signs arbitrarily close to boundaries would need a stronger
arithmetic contract. Adaptive predicates are worth evaluating for
orientation tests if ambiguity matters in later traces.
[Standard-library f64 operations](https://doc.rust-lang.org/std/primitive.f64.html) ·
[Shewchuk on adaptive geometric predicates](https://www.cs.cmu.edu/~quake/robust.html)

## Conservative AABBs

An AABB is an axis-aligned bounding box with finite min and max
corners. A circle has extents `(radius, radius)`. A box has world
extent `e[i] = abs(u[i])*half.x + abs(v[i])*half.y`. The triangle
inequality bounds every transformed corner by these extents.
Round each nonnegative product and sum one representable step
outward with `next_up`. Then round `center - extent` down and
`center + extent` up. This covers rounding at every stage, including
when the center dominates the extent. It also encloses the
outermost rounded transformed vertices for the stored basis.

Overlap is inclusive on both axes. On X, it requires
`a.min.x <= b.max.x && b.min.x <= a.max.x`, with the same comparison on Y.
Adjacent bounds can overlap even when the shapes have a very small
gap. Rounded bounds remain conservative and are independent of the
narrow-phase decision. Tests check exact touching, containment,
negative coordinates and enclosure of rotated vertices at the limits
of the input range. The audit also checks the bounds of each reported
contact and each nonambiguous oracle hit.

## Contact contract

`contact(a_id, a, b_id, b)` returns `Result<Option<Manifold>, Error>`.
`Ok(None)` means separated. Errors distinguish invalid construction,
reused pair ID, nonrepresentable output and a SAT hit without a usable
box manifold. A manifold contains a unit world normal pointing from A
toward B in the correction convention, and one or two witness pairs
in a fixed-size array.

```text
Separated pair projected on n (no manifold)
A surface ● -------- gap -------- ● B surface       n →

Overlapping pair projected on n
B surface ● ----- penetration ----- ● A surface     n →
Move A left or B right to separate.
```

Each point has a world witness on each shape and a signed separation
`dot(witness_b - witness_a, normal)` within the world rounding bound.
The separation is calculated pair-relative and is nonpositive for
returned contacts. A depth of zero indicates touch. To get a single
display point, a caller can take the halfway point of the two
witnesses. The contact's separation can differ between the ends of an
oblique face and need not equal the pair's SAT clearance.

The lower test ID determines canonical A. The reverse input order
returns the negative normal, exchanged witnesses and exchanged feature
ownership with equivalent separations and point order. Canonical point
order sorts by the pair of local features; the reversed view keeps
that order so each entry still refers to the same contact. At a
coincidence or tie, shapes admit several valid normals. Retaining the
same IDs preserves the tie choice. Assigning different IDs can select
a different valid answer.

Local features are a circle surface, one of four named local faces,
or a vertex encoded by the signs of its two local coordinates.
For clipping, an original endpoint links its incident vertex to
the reference face. Where a side plane creates an endpoint, the
reference vertex and incident face form the key. Exact coincidences
at an endpoint may describe either adjacent feature. Feature pairs
keep both contacts distinct and are stable during small motion
while the same features remain involved. Feature transitions or a
different reference axis may change keys. Future warm starting needs
collider identity and shape revision alongside the feature pair.
[Catto's feature-based contact manifolds](https://box2d.org/files/ErinCatto_ContactManifolds_GDC2007.pdf)

## Circle kernels

**Circle–circle.** Set `d = center_b - center_a` and
`s = length(d) - (ra + rb)`. For `s <= 0`, use `n = unit(d)` and
the witnesses `center_a + n*ra` and `center_b - n*rb`. Coincident
centers choose world +X in canonical order. The sum of the radii is
the correct separation distance even when one circle contains the
other.

**Circle–box.** Rotate the relative center into box-local coordinates.
Clamping each coordinate to its local interval gives the closest
point for an exterior center. The difference from center to closest
point supplies the normal. Its length minus radius gives the gap.
Clamping to both bounds identifies a vertex; clamping to one gives a
face. The circle witness lies one radius along the normal. The box
witness is the closest point transformed to world space.

If the center is inside or on the boundary, choose the nearest exit
face with equal distances resolved in the order +X, +Y, −X, −Y.
Use the inward normal as the circle-to-box normal so correcting the
circle opposite the normal moves it toward that exit. The signed
depth is `-(distance_to_exit + radius)`. The box witness lies on the
exit face and the circle witness lies on its inward side. Swapping
result ownership handles box–circle dispatch through the same kernel.

## Box SAT and clipping

A separating axis lets the two projected intervals fit on a line
without overlap. Check both local axes of each box. For a unit axis
`n`, a box's projected radius is
`abs(dot(n,u))*half.x + abs(dot(n,v))*half.y`. For its own local axis,
use the corresponding half-extent directly. Set
`s = abs(dot(center_b - center_a,n)) - (radius_a + radius_b)`.
A positive `s` on any axis rejects the pair. With all axes overlapping,
the largest `s` chooses the least separating translation. This gap
still works under containment. For intervals `[-5,5]` and `[0,2]`,
the intersection length is 2 but the second interval needs to move
5 units right to touch the first interval's end.

The chosen axis supplies the reference face and its outward normal.
The incident edge is the other box face whose outward normal points
most against it. Resolve equally opposed incident faces by preferring
the local X axis. Center displacement sets the reference sign. A zero
projection uses positive on A and negative on B in their local frames.

```text
                           incident       ref tangent
                             edge            ^
   clip side plane (+half)  --●---------------+
                box A         |               | ref
                interior      |               | face
   clip side plane (-half)  --●---------------+
                           clipped ends      +-------> outward
```

In relative coordinates, clip the segment parameter `t ∈ [0,1]`
to both tangent side planes. Anchor its normal gap at the incident
support endpoint using the already computed SAT gap, then add the
normal component of distance from that endpoint. Keep points behind
or on the reference face and project their witnesses onto the
reference face. Retain each actual incident witness. When a tied face
clips away all points, try the remaining tied axes and otherwise
return `UnusableManifold`. No substitute witness is generated.

Two points on an extended patch give the future solver separate
lever arms about a box center. Supporting opposing moments at the
two ends can reduce rocking that a single central approximation
cannot model. The investigation verifies geometry and does not
measure angular solver behavior.
[Catto's sequential impulses and box clipping slides](https://box2d.org/files/ErinCatto_SequentialImpulses_GDC2006.pdf)

## Correctness results

Thirteen standalone tests passed. Focused fixtures check analytical
separations and individual witnesses, corner and face cases, vertex
and face transitions, ties, coincident and near-coincident centers,
rotated and near-parallel boxes, containment, shape validation and
small dyadic geometry at extreme valid coordinates.

The generated audit uses SplitMix64 with seed `0x78c1457ae29d301f`.
It creates 2,500 pairs for each of ten distributions per shape order.
Distributions include separation, deliberate overlap, exact dyadic
touching, near-boundary perturbations, containment, near-parallel
axes, aspect and size ratios, coordinate scales and coherent motion.
The last distribution replays a 50-sample deterministic sweep.
The near-boundary inputs use zero, roughly one ULP and `2^-40` m
signed perturbations at ordinary and large origins.

The box reference builds explicit vertices with independent rotation
formulas and tests edge crossings and inclusive vertex containment.
It computes projection clearances separately to quantify proximity
to a boundary and bracket the minimum translation. The mixed oracle
uses polygon inclusion and independent point-to-edge distances.
For circles, the oracle compares squared displacement and squared
sums of radii. The polygon world axes use a shared translated origin
to reduce loss of precision.

| Pair | Cases | Oracle hits | Candidate hits | One point | Two points | Ambiguous | Disagreements within band | Candidate separated |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Circle–circle | 25,000 | 19,842 | 19,944 | 19,944 | 0 | 756 | 102 | 5,056 |
| Circle–box | 25,000 | 20,452 | 20,442 | 20,442 | 0 | 754 | 184 | 4,558 |
| Box–circle | 25,000 | 19,800 | 19,790 | 19,790 | 0 | 752 | 158 | 5,210 |
| Box–box | 25,000 | 19,387 | 19,404 | 1,050 | 18,354 | 752 | 177 | 5,596 |
| Total | 100,000 | 79,481 | 79,580 | 61,226 | 18,354 | 3,014 | 621 | 20,420 |

All 10,000 exact dyadic touches agreed. There were zero errors on
generated inputs, zero classification disagreements outside the band
and zero invariant failures. The audit checked exact swap symmetry
for all pairs, independently compared each witness with its named
feature, checked AABB coverage and bracketed the smallest correcting
translation for 64,975 contacts. The rigid-transform subset covers
5,000 separated or generic-overlap base pairs, with each rechecked
after a translation of `(125000, -250000)` m and a rotation of
`0.731` radians. It verifies classification, point counts and keys
and compares untransformed normals, witnesses and separations.
The normal allowance scales inversely with displacement and shape
size because equally small coordinate errors change the direction
more strongly on short vectors.

| Observed maximum error | Value |
| --- | ---: |
| Unit normal length | 4.441e-16 |
| Witness distance from named surface feature | 3.989e-11 m |
| Separation identity | 6.060e-11 m |
| Local/world point round trip at center magnitudes below 100 m | 1.929e-12 m |
| Local/world point round trip at higher center magnitudes | 4.082e-11 m |
| Round trip for extent < 0.01 m at higher center magnitudes | 3.919e-11 m |
| Round trip for extent > 100 m at higher center magnitudes | 4.020e-11 m |
| Witness after translated-origin comparison | 3.897e-10 m |
| Normal after translated-origin comparison | 1.664e-10 |
| Separation after translated-origin comparison | 3.650e-11 m |
| Witness after rotated-frame comparison | 7.514e-15 m |
| Normal after rotated-frame comparison | 3.835e-15 |
| Separation after rotated-frame comparison | 2.220e-15 m |

At higher offsets, small and large boxes had similar absolute round
trip errors. The same error is a larger fraction of a small shape and
can change the classification of a nearly tangent pair. In this
suite the high-offset round trip error was below `4.1e-7` of the
minimum allowed half-extent. The measured results motivate the
proposed domain rather than a universal bound for all configurations.
A later precision comparison should target thin boxes, near touches
and tiny objects far from the origin.

## Bounded release observations

Windows version 10.0.26300 with Intel Core i9-12900KF and 24 visible
logical processors, using rustc 1.100.1, x86_64-pc-windows-msvc,
LLVM 23.1.5, Rust 2024 and `-C opt-level=3`. The fixture seed was
`0xa8724b1c882e03dd`. Each kernel used 4,096 preconstructed fixtures,
two warm-up sweeps, then five batches of 16 sweeps
(65,536 operations per batch). A monotonic `Instant` measured each
batch. Inputs and outputs passed through `black_box` and every repeat
matched its kernel's finite checksum. Rejection and contact cases
shared dimensions, angles and origins, varying displacement. Distances
were roughly meter-scale, with translation jitter of ±0.4 m for
mixed and box pairs. AABB times include reading both bound corners;
pair times include dispatch, result access and checksum work.

| Kernel | Median ns/op | Range ns/op | One/two-point contacts per sweep |
| --- | ---: | ---: | ---: |
| Circle AABB | 16.104 | 16.002–21.597 | n/a |
| Box AABB | 16.847 | 15.269–17.198 | n/a |
| Circle–circle separated | 21.227 | 20.633–22.469 | 0/0 |
| Circle–circle contact | 48.317 | 47.122–49.838 | 4096/0 |
| Circle–box separated | 29.622 | 26.195–31.258 | 0/0 |
| Circle–box contact | 50.554 | 48.918–54.066 | 4096/0 |
| Box–box SAT rejection | 20.851 | 20.807–26.509 | 0/0 |
| Box–box full manifold | 103.731 | 103.246–104.755 | 3/4093 |

The chosen SAT-reject fixtures separate on the first axis. The full
box path was the most expensive of these fixtures. This is a
preliminary kernel observation. It omits shape construction, indexing,
integration and solver work and cannot predict a production frame budget.

## Reproduce and pass the contract forward

From the repository root in PowerShell:

```powershell
New-Item -ItemType Directory -Force target/009a1 | Out-Null
$entry = 'investigations/physics-geometry/main.rs'
rustfmt --edition 2024 --check $entry
rustc --edition 2024 -C opt-level=3 -D warnings --test $entry -o target/009a1/physics-geometry-tests.exe
rustc --edition 2024 -C opt-level=3 -D warnings $entry -o target/009a1/physics-geometry.exe
clippy-driver --edition 2024 --emit=metadata -D warnings --test $entry -o target/009a1/geometry-tests.rmeta
clippy-driver --edition 2024 --emit=metadata -D warnings $entry -o target/009a1/geometry.rmeta
& target/009a1/physics-geometry-tests.exe
& target/009a1/physics-geometry.exe correctness
& target/009a1/physics-geometry.exe observe
```

Raw logs and environment, per-distribution counts, rounding examples,
all timing repeats and checksums are in `evidence/009a1/` where
locally available. [Evidence preservation](EVIDENCE.md)

For 009A.2, supply checked `Shape::Circle` or `Shape::Box` and a separate
stable collider test identity. Keep the coordinates and input ranges
above. Recompute `Shape::aabb()` from each current pose and use its
finite `min()` and `max()` corners. The brute-force oracle uses
`common_eligibility && a.overlaps(b)` with inclusive, outward-rounded
bounds. Treat the complete result of that predicate as the reference
set for every compared candidate. Put starts before ends on equal
sweep coordinates. Allow generated extras before the final predicate
and count duplicates separately. Normalize unordered pair IDs and
require no omissions or duplicates after filtering. Keep optional
narrow-phase cost separate. If invoking `contact`, pass the stable
IDs, preserve its separation semantics and surface errors as distinct
from misses. Report metric units and numerical ambiguities; keep
dynamic storage, broad-phase selection and production APIs subject to
their own review.

Remaining uncertainties include rotated tangency near rounding
limits, feature stability across tied axes and the narrow phase's
behavior over long repeated solver-driven pose changes. The audit
does not attempt exact real-arithmetic classification, arbitrary
rotations after accumulated integration, a solver contact persistence
policy or a production precision decision.
