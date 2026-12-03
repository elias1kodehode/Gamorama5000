"""Verify scope, checks and evidence, then assemble the local 011B review bundle."""
import csv
import hashlib
import json
from pathlib import Path
import re
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

BASE = Path("evidence/011b")
CHECKS = BASE / "correction-validation"
PRIOR = BASE / "before-correction"
EXP = Path("experiments/viewport-mapping")
PRODUCTION = [Path("crates/engine/src") / p for p in
              ("lib.rs", "transform.rs", "viewport.rs", "viewport/tests.rs")]
DOCS = [Path("docs") / p for p in ("ARCHITECTURE.md", "DECISIONS.md", "VIEWPORT_MAPPING.md")]
NEW_RESEARCH = [EXP / p for p in ("main.rs", "run.py", "finalize.py")]
REV = "f21b0cec8c07d19590588258403ba4483d038246"
ZIP = BASE / "external-review.zip"


def git(*args):
    return subprocess.check_output(["git", *args]).decode().strip()


def read(path):
    data = path.read_bytes()
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    return data.decode(encoding).replace("\r\n", "\n")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def json_file(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def history():
    count = 0
    for name in ("h004/historical.sha256", "010b2/production/release-artifacts.sha256",
                 "010b3/final.sha256", "010c/final.sha256", "010c1/stage-a.sha256", "010c1/stage-b/final.sha256"):
        for row in read(Path("evidence") / name).splitlines():
            checksum, path = row.split("  ", 1)
            assert sha(Path(path)) == checksum, path
            count += 1
    expected = {
        Path("evidence/h004.zip"): "748a41c75eedf8cec779304ec87a26e0b70d9677805b2b7b5b44035892609276",
        Path("evidence/008b4.zip"): "6a7bf534273627a49654da3df50d01dbb2f45dd5c23a1651a79da8f679022bcc",
        Path("evidence/009b2b.zip"): "73357866414dc6c6649fef4eaf0bb9fe601053e5b746eff682d05fab974e7138",
    }
    for assignment in ("h005", "h006", "011a"):
        path = Path(f"evidence/{assignment}/external-review.zip")
        expected[path] = read(path.with_suffix(".zip.sha256")).split()[0]
    for path, checksum in expected.items():
        assert sha(path) == checksum, path
        with ZipFile(path) as archive:
            assert archive.testzip() is None, path
    return {"historical_hash_rows": count, "archives": {str(path): h for path, h in expected.items()}}


def verify():
    assert git("rev-parse", "HEAD") == REV and not git("diff", "--cached", "--name-status")
    modified = git("diff", "HEAD", "--name-only").splitlines()
    added = git("ls-files", "--others", "--exclude-standard").splitlines()
    assert set(map(Path, modified)) == {*PRODUCTION[:2], *DOCS[:2]}, modified
    assert set(map(Path, added)) == {*PRODUCTION[2:], DOCS[2], *NEW_RESEARCH}, added
    git("diff", "--check")
    for name in added:
        content = read(Path(name))
        assert content.endswith("\n") and all(line == line.rstrip() for line in content.splitlines()), name
    git("check-ignore", "REVIEW.md", "evidence/011b/preflight.txt")
    logs = sorted(CHECKS.glob("*-cargo-*.log"))
    assert len(logs) == 9 and all(read(path).splitlines()[-1] == "exit=0" for path in logs)
    assert "15 passed; 0 failed" in read(CHECKS / "07-cargo-test.log")
    assert "6 passed; 0 failed" in read(CHECKS / "08-cargo-test.log")
    inventory = BASE / "dependencies/DEPENDENCY_INVENTORY.csv"
    assert read(inventory) == read(Path("docs/DEPENDENCY_INVENTORY.csv"))
    assert "299 locked records" in read(BASE / "dependencies.log")
    assert "16,875 files and 3,864 directories; 459,296,312 bytes" in read(BASE / "h001.log")
    for name in ("dependencies", "h001", "advisory-baseline"):
        assert read(BASE / f"{name}.log").splitlines()[-1] == "exit=0", name
    assert read(CHECKS / "advisory-candidate.log").splitlines()[-1] == "exit=0"

    graph = json.loads(read(CHECKS / "advisory-candidate/cycles.json"))
    before = json.loads(read(BASE / "advisory-baseline/cycles.json"))
    assert graph["subsystems"] == before["subsystems"]
    delta = set(map(tuple, graph["subsystem_edges"])) - set(map(tuple, before["subsystem_edges"]))
    assert delta == {("viewport", "Transforms/camera")}
    module_edges = json.loads(read(CHECKS / "advisory-candidate/source-edges.json"))
    viewport_edges = [r for r in module_edges if r["source"] == "viewport" or r["target"] == "viewport"]
    assert {r["target"] for r in viewport_edges if r["source"] == "viewport"} == {"Rust", "Transforms/camera"}
    json_file(BASE / "viewport-edges.json", viewport_edges)

    isolated = BASE / "isolated-final"
    harness = json.loads(read(isolated / "manifest.json"))
    assert all(sha(Path("crates/engine/src") / name) == checksum for name, checksum in harness["source"].items())
    assert sha(EXP / "main.rs") == harness["harness_sha256"]
    assert all(command["exit"] == 0 for command in harness["commands"])
    assert "21 passed; 0 failed" in read(isolated / "tests.log")
    assert sha(PRIOR / ZIP.name) == read(PRIOR / (ZIP.name + ".sha256")).split()[0]
    raw = list(csv.DictReader(read(isolated / "samples.csv").splitlines()))
    assert len(raw) == 459 and all(r["operations"] == "8192" for r in raw)
    assert all(sum(r["stage"] == stage for r in raw) == 153 for stage in ("construct", "project", "pick"))
    assert all(int(r["elapsed_ns"]) > 0 for r in raw)
    return modified, added, history()


def test_total(filename):
    rows = re.findall(r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored", read(CHECKS / filename))
    return [sum(int(row[i]) for row in rows) for i in range(2)]


def review(modified, added, history_record):
    all_passed, all_ignored = test_total("03-cargo-test.log")
    default_passed, default_ignored = test_total("04-cargo-test.log")
    timing = list(csv.DictReader(read(BASE / "isolated-final/summary.csv").splitlines()))
    prior_timing = list(csv.DictReader(read(PRIOR / "isolated-final/summary.csv").splitlines()))
    old_make = next(float(r["median_ns"]) for r in prior_timing if r["stage"] == "construct")
    new_make = next(float(r["median_ns"]) for r in timing if r["stage"] == "construct")
    table = "\n".join(
        f"| {r['stage']} | {int(r['operations']):,} | {float(r['mean_ns']):.2f} | "
        f"{float(r['median_ns']):.2f} | {float(r['p95_ns']):.2f} |" for r in timing)
    files = "\n".join(f"- {status} `{path}`" for status, group in (("Modified", modified), ("Added", added))
                      for path in sorted(group))
    return f"""# 011B external review

## Scope and Git state

Starting and final HEAD is `{REV}` on main. The committed 011A baseline started clean. The final index is empty. The approved scope is pure production mapping, compatible internal camera math, tests, documentation and reproducible evidence. The tracked diff consists of the listed files. This handoff stops before 011C.

## Implementation and decisions

The new public `viewport` module prepares an immutable value with client metrics, panel, continuous content, pixel coverage, camera and reference extent. Legacy retains the original f32 effective camera extent. Fit and fixed height use validated f64 inputs. Fixed height shares the whole-panel transform with legacy and only changes the reference extent calculation. The public camera signatures and operations are preserved, with the new projection methods sharing two internal camera helpers. Distinct concrete point wrappers prevent mixing physical, logical and viewport coordinates. Separate caller-owned metrics and frame identities allow camera-only frame changes.

## External review correction

The original Rust implementation accepted the reported camera at (1e20, 0) with a 45-degree rotation in an 800 × 600 fit view. It produced identical world X coordinates at all four corners. Reprojecting those points returned approximately (50, −50), (450, 350), (750, 650) and (350, 250). The constructor now rejects material error on any corner round trip as `Unrepresentable`. Each axis allows the smaller of 0.25 physical pixels and one eighth of the continuous content extent. A large rotated camera with subpixel residuals and a fit view that reduces residuals through physical scaling both pass regression tests. The repro source and log are included, and the previous bundle and timings remain in `evidence/011b/before-correction/`.

The mathematical and API contract, exact 800 × 600 example, outcomes and numerical limits appear below. Continuous half-open edges are authoritative. The integer scissor uses centers with bounds `[ceil(a−0.5), ceil(b−0.5))`. The pure math accepts positive u32 client dimensions without consulting graphics limits. Construction rejects invalid bounds, nonfinite settings, overflow, degenerate projection and empty pixel coverage. Runtime conversion can fail if the requested point lies outside the representable domain. The camera can have less usable resolution at large world magnitudes. Future f32 viewport state may require validation to keep the GPU clip boundaries consistent.

## Validation and evidence

- All-feature workspace checks passed, with **{all_passed} passing unit, integration and doctest results** and {all_ignored} ignored. Workspace no-default tests reported **{default_passed} passed** and {default_ignored} ignored. Both strict Clippy configurations, locked offline checks, formatting and the focused engine-only no-default tests passed.
- Fifteen focused mapping and six camera tests passed. The generated mapping test exercises 120 validated configurations and 2,880 deterministic interior points, with a physical round-trip tolerance of 10⁻⁸ px and 10⁻¹⁰ px for logical/viewport conversions. Separate expected cases assert coverage, picking, projections and errors.
- The isolation harness compiled exact copies of production transform, mapping and mapping tests with rustc, without Cargo, a window, GPU or subsystem stubs. All 21 tests passed. A harness-local lint allowance covers a drawing helper unused in isolation and keeps production source byte-identical. The final isolated Clippy and optimized build passed.
- The H005 advisory checker reported zero errors, two existing cycle warnings and 21 existing unresolved lexical signals. Its only new subsystem edge was `viewport → Transforms/camera`. Its module signals also identify Rust std; source isolation establishes the actual compilation boundary.
- The 299 locked dependency and license records match the baseline inventory. H001 archive verification checked 16,875 files and 3,864 directories. Prior seals verified {history_record['historical_hash_rows']} historical records and {len(history_record['archives'])} archives. Protected-path checks and `git diff --check` passed. Window, rendering, shader, input, asset, audio, physics, ECS, Cargo manifest and lock paths are outside the diff.

## Optimized CPU measurements

Windows x86-64 on a 12th Gen Intel Core i9-12900KF with Rust 1.100.1 and `-C opt-level=3`. Exact production code, 64 varied fixtures, three repetitions, one discarded warm-up batch per stage per repetition and 51 measured batches of 8,192 calls per stage. Measurements include loop indexing and compiler barriers. Construction starts from validated metrics and a prebuilt camera. Picking includes both hits and misses. The batch measurement excludes fixtures and logging. Values summarize nanoseconds per operation from batch averages.

| Operation | Calls | Mean ns | Median ns | p95 ns |
| --- | ---: | ---: | ---: | ---: |
{table}

The mapping stores fixed-size values and performs no heap allocation. The median construction batch measured {old_make:.2f} ns per call before correction and {new_make:.2f} ns after correction in separate runs of the same workload. These are CPU observations with normal run-to-run variation.

## Remaining for 011C

Bind events and prepared/presented mappings to window and frame identities. Decide how to retain a bounded set of mappings and route unavailable results during metrics transitions. Verify that the GPU viewport and pixel-center bounds match the picking rectangle across resize and fractional DPI. The production loop and input API have not been wired to the new mapping. Offscreen rendering, UI layout, integer pixel-art placement and interpolation are outside this implementation.

## Changed paths

{files}
- Ignored handoff `REVIEW.md` and evidence under `evidence/011b/`.

## Reproduction and evidence

From the repository root, run:

```powershell
python -B experiments/viewport-mapping/run.py target/011b-reproduction
cargo test --locked --offline -p gamorama5000-engine --no-default-features --lib viewport::tests
cargo test --locked --offline --workspace --all-features
cargo test --locked --offline --workspace --no-default-features
python -B experiments/architecture-audit/audit.py --working-tree --strict --out target/011b-advisory
```

`evidence/011b/validation.json` records test totals, scope and prior seals. Cargo logs include exact commands and exit codes. The isolated manifest verifies the source copies and commands. Raw timing and summaries are under `evidence/011b/isolated-final/`. The evidence manifest authenticates the ZIP members. The companion SHA-256 authenticates the ZIP.

## Public API and mathematical contract

"""


def main():
    modified, added, historical = verify()
    results = BASE / "validation.json"
    json_file(results, {"revision": REV, "branch": git("branch", "--show-current"),
                        "index": [], "modified": modified, "added": added,
                        "workspace_all_features": test_total("03-cargo-test.log"),
                        "workspace_no_default_features": test_total("04-cargo-test.log"),
                        "focused_viewport_passed": 15, "focused_camera_passed": 6,
                        "isolated_passed": 21, "history": historical, "git_diff_check": "passed"})
    contents = [review(modified, added, historical), read(DOCS[2]), "## Complete production and experiment source\n"]
    for path in (*PRODUCTION, *NEW_RESEARCH):
        language = "rust" if path.suffix == ".rs" else "python"
        contents.append(f"### `{path.as_posix()}`\n\n```{language}\n{read(path).rstrip()}\n```\n")
    document = "\n".join(contents).rstrip() + "\n"
    Path("REVIEW.md").write_text(document, encoding="utf-8")
    (BASE / "final-review.md").write_text(document, encoding="utf-8")
    paths = {Path("REVIEW.md"), *PRODUCTION, *DOCS, *NEW_RESEARCH}
    manifest = BASE / "manifest.json"
    paths.update(p for p in BASE.rglob("*") if p.is_file() and p != manifest and not p.is_relative_to(PRIOR)
                 and p.name not in {
        ZIP.name, ZIP.name + ".sha256", "previous-review.md", "final-review.md",
        "metadata-full.json", "benchmark.log"})
    assert BASE / "isolated-final/manifest.json" in paths
    json_file(manifest, {"revision": REV, "members_sha256": {p.as_posix(): sha(p) for p in sorted(paths)}})
    paths.add(manifest)
    with ZipFile(ZIP, "w", ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(paths):
            archive.write(path, path.as_posix())
    with ZipFile(ZIP) as archive:
        assert archive.testzip() is None and set(archive.namelist()) == {p.as_posix() for p in paths}
        assert all(archive.read(p.as_posix()) == p.read_bytes() for p in paths)
    ZIP.with_suffix(".zip.sha256").write_text(f"{sha(ZIP)}  {ZIP.name}\n", encoding="utf-8")
    print(f"Verified protected paths and {len(paths)} archive members.")


if __name__ == "__main__":
    main()
