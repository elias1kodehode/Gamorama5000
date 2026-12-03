"""Check final 011C.1 scope and evidence, then assemble the external review."""
import csv
import hashlib
import json
from pathlib import Path
import re
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

BASE = Path("evidence/011c1")
HERE = Path("experiments/native-viewport")
CORRECTION = BASE / "viewport-correction"
APPROVED = BASE / "before-viewport-correction"
HEAD = "d67f67c7bf147ed056987201afded2e41f61de0c"
ZIP = BASE / "external-review.zip"
TRACKED = {
    "benchmark/src/config.rs", "benchmark/src/main.rs", "benchmark/src/sprites.rs",
    "crates/engine/src/application.rs", "crates/engine/src/drawing.rs",
    "crates/engine/src/drawing/geometry.rs", "crates/engine/src/drawing/sprites.rs",
    "crates/engine/src/lib.rs", "crates/engine/src/profiling.rs", "crates/engine/src/rendering.rs",
    "crates/engine/src/rendering/sprites.rs", "crates/engine/src/transform.rs", "crates/engine/src/viewport.rs",
    "docs/ARCHITECTURE.md", "docs/DECISIONS.md", "sandbox/src/main.rs",
}
ADDED = {
    "crates/engine/src/presentation.rs", "crates/engine/src/presentation/tests.rs",
    "docs/NATIVE_VIEWPORT_PRESENTATION.md", "sandbox/src/viewport_demo.rs",
    *(f"experiments/native-viewport/{name}" for name in
      ("README.md", "bench.py", "capture.py", "verify.py", "finalize.py")),
}


def read(path):
    data = path.read_bytes()
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    return data.decode(encoding).replace("\r\n", "\n")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def dump(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def git(*args):
    return subprocess.check_output(["git", "-c", "core.safecrlf=false", *args]).decode().strip()


def logs():
    logs = sorted((CORRECTION / "checks").glob("*.log"))
    assert len(logs) == 10
    for file in logs:
        assert read(file).splitlines()[-1] == "exit=0", file
    for file in ("native-capture.log", "native-performance.log", "dependencies.log", "h001.log",
                 "advisory-baseline.log", "advisory-candidate.log"):
        assert read(BASE / file).splitlines()[-1] == "exit=0", file
    for file in ("capture.log", "pixels.log", "advisory-candidate.log"):
        assert read(CORRECTION / file).splitlines()[-1] == "exit=0", file
    focused = read(CORRECTION / "checks/focused.log")
    assert "1532601 ordinary fit sizes prepared with matching integer pixel coverage" in focused
    assert "8 passed; 0 failed" in focused
    reproduction = read(CORRECTION / "reproduction.log")
    assert "usable fit sizes rejected: [[656, 603], [328, 301], [1312, 1201]]" in reproduction
    counts = {}
    for label, file in (("all_features", "03-test.log"), ("no_default", "06-test.log"),
                        ("engine_only", "07-test.log")):
        results = re.findall(r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored",
                             read(CORRECTION / "checks" / file))
        assert results
        counts[label] = dict(zip(("passed", "ignored"), [sum(int(r[i]) for r in results) for i in range(2)]))
    assert "16,875 files and 3,864 directories; 459,296,312 bytes" in read(BASE / "h001.log")
    assert read(BASE / "dependencies/DEPENDENCY_INVENTORY.csv") == read(Path("docs/DEPENDENCY_INVENTORY.csv"))
    return counts


def protected():
    assert git("rev-parse", "HEAD") == HEAD and git("branch", "--show-current") == "main"
    assert not git("diff", "--cached", "--name-only")
    assert set(git("diff", "HEAD", "--name-only").splitlines()) == TRACKED
    assert set(git("ls-files", "--others", "--exclude-standard").splitlines()) == ADDED
    git("diff", "--check")
    for name in ADDED:
        content = read(Path(name))
        assert content.endswith("\n") and all(line == line.rstrip() for line in content.splitlines()), name
    git("check-ignore", "REVIEW.md", "evidence/011c1/preflight.txt")
    archived = {}
    for name in ("h005", "h006", "011a", "011b"):
        path = Path(f"evidence/{name}/external-review.zip")
        assert sha(path) == read(path.with_suffix(".zip.sha256")).split()[0], path
        with ZipFile(path) as z:
            assert z.testzip() is None
            archived[name] = {"sha256": sha(path), "members": len(z.namelist())}
    path = APPROVED / ZIP.name
    assert sha(path) == read(path.with_suffix(".zip.sha256")).split()[0]
    with ZipFile(path) as z:
        assert z.testzip() is None
        archived["011c1_before_correction"] = {"sha256": sha(path), "members": len(z.namelist())}
    prior_hash_count = 0
    for name in ("h004/historical.sha256", "010b2/production/release-artifacts.sha256",
                 "010b3/final.sha256", "010c/final.sha256", "010c1/stage-a.sha256", "010c1/stage-b/final.sha256"):
        for line in read(Path("evidence") / name).splitlines():
            expected, filename = line.split("  ", 1)
            assert sha(Path(filename)) == expected, filename
            prior_hash_count += 1
    return {"head": HEAD, "branch": "main", "index": [], "modified": sorted(TRACKED), "new": sorted(ADDED),
            "git_diff_check": "passed", "historical_archive_seals": archived, "historical_hash_records": prior_hash_count}


def graph():
    baseline = json.loads(read(BASE / "advisory-baseline/cycles.json"))
    candidate = json.loads(read(CORRECTION / "advisory-candidate/cycles.json"))
    assert baseline["subsystems"] == candidate["subsystems"]
    before = set(map(tuple, baseline["subsystem_edges"]))
    after = set(map(tuple, candidate["subsystem_edges"]))
    delta = sorted(after - before)
    assert delta == sorted([
        ("Application/window", "presentation"), ("Graphics/renderer", "presentation"),
        ("presentation", "Drawing/geometry"), ("presentation", "Textures"),
        ("presentation", "Transforms/camera"), ("presentation", "viewport"),
    ])
    return {"new_edges": delta, "existing_cycles": baseline["subsystems"]}


def experiment_records():
    capture = json.loads(read(BASE / "native/pixel-verification.json"))
    assert capture["captures"] == 13 and capture["scripted_camera_confirmed"]
    assert capture["identical_overlay_pixels_per_comparison"] == 2304
    timings = list(csv.DictReader(read(BASE / "performance/summary.csv").splitlines()))
    assert len(timings) == 28 and len(list((BASE / "performance").glob("*.csv"))) == 13
    for file in (BASE / "performance").glob("*.log"):
        assert read(file).splitlines()[-1] == "exit=0"
    original = json.loads(read(APPROVED / "manifest.json"))["members_sha256"]
    for name in ("native", "performance"):
        root = BASE / name
        manifest = root / "manifest.json"
        assert sha(manifest) == original[manifest.as_posix()]
        for file, digest in json.loads(read(manifest))["members"].items():
            assert sha(root / file) == digest, (name, file)
    native = CORRECTION / "native"
    corrected = json.loads(read(native / "pixel-verification.json"))
    assert corrected["captures"] == 3
    assert [r["size"] for r in corrected["results"]] == [[656, 603], [328, 301], [1312, 1201]]
    dump(native / "manifest.json", {
        "description": "Corrected fit captures and published pixel-center coverage",
        "baseline_revision": HEAD,
        "members": {p.name: sha(p) for p in sorted(native.iterdir()) if p.name != "manifest.json"},
        "source_sha256": {p: sha(Path(p)) for p in sorted(TRACKED | ADDED) if p.endswith((".rs", ".py"))},
        "binary_hashes": read(CORRECTION / "binaries.txt"),
    })
    return timings


def review(verification, timing):
    tests = verification["tests"]
    counts = [(name, tests[name]["passed"], tests[name]["ignored"]) for name in tests]
    lines = "\n".join(f"| {name} | {passed} | {ignored} |" for name, passed, ignored in counts)
    rows = "\n".join(f"| {r['count']} | {r['path']} | {r['stage']} | {float(r['mean_ms']):.4f} | "
                     f"{float(r['minimum_run_mean_ms']):.4f}–{float(r['maximum_run_mean_ms']):.4f} | "
                     f"{float(r['highest_run_p95_ms']):.4f} |" for r in timing)
    changes = "\n".join(f"- {kind} `{path}`" for kind, paths in (("Modified", TRACKED), ("Added", ADDED))
                        for path in sorted(paths))
    return f"""# 011C.1 native viewport external review

## Baseline and scope

Started and finished at `{HEAD}`, branch main, one commit ahead of the recorded origin/main. 011B was committed, and the tree and index were clean at entry. The final index is empty and the modified paths are listed below. The previous review is preserved locally. The assignment implements configured native presentation and a demo. Input integration remains assigned to 011C.2.

## Implementation

The opt-in API accepts a single camera and a visibility policy. A world layer and a full-client logical overlay share the production texture registry, geometry streams and vertex buffers. The CPU generates ordered batches, with a boundary between layer projections. One native render pass clears the surface, draws world batches through the prepared viewport and scissor, then draws the overlay with full-client state. Both sprite and shape vertices use the same captured world camera. The explicit layer wrapper exposes object transforms and shapes/sprites, with camera selection on the frame. The original run APIs still use one legacy stream with per-command cameras. All four existing entry points retain their signatures.

The application owns one last-presented snapshot along with a separate metrics generation. The renderer prepares from current observations during acquisition and recovery. F32 narrowing must preserve the mapped pixel-center coverage and stay within the documented subpixel tolerance. A changed observation invalidates the old snapshot. A failed/skip attempt publishes no ID. A successful application-side present advances the frame ID even if metrics stay the same. The snapshot identifies the camera and mapping used, with no claim about exact scanout. Record association, retention and pointer handling are deferred to 011C.2.

## Validation and evidence

Formatting, locked offline checks, strict Clippy, workspace tests and doctests, focused engine-only tests and optimized sandbox/benchmark compilation passed.

| Test configuration | Passed | Ignored |
| --- | ---: | ---: |
{lines}

The eight presentation tests cover prepared versus presented state, failed or skipped attempts in the state model, unchanged metrics with changing camera, invalidation and stale publication during resize recovery, invalid/no-coverage preparation, f32 edge rejection and world/overlay batching and projection. Existing viewport, camera, drawing and sprite ownership tests ran as part of the workspace and engine checks. Benchmark parser coverage exercises the opt-in restriction to the shared sprite workload. Native loss or acquisition failures were not forced. Pure checks cover synthetic scale invalidation; both physical monitors available here were at 96 DPI.

### External review correction

The original Rust path rejected 656 × 603, 328 × 301 and 1312 × 1201 in the reproduction log. For 656 × 603 the computed top edge was 55.50000000000003, so the pure mapping's pixel rule began at row 56 while the narrowed viewport began at row 55. Fit now fills the limiting axis exactly and computes the other as a product followed by a division, with the scale-product fallback for overflowing intermediates. The scalar 800 × 600 reference produces an exact fitted height of 492 in this case. The same continuous mapping supplies the scissor and picking. All native precision checks remain active.

All 1,532,601 client sizes in the 300–2000 by 300–1200 sweep prepared successfully with coverage matching an independent integer oracle. The sweep uses four DPI scales. Separate tests cover near and exact half-pixel positions, deliberately nonintegral references on both sides of a half-pixel edge, and the existing rejection of excessive native narrowing. At all three reported sizes the corrected release sandbox published a frame and showed the expected first and last covered pixels, neighboring bar pixels, and independent overlay. The original Rust failure and corrected capture manifests are under `evidence/011c1/viewport-correction/`.

The Windows scripted demo yielded thirteen client captures. The 1281 × 720 fit view reported X bounds 160.5–1120.5, scissor columns 160–1119 and a gold line visibly clipped at those edges. The 601 × 801 capture confirmed the portrait bands and retained circle proportions. At unchanged 1281 × 720 metrics, fixed height exposed 1067.5 × 600 and the legacy policy exposed 1281 × 720. The camera then used position (475,275), rotation 0.31 radians and zoom 1.35 in the scripted sequence. All five compared overlay blocks matched their reference 2,304 pixels exactly. The texture and subsequent alpha layer had the expected colors. The snapshot log records changed frame IDs with unchanged metrics across the policy and camera transitions. Maximize, restore, minimize and restore, a 2 × 2 drawable client, and movement to the second monitor were observed. Native images are Windows-composited client captures, not GPU readbacks. The owner may exercise the interactive keyboard controls and mixed-DPI transitions independently.

Earlier capture attempts were compromised by desktop occlusion and foreground-focus restrictions. Those logs are preserved and their invalid images are excluded. The successful repeat raises only the demo and drives a deterministic scripted sequence. Initial lint/test attempts exposed a benchmark test initializer and a simplifiable Option branch. The final workspace checks pass with those corrected.

## Measured production performance

Windows x86-64, RTX 5070, NVIDIA driver 32.0.16.1074, Vulkan and Fifo. Twelve release runs before the fit correction compared identical shared-texture workloads with a full-client 1280 × 720 physical/logical client at scale 1. The configured camera was centered with unit zoom and the overlay was empty. The seed was 12345. Three repetitions per load and path, 1 s warm-up, 3 s measurement. Every run had 180 successful application-side presentations and 180 draws and binds. At 100 and 10,000 sprites the two paths used 600 / 60,000 vertices and 19,200 / 1,920,000 vertex bytes per frame respectively. Each loaded one immutable texture. The first series showed extra configured geometry work when the identity projection transformed four corners. The final configured identity path projects two corners at f64 precision and uses the same six-vertex expansion. The fit correction changes a few operations in per-view preparation. The full-client benchmark rectangle and the per-vertex projection, upload and encode paths stay the same. The reviewed series was retained with its original source and binary manifest.

| Sprites | Path | CPU stage | Mean ms | Run mean range ms | Highest run p95 ms |
| ---: | --- | --- | ---: | ---: | ---: |
{rows}

CPU stage timings include submission-side work and can include waiting. They provide no direct GPU execution or uncapped FPS measurement. Geometry, encode and redraw variation is reported separately. Native overlay pixels and sprite order were checked in the demo outside the timed workload.

## Architecture and protected paths

The advisory checker reported zero errors and the same two reviewed cycles. Application and renderer now consume presentation state. Presentation consumes drawing commands, opaque texture handles, viewport math and camera math. The pure viewport/transform modules have no dependency on the integration. Configured state contains values and command storage, while pipelines, textures, buffers and surfaces remain renderer-owned. The 299 locked dependency and licensing records match. Prior H001 verification and historical seals, including 011A and corrected 011B archives, passed. Production Cargo manifests, lockfile, shaders, input implementation, timing implementation, ECS, physics, audio and vendored dependencies are outside the diff.

## Exact changed-file inventory

{changes}
- Ignored `REVIEW.md` and `evidence/011c1/`.

## Reproduction and owner checks

Run the sandbox demo and use the controls in the API document below. On a mixed-DPI desktop, move the demo between different-scale displays and inspect the generation, fit boundary and overlay offset before and after the transition. Use the experiment README for capture and benchmark commands. Raw captures, diagnostics and result tables are under `evidence/011c1/`. The bundle includes nested capture and timing manifests, validation logs and complete changed source.
"""


def assemble():
    verification = protected()
    verification.update(tests=logs(), advisory=graph(),
                        correction={"ordinary_sizes_passed": 1532601, "native_sizes_verified": 3,
                                    "performance": "original signed-off measurements retained"})
    timing = experiment_records()
    dump(BASE / "validation.json", verification)
    sections = [review(verification, timing), read(Path("docs/NATIVE_VIEWPORT_PRESENTATION.md")),
                read(HERE / "README.md"), "## Complete changed Rust and verification source"]
    for name in sorted(TRACKED | ADDED):
        path = Path(name)
        lang = {".rs": "rust", ".py": "python"}.get(path.suffix)
        if lang:
            sections.append(f"### `{name}`\n\n````{lang}\n{read(path).rstrip()}\n````")
    final = "\n\n".join(sections).rstrip() + "\n"
    Path("REVIEW.md").write_text(final, encoding="utf-8")
    (BASE / "final-review.md").write_text(final, encoding="utf-8")
    manifest = BASE / "manifest.json"
    omitted = {"previous-review.md", "final-review.md", ZIP.name, ZIP.name + ".sha256", "metadata-full.json"}
    paths = {Path("REVIEW.md"), *map(Path, TRACKED | ADDED)}
    paths.update(p for p in BASE.rglob("*") if p.is_file() and p != manifest and p.name not in omitted
                 and not p.is_relative_to(APPROVED))
    assert BASE / "native/manifest.json" in paths and BASE / "performance/manifest.json" in paths
    assert CORRECTION / "native/manifest.json" in paths
    dump(manifest, {"revision": HEAD, "members_sha256": {p.as_posix(): sha(p) for p in sorted(paths)}})
    paths.add(manifest)
    with ZipFile(ZIP, "w", ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(paths):
            archive.write(path, path.as_posix())
    with ZipFile(ZIP) as archive:
        assert archive.testzip() is None
        assert set(archive.namelist()) == {p.as_posix() for p in paths}
        assert all(archive.read(p.as_posix()) == p.read_bytes() for p in paths)
    ZIP.with_suffix(".zip.sha256").write_text(f"{sha(ZIP)}  {ZIP.name}\n", encoding="utf-8")
    print(f"Verified scope, historical seals and {len(paths)} ZIP members.")


if __name__ == "__main__":
    assemble()
