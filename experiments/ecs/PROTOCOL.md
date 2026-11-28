# ECS comparison protocol

Protocol version 1 was established during 007A.0. If a later experiment
changes the protocol, document the revision, reason and affected results.

1. Use the same shared component types, seed, logical entities, component
   distribution, layout recipe, math, and step counts. Fix the operation
   counts for each workload and publish any case that does not match.
2. Verify both candidates against the reference before collecting timings.
   Compare live entities, invalid handles, component presence and values,
   query membership, and spawn/despawn outcomes by logical ID. Treat order
   as storage-dependent. Record validation failures separately.
3. Let both candidates implement each kernel using native iteration.
   Archetype columns stay aligned. A disordered recipe changes component
   insertion and removal order through the public contract. Run it alongside
   favorable homogeneous datasets and bounded high-churn datasets.
4. Use the same machine, power plan, toolchain, optimization, and workload
   settings. Run release binaries sequentially, with no competing workloads
   where practical. Alternate order and repeat sufficiently to show spread.
5. Warm fresh equivalent worlds using the same number of steps. Use
   fixed-step limits for the strongest before/after comparison. For
   duration-limited samples, report completed samples and actual measurement
   time. Time a complete operation even if the duration expires during it.
6. Label all boundaries. Keep build, setup, input preparation, correctness
   scans, memory estimation, and output separate from measured workload
   samples. Report setup wall time separately, including recipe generation.
   Charge both candidates the same structural churn, scratch handling and
   batch operations when part of the workload. Publish any new work-only
   initialization measurement under a separately specified boundary.
7. Report sample counts, mean, median, p95, p99, extrema, work count and
   rate. Keep raw per-repeat results, build and machine metadata. Very short
   samples may be influenced by timer resolution and overhead. State what
   the evidence supports and where variance or common harness work limits it.
8. Try 1,000 and 10,000 first. Check resource use before 100,000 or one
   million. Bound warm-up, measured work and simultaneous copies. The
   preparation demonstrates only reference workloads. Comparative ranking
   belongs to 007A.3.

## Memory accounting

Use identical counting boundaries and publish category definitions.

- Live payload is the sum of present component type sizes across live
  entities. A zero-sized marker contributes zero payload bytes.
- Estimate reserved storage from capacity × element size or documented
  allocation layout. Report entity metadata, sparse indices, dense entity
  indices, archetype metadata, component storage, free lists, and other
  significant auxiliary storage as separate categories.
- Count each allocation once. For co-located data, use a documented split
  so the categories add to one reserved total. Mark unavailable parts
  explicitly in the report or accompanying notes.
- Of those reserved bytes, separately report the unused portion when
  estimable. Report total reserved bytes divided by the live count where
  meaningful. Do not add unused bytes again to the reserved total.
- Keep workload logical-ID tables, verification snapshots or flags, input
  traces, and timing samples outside the store estimate. Report significant
  store-owned caches or other runtime allocation in auxiliary storage.
- Explain differences in slot padding, bucket allocation, control bytes,
  type alignment and allocator rounding. Some containers cannot expose
  exact reserved bytes through safe APIs. OS working-set or process
  counters include resources beyond the store and need a separate label.
