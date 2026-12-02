# Kira 0.12.6 stream health candidate

This Stage A experiment starts from the approved local 010B.2 lifecycle patch at Gamorama5000 revision `c1989b39e0c577c40c40b28d7740147d27764e42`. The incremental patch is for an isolated copy of that version. Adoption requires external approval. [Candidate diff](kira-0.12.6-health-candidate.patch) · [Stage A review](../../../REVIEW.md)

- Unmodified upstream archive SHA-256 `92df3bfdb0c2f061c5899695d1c1c8616b427005970f4b7fb129f587435b4644`, upstream revision `b0325713c2cf090f980b46246505509f838d48f5`.
- Approved lifecycle patch SHA-256 `5d176a3a1b44cf4902bed2102f1f5c68f8e8ea55c3d66cf8421fc1a6998744ea`.
- Incremental health candidate SHA-256 `e56df008a936b042af545c1345beb59433c83b8bb204bedaa8b7c8f002c14445`.

The preparation tool extracts the exact stage baseline to a fresh directory inside `target/`. It normalizes line endings in the four affected paths in that disposable checkout before applying the incremental diff. All locked dependencies and the Kira MIT and Apache-2.0 notices come from the immutable baseline. The controlled tests compile the exact candidate module with `rustc --test`. CPAL 0.18.2 participates in the native probe through the approved resolved graph. [Current provenance and licensing](../../../docs/DEPENDENCY_LICENSING.md)

```powershell
python -B experiments/audio/kira-health/prepare.py target/kira-health-replay
rustc --edition=2024 --test -D warnings target/kira-health-replay/health_tests.rs -o target/kira-health-replay/health-tests.exe
& target/kira-health-replay/health-tests.exe
$manifest = 'target/kira-health-replay/workspace/Cargo.toml'
cargo build --offline --locked --manifest-path $manifest --target-dir target --release -p gamorama5000-engine --features audio --example kira_health --example kira_lifecycle_approved
& target/release/examples/kira_health.exe
& target/release/examples/kira_lifecycle_approved.exe mock
& target/release/examples/kira_lifecycle_approved.exe native
```

The no-argument native probe is for a steady default endpoint. It expects one intentionally caught panic during gated cleanup. For an optional physical observation use a quiet, dedicated removable output you can disconnect without disturbing other applications. Confirm its endpoint/configuration, launch `& target/release/examples/kira_health.exe watch 20` and once `Running` appears, remove and reconnect only that output if safe. Record its name, actual connection changes, reported phases, diagnostics, and shutdown status. A transient phase can go unobserved between the 25 ms polls. The watch uses the existing Kira policy, including the possibility of remaining idle. `watch` accepts 1–60 seconds, bounds each diagnostic drain, and keeps backend owners alive through process exit if shutdown is unconfirmed. Playback admission policy remains a Stage B review subject. [Preserved Windows evidence](../../../evidence/010c1/final-native-probe.txt)
