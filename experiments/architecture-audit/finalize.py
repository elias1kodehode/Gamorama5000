"""Build the H005 validation inventory, external review and compact local bundle."""
import json
from pathlib import Path
import re
from zipfile import ZIP_DEFLATED, ZipFile

from audit import git, write_json
from collect import digest

BASE = Path("evidence/h005")
VALIDATION = BASE / "validation"
TOOLS = Path(__file__).resolve().parent.relative_to(Path.cwd().resolve())
DOCS = [Path("docs/ARCHITECTURE_AUDIT.md"), Path("docs/ARCHITECTURE_DEPENDENCY_POLICY.md")]
ARCHIVE = BASE / "external-review.zip"


def read(path):
    raw = path.read_bytes()
    encoding = "utf-16" if raw.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    return raw.decode(encoding).replace("\r\n", "\n")


def stats(log):
    found = [(int(passed), int(failed), int(ignored)) for passed, failed, ignored in
             re.findall(r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored", log, re.M)]
    return [dict(passed=passed, failed=failed, ignored=ignored) for passed, failed, ignored in found]


def manifest():
    protected = json.loads(read(VALIDATION / "protected.json"))
    validations = {}
    for path in sorted(VALIDATION.glob("*.log")):
        raw = read(path)
        code = re.findall(r"^exit=(\d+)$", raw, re.M)
        validations[path.name] = int(code[-1]) if code else None
    result = {
        "head": protected["head"],
        "environment": read(BASE / "baseline.txt"),
        "tracked_and_index_unchanged": True,
        "new_versionable_paths": protected["new_paths"],
        "protected_audit": protected,
        "validation_exit_codes": validations,
        "workspace_all_features_counts": stats(read(VALIDATION / "03-cargo-test.log")),
        "workspace_no_default_counts": stats(read(VALIDATION / "06-cargo-test.log")),
        "engine_no_default_counts": stats(read(VALIDATION / "15-cargo-test-engine-no-default.log")),
        "isolation_cases": json.loads(read(BASE / "isolation/status.json")),
        "not_reexecuted": ["Native windows and graphics presentation", "Physical audio opening and device failure",
                           "Ignored benchmark and hardware-dependent test cases", "Non-Windows target builds",
                           "Cold/incremental compile and crate separation performance comparisons"],
        "earlier_experiments": ["isolation-initial", "isolation-v2", "isolation-v3"],
        "predecessor_review": "previous-review.md",
        "artifact_inventory_scope": "H005 evidence at seal time, excluding self and bundle files",
        "evidence": {
            p.relative_to(BASE).as_posix(): {"bytes": p.stat().st_size, "sha256": digest(p)}
            for p in sorted(BASE.rglob("*")) if p.is_file()
            and p not in {VALIDATION / "manifest.json", ARCHIVE, ARCHIVE.with_suffix(".zip.sha256"),
                          BASE / "final-review.md"}
        },
    }
    write_json(VALIDATION / "manifest.json", result)
    return result


def table_of_checks(manifest):
    expected_failures = {"isolation-initial.log", "isolation-v2.log", "isolation-v3.log",
                         "checker-tests-initial.log", "bundle-initial.log"}
    no_exit_line = {"cargo-artifacts.stderr.log"}
    missing = [name for name, code in manifest["validation_exit_codes"].items()
               if code != (1 if name in expected_failures else None if name in no_exit_line else 0)]
    assert not missing, missing
    return "\n".join(f"| `{name}` | {code if code is not None else 'see linked command record'} |"
                     for name, code in manifest["validation_exit_codes"].items())


def section(path, language):
    return f"### `{path.as_posix()}`\n\n```{language}\n{read(path).rstrip()}\n```\n"


def handoff(info):
    changed = "\n".join(f"- `{name}`" for name in info["new_versionable_paths"])
    checks = table_of_checks(info)
    lines = r"""# H005 external architecture review

## Starting and final state

The audit started at **066b93c7918fcb0c0700debc991afc5e9ddd781d**, the clean committed result of 010C.1. Branch `main` matched `origin/main` when checked locally. The final revision and index match the starting revision and index. All baseline tracked paths match, including engine, sandbox, Cargo manifests and lockfile, vendored Kira, and accounting. New paths are restricted to the H005 documentation and experimental tools. `REVIEW.md` and evidence are ignored. Stage checkpoints and the retained prior review are under `evidence/h005/`.

H005 inspected production and executed isolated copies. The policy is a proposal, and the checker is advisory. The production workspace has no new member, source or dependency. Milestone 011 and H006 did not begin.

**Environment.** Windows NT 10.0.26300.0, x86_64-pc-windows-msvc, Rust/Cargo 1.100.1 and Python 3.13.7. Cargo operations used the locked offline cache. `evidence/h005/baseline.txt` records exact tools and working tree.

## Required conclusions

1. **Independence today.** Seven Windows feature configurations compiled. At runtime ECS, foundational math, physics, scene documents, CPU drawing, asset paths and disabled audio can work without a native window. Exact source independence is strongest at ECS and the foundation. Physics and scene cores needed namespace adaptations to compile by themselves. The packaged crate retains the graphics foundation across features.
2. **Strongest boundaries.** ECS, transforms/camera and engine-owned input and timing were compiled and tested from exact source with unrelated source absent. ECS identity and borrowing constraints, engine-owned drawing inputs and the opaque texture and audio handle boundaries also bear preserving.
3. **Most coupled.** The native app owns event-loop coordination, pacing, input, retained drawing and redraw dispatch. Scene physics bridges authored data, codecs, ECS, physics and the runtime. These adapters intentionally cover multiple systems. Asset paths couple to textures through the error type.
4. **Confirmed violations.** No violation of an existing documented rule was demonstrated in the inspected source. The asset error case is demonstrated avoidable type coupling. Graphics dependencies in all engine feature variants are a measured packaging limitation.
5. **Cycles.** With profiling, application and renderer exchange observer types, and the profiler imports the renderer serializer and re-exports entry points. The native audio/core cycle preserves session, voice and sample ownership through close and abandonment. Namespace forwards alone do not create an implementation cycle.
6. **Compiler enforcement.** Cargo package acyclicity, source visibility, borrowing, opaque type identity and supported cfg selections. External ECS, physics, scene and audio probes confirm selected public paths with unrelated source genuinely absent or deliberately omitted.
7. **Developer discipline.** Cross-module layer directions, choice of which private or crate-visible APIs to consume, scopes of integration tests, intentional exceptions and avoiding new feature-unification hazards.
8. **Best boundary improvements.** Consider giving upload errors a graphics-specific ownership boundary. Keep runtime integration distinct from core sources and separate CPU profiling data from native observers if it grows. Preserve native session lifetime guarantees.
9. **Automation.** Adopt the tested lexical checker for advisory review if approved. Require manual or compiler-backed follow-up for unresolved or tricky cases. Seven fixtures passed, and baseline results were zero proposed errors, two reviewed SCC warnings and 21 unresolved signals.
10. **Selective separation.** ECS is a feasible candidate. Physics core is plausible with integration and test wiring changes. Benefits are stronger package enforcement and independent builds for actual standalone consumers. No build-time or runtime speedup was measured.
11. **Milestone 011.** A restructure is unnecessary before beginning the first playable milestone. Keep the existing crate and concrete seams.
12. **UltraMegaPang and editor.** The current engine is a suitable basis for the first game. It gives the future editor authored identity, parsing and staging primitives. Real asset reload, selection and editing needs should drive any editor packaging changes. This audit did not verify an editor or 3D runtime.
13. **Unresolved questions.** Will any real headless tool need a smaller Cargo graph? Will external scene/JSON consumers require stronger feature and version guarantees? Should resource reload and ownership support editor workflows? What evidence would justify isolating a native backend or moving core crates? Non-Windows support and physical audio device recovery were not tested in H005.

## Evidence classes

- **Source inspected** covers responsibilities, local owner fields, facade signatures and build declarations in the appended report.
- **Static detection** covers 2,591 source edge locations in 99 Rust files and 34 deduplicated internal pairs. The scan is lexical.
- **Manually checked** covers 53 curated source, API and runtime anchors resolved against the audited snapshot. Each anchor includes location and excerpt.
- **Compiler verified** covers workspace builds and exact/adapted source isolation cases. Five exact-scope library failures and two retained integration test build failures located actual boundaries.
- **Runtime verified** covers isolated test executables, external public probes and the mixed CPU benchmark. Historical native 010C.1 checks were seal-verified and marked as prior evidence.
- **Experimental approximation** covers grouping, public declaration counts and optional-cfg lexical labeling. Coupling metrics are descriptive.
- **Unverified** covers other targets, native graphics interaction, physical audio endpoint failure and the effect of a production split on compilation or runtime speed.
- **Recommendations** cover proposed rules and potential future seams. They require the owner's decision.

## Changed files and responsibilities

The exact new versionable file list appears below. The audit and proposed policy are new documents. The scanner extracts source and checker data, `test_audit.py` supplies policy fixtures, `policy.json` records the proposal, `verified-edges.tsv` and `publish_graphs.py` verify curated evidence, and the diagram files contain separate graph views. The isolation harness compiles exact and adapted source from the audited revision. The collection and finalization tools capture locked metadata, verify protected paths and assemble this review. The experiment README documents reproduction.

CHANGED_FILES

The final ignored review is this file, with a copy at `evidence/h005/final-review.md`. The final validation manifest enumerates evidence paths and hashes. The local external bundle is `evidence/h005/external-review.zip`, with a companion SHA-256 file. Build products live below `target/h005-isolation-final/`. Incremental evidence and failed attempts remain intact in `evidence/h005/`.

## Validation record

The all-feature run passed 379 unit and integration tests and 34 doctests, with 10 ignored. The no-default workspace run passed 339 unit and integration tests and 31 doctests, with six ignored. The feature-specific package checks and the 20-case final isolation driver passed. The initial checker fixture failed because its assertion included an unrelated crate-root re-export. Initial isolation attempts found probe and Cargo search mistakes, then the file-audio asset error blocker. Those attempts are retained. Corrected runs matched their stated expectations. The dependency audit passed with 299 locked package records. H001 archive verification covered 16,875 files and 3,864 directories. The final protected check validated prior manifests and archive members, and verified unchanged tracked paths and index.

| Validation log | Exit |
| --- | ---: |
CHECKS

The Windows mixed CPU benchmark was a headless smoke test, with 2,236 measured iterations at 100 commands and 2,376 vertices per iteration. It does not measure GPU speed or imply a performance gain from separation. Workspace build logs use the existing Cargo cache. Native GUI and output endpoint verification were covered by prior work and were not rerun in H005. Historical timed observations among ignored tests remain ignored here.

## Owner decisions

- Approve, revise or decline the proposed boundary policy and advisory checker.
- Decide whether a measured headless consumer justifies separating the asset error types or pursuing a real source/package extraction experiment.
- Retain the documented JSON feature exception until a consumer requires a different contract.
- Preserve native audio teardown invariants if backend ownership changes. Continue with milestone 011 only after reviewing the audit.

## Architectural report and reproduction

The full report and proposal are reproduced below. Source excerpts and graph data are also in the evidence bundle. The core reproduction commands, test configurations and constraints follow the report.

""".replace("CHANGED_FILES", changed).replace("CHECKS", checks)
    parts = [lines, *(read(doc) for doc in DOCS), read(TOOLS / "README.md")]
    parts.append("## Graph diagrams and subsystem matrix\n\n"
                 "Read edges from dependent to dependency. The matrix codes also appear in the main report.\n")
    parts.extend(section(p, "mermaid") for p in sorted((TOOLS / "diagrams").glob("*.mmd")))
    parts.append(section(BASE / "graphs/matrix.csv", "csv"))
    parts.append("## Checked source excerpts\n\n"
                 "Excerpts below accompany the source, public API and runtime relationship analysis.\n")
    for kind in ("source", "public", "runtime"):
        graph = json.loads(read(BASE / f"graphs/{kind}-verified.json"))
        excerpts = "\n".join(f"{e['source_location']} | {e['source']} -> {e['target']}\n  {e['excerpt']}"
                             for e in graph["edges"])
        parts.append(f"### {kind.capitalize()}\n\n```text\n{excerpts}\n```")
    parts.append("## Complete analysis and isolation harness source\n")
    for path in sorted(TOOLS.glob("*")):
        lang = {".py": "python", ".json": "json", ".tsv": "tsv"}.get(path.suffix)
        if path.is_file() and lang:
            parts.append(section(path, lang))
    parts.append("## Generated Rust roots and public probes\n\n"
                 "The sources below are the complete generated Rust wiring. "
                 "The isolated modules are copies of production sources, with exact removals declared in the harness.\n")
    parts.extend(section(p, "rust") for p in sorted((BASE / "isolation").rglob("*.rs")))
    review = "\n\n".join(part.rstrip() for part in parts) + "\n"
    Path("REVIEW.md").write_text(review, encoding="utf-8")
    (BASE / "final-review.md").write_text(review, encoding="utf-8")


def bundle():
    paths = {Path("REVIEW.md"), *DOCS, BASE / "baseline.txt", VALIDATION / "manifest.json"}
    paths.update(p for p in TOOLS.rglob("*") if p.is_file() and "__pycache__" not in p.parts)
    for name in ("cargo", "graphs", "isolation", "validation"):
        paths.update(p for p in (BASE / name).rglob("*") if p.is_file())
    paths.add(BASE / "dependencies/DEPENDENCY_INVENTORY.csv")
    for path in paths:
        assert path.is_file(), path
    with ZipFile(ARCHIVE, "w", compression=ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(paths):
            archive.write(path, path.as_posix())
    with ZipFile(ARCHIVE) as archive:
        assert archive.testzip() is None
        assert set(archive.namelist()) == {p.as_posix() for p in paths}
    seal = ARCHIVE.with_suffix(".zip.sha256")
    seal.write_text(f"{digest(ARCHIVE)}  {ARCHIVE.name}\n", encoding="utf-8")
    print(f"Review and {len(paths)}-entry evidence ZIP created, {ARCHIVE.stat().st_size:,} bytes.")


def main():
    assert not git("diff", "--cached", "--name-only")
    info = manifest()
    assert set(info["isolation_cases"].values()) == {"as-expected"}
    handoff(info)
    bundle()


if __name__ == "__main__":
    main()
