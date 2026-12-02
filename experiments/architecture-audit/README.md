# H005 architecture audit reproduction

Run from the repository root with Python 3.13 and the audited Rust toolchain. The audited revision is `066b93c7918fcb0c0700debc991afc5e9ddd781d`. Reproductions can write to a new evidence directory and target directory. The following commands reproduce the core evidence with the original paths; choose fresh subdirectories to preserve a sealed run.

```powershell
$revision = '066b93c7918fcb0c0700debc991afc5e9ddd781d'
python -B experiments/architecture-audit/audit.py --revision $revision --strict --out evidence/h005/graphs
python -B experiments/architecture-audit/publish_graphs.py --revision $revision --graphs evidence/h005/graphs
python -B -m unittest discover -s experiments/architecture-audit -v
python -B experiments/architecture-audit/collect.py cargo evidence/h005/cargo
```

Use `--working-tree` with a separate graph folder for advisory checks on candidate source, including untracked Rust files. With `--strict` proposed errors set a nonzero exit status. Warnings cover SCCs already named in the proposed policy, with source locations under each component. Unresolved references and public type candidates need inspection. Changes within an already reviewed component, macro expansions, shadowed or block-scoped aliases, lexically ambiguous cfg scopes, pub visibility reachability, wildcard imports, traits and constructed paths are incomplete. The scan captures straightforward cfg conditions without evaluating them, and known file layout drives subsystem labels. Runtime and verified API edges are separate, curated analyses. No check runs during the production build.

Isolation copies exact input bytes from Git and builds with an explicit generated root. A case may remove specific source text only when the manifest records it. It uses `rustc --crate-type rlib`, a separately compiled test harness, and an external executable for selected public APIs. The Windows platform is the verified environment. Extern crates in selected cases come from the production locked Cargo build instead of a fresh resolution. The loader records exact direct artifacts and searches the resolved binary directories; it does not infer compile independence merely from linked libraries. Cases with no external dependencies require no Cargo build. Each selected case records commands, exit status, original hashes, copy hashes and generated source. Build products are disposable. Use a fresh scratch directory and separate evidence for iterations.

```powershell
New-Item -ItemType Directory -Force evidence/h005/validation | Out-Null
cargo build --offline --locked -p gamorama5000-engine --all-features --message-format=json > evidence/h005/validation/cargo-artifacts.jsonl
python -B experiments/architecture-audit/isolate.py --revision $revision --evidence evidence/h005/isolation --target target/h005-isolation-reproduction --cargo-artifacts evidence/h005/validation/cargo-artifacts.jsonl
```

Append case names to select a subset, for example `ecs physics-core physics-core-tests scene-document`. Expected failures use unmodified source where possible and show the exact missing dependency. `physics-core` needs the runtime module declaration removed, and its unchanged event tests still require ECS and the integration. `physics-core-tests` also removes that test module declaration. `scene-document` removes the activation and physics module wiring. `scene-json` retains JSON with the document adaptation and shows the activation test dependency. `asset-paths-adapted` and `audio-files-adapted` remove only the graphics-specific variant and its matching formatting/error-source arms from the copied asset module. The actual production source remains untouched.

Check the production workspace using the existing cached dependency graph:

```powershell
cargo fmt --all -- --check
cargo check --offline --locked --workspace --all-features --all-targets
cargo clippy --offline --locked --workspace --all-features --all-targets -- -D warnings
cargo test --offline --locked --workspace --all-features
cargo build --offline --locked --workspace --all-features
cargo check --offline --locked --workspace --no-default-features --all-targets
cargo clippy --offline --locked --workspace --no-default-features --all-targets -- -D warnings
cargo test --offline --locked --workspace --no-default-features
cargo build --offline --locked --workspace --no-default-features
cargo build --offline --locked --workspace --release --all-features
cargo check --offline --locked -p gamorama5000-engine --no-default-features
cargo test --offline --locked -p gamorama5000-engine --no-default-features
foreach ($feature in 'audio', 'audio-files', 'asset-png', 'scene-json', 'profiling') {
    cargo check --offline --locked -p gamorama5000-engine --no-default-features --features $feature
}
cargo run --offline --locked -p gamorama5000-benchmark -- --mode cpu --workload mixed --count 100 --warmup 1 --duration 1
```

Verify local archives, resolved identities and the protected baseline:

```powershell
python -B tools/preserve_evidence.py verify
python -B tools/audit_dependencies.py evidence/h005/dependencies --inventory evidence/h005/dependencies/DEPENDENCY_INVENTORY.csv
python -B experiments/architecture-audit/collect.py protected evidence/h005/validation
git diff --check
```

The protected check references the H005 baseline and the existing evidence layout. After integration of the audit documentation itself, a later reproduction can still invoke the individual historical checks with the corresponding baseline and should review its working-tree paths separately. Cross-platform compilation, native windows and real output-device failure cases are outside this reproduction. See [the main audit](../../docs/ARCHITECTURE_AUDIT.md) for the verified limits and [the proposed policy](../../docs/ARCHITECTURE_DEPENDENCY_POLICY.md) for decisions awaiting review.

After collecting the command logs under `evidence/h005/validation/` and the final isolation evidence, run `python -B experiments/architecture-audit/finalize.py` to assemble the review, manifest and local ZIP. The finalization script expects the H005 log files, and the bundle omits previous historical archives and build products.
