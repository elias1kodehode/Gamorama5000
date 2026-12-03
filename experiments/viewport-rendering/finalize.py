"""Verify 011A evidence and assemble a local external-review archive."""
import csv
import hashlib
import json
from pathlib import Path
import posixpath
import re
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

BASE = Path("evidence/011a")
EXPERIMENT = Path("experiments/viewport-rendering")
ARCHIVE = BASE / "external-review.zip"
REVISION = "7c73295d77ef83c84d21355ee5aebcaecdd699ae"
DOCS = [Path("docs/VIEWPORT_RENDERING_ARCHITECTURE.md"),
        Path("docs/VIEWPORT_RENDERING_IMPLEMENTATION_PLAN.md")]
HISTORICAL = [
    "evidence/h004/historical.sha256",
    "evidence/010b2/production/release-artifacts.sha256",
    "evidence/010b3/final.sha256",
    "evidence/010c/final.sha256",
    "evidence/010c1/stage-a.sha256",
    "evidence/010c1/stage-b/final.sha256",
]


def git(*args):
    return subprocess.check_output(["git", *args]).decode().strip()


def read(path):
    data = path.read_bytes()
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    return data.decode(encoding).replace("\r\n", "\n")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check_history():
    result = {}
    for name in HISTORICAL:
        rows = read(Path(name)).splitlines()
        for row in rows:
            checksum, path = row.split("  ", 1)
            assert digest(Path(path)) == checksum, path
        result[name] = len(rows)
    prior_archives = {
        Path("evidence/h004.zip"): "748a41c75eedf8cec779304ec87a26e0b70d9677805b2b7b5b44035892609276"
    }
    for assignment in ("h005", "h006"):
        archive = Path(f"evidence/{assignment}/external-review.zip")
        prior_archives[archive] = read(archive.with_suffix(".zip.sha256")).split()[0]
    for archive, expected in prior_archives.items():
        assert digest(archive) == expected, archive
        with ZipFile(archive) as zipped:
            assert zipped.testzip() is None, archive
            result[archive.as_posix()] = len(zipped.infolist())
    h001 = read(BASE / "h001.log")
    assert "16,875 files and 3,864 directories; 459,296,312 bytes" in h001
    assert read(BASE / "dependencies/DEPENDENCY_INVENTORY.csv") == read(Path("docs/DEPENDENCY_INVENTORY.csv"))
    return result


def verify():
    assert git("rev-parse", "HEAD") == REVISION
    assert not git("diff", "--name-only", "HEAD")
    assert not git("diff", "--name-only", "--cached")
    git("diff", "--check")
    names = git("ls-files", "--others", "--exclude-standard").splitlines()
    allowed = {*DOCS, *[p for p in EXPERIMENT.rglob("*") if p.suffix in {".rs", ".md", ".wgsl", ".py"}]}
    assert set(map(Path, names)) == allowed
    for name in names:
        raw = read(Path(name))
        assert raw.endswith("\n") and all(line == line.rstrip() for line in raw.splitlines()), name
    git("check-ignore", "REVIEW.md", str(BASE / "preflight.txt"))
    mapping = json.loads(read(BASE / "mapping/run-01/manifest.json"))
    assert all(digest(Path(name)) == checksum for name, checksum in mapping["files"].items())
    assert all(run["exit"] == 0 for run in mapping["commands"])
    assert mapping["matrix"]["cases"] == 7840 and mapping["matrix"]["failed"] == 0
    assert mapping["unit_tests"] == {"passed": 12, "failed": 0, "ignored": 0}
    replay = {r["operation"]: r["stdout_sha256"] for r in mapping["commands"]}
    assert replay["matrix"] == replay["matrix-replay"] == digest(BASE / "mapping/run-01/matrix.csv")
    interpolation = json.loads(read(BASE / "interpolation/experiment.json"))
    assert interpolation["harness_sha256"] == digest(EXPERIMENT / "interpolation/main.rs")
    assert interpolation["scheduler_sha256"] == digest(Path("crates/engine/src/physics/runtime/schedule.rs"))
    assert interpolation["matching_run_sha256"] == digest(BASE / "interpolation/frames.csv")
    assert interpolation["test_counts"] == {"passed": 7, "failed": 0, "ignored": 0}
    assert all(r["exit"] == 0 for r in interpolation["commands"])
    assert "10 passed; 0 failed" in read(BASE / "interpolation/runtime-tests.txt")
    for count in (100, 10_000):
        for repeat in (1, 2, 3):
            path = BASE / f"production-shared-{count}-{repeat}.csv"
            metrics = {r["metric"]: r["value"] for r in csv.DictReader(read(path).splitlines())}
            assert all(metrics[key] == value for key, value in {
                "base_git_revision": REVISION, "controlled_comparison_valid": "true",
                "presentations": "180", "draw_calls": "180", "texture_bind_calls": "180",
                "physical_viewport": "1280x720", "scale_factor": "1", "present_mode": "Fifo",
                "seed": "12345", "count": str(count), "requested_warmup": "1",
                "requested_measurement": "3",
            }.items()), path
    timing = list(csv.DictReader(read(BASE / "native/timing/frames.csv").splitlines()))
    assert len(timing) == 24 * 72 and sum(r["measured"] == "True" for r in timing) == 24 * 60
    assert all(r["presented"] == "true" and r["failures"] == "0" and r["skipped"] == "false" for r in timing)
    pixels = json.loads(read(BASE / "native/captures/pixel-verification.json"))
    assert len(pixels) == 18 and sum(r.get("overlay_pixels_checked", 0) for r in pixels.values()) == 19440
    primary = list((BASE / "native/timing").glob("*.log"))
    surface = [[line for line in read(path).splitlines() if line.startswith("surface,")] for path in primary]
    assert len(surface) == 24 and all(line == surface[0] for line in surface)
    assert surface[0][0].startswith("surface,960x640,dpi=1,present=Fifo")
    for log in ("prototype-clippy.log", "final-build.log"):
        assert "Finished" in read(BASE / "native" / log)
    copied = json.loads(read(BASE / "native/copy-manifest.json"))
    measured = json.loads(read(BASE / "native/measured-copy-manifest.json"))
    assert copied["revision"] == measured["revision"] == REVISION
    locked = subprocess.check_output(["git", "show", f"{REVISION}:Cargo.lock"])
    archived_lock = Path("target/011a-native-src/Cargo.lock")
    assert copied["changes"]["Cargo.lock"] == measured["changes"]["Cargo.lock"] == digest(archived_lock)
    assert archived_lock.read_bytes().replace(b"\r\n", b"\n") == locked.replace(b"\r\n", b"\n")
    assert Path("Cargo.lock").read_bytes().replace(b"\r\n", b"\n") == locked.replace(b"\r\n", b"\n")
    assert measured["changes"]["crates/engine/src/rendering/presentation.rs"] == digest(
        BASE / "native/measured-presentation.rs")
    return names, {
        "baseline_and_final_head": REVISION, "branch": git("branch", "--show-current"),
        "tracked_diff": [], "index_diff": [], "new_paths": names, "diff_check": "passed",
        "h001": "16875 files; 3864 directories; 459296312 bytes", "historical_seals": check_history(),
        "dependency_inventory": "299 locked identities, regenerated inventory matches",
        "mapping": {"unit_tests": 12, "deterministic_cases": 7840, "bitwise_replay": True},
        "interpolation": {"unit_tests": 7, "focused_production_tests": 10,
                          "repeatable_samples": 1048},
        "production_benchmark": {"runs": 6, "presented_per_run": 180},
        "native": {"benchmark_runs": 24, "measured_frames": 1440, "verified_captures": 15,
                   "strict_clippy": "passed", "release_build": "passed",
                   "gpu_execution_timings": "not measured", "physical_dpi_scales_observed": [1]},
    }


def appendix(path):
    source = read(path).rstrip()
    language = {".rs": "rust", ".wgsl": "wgsl", ".py": "python"}[path.suffix]
    return f"### `{path.as_posix()}`\n\n```{language}\n{source}\n```\n"


def assemble():
    names, validation = verify()
    checks = BASE / "validation.json"
    checks.write_text(json.dumps(validation, indent=2) + "\n", encoding="utf-8")
    review = read(EXPERIMENT / "HANDOFF.md").rstrip()
    review += "\n\n## Exact changed-file inventory\n\n"
    review += "\n".join(f"- `{name}`" for name in names)
    review += "\n- `REVIEW.md` and ignored evidence under `evidence/011a/`.\n"
    for title, path in (("Architecture report", DOCS[0]), ("Implementation roadmap", DOCS[1]),
                        ("Production source trace", EXPERIMENT / "PRODUCTION_PIPELINE.md"),
                        ("Source inventory", EXPERIMENT / "REFERENCES.md"),
                        ("Experimental methods and results", EXPERIMENT / "RESULTS.md"),
                        ("Scheduler experiment", EXPERIMENT / "interpolation/README.md")):
        content = read(path).rstrip()
        # Embed each document while retaining the root-relative meaning of its links.
        content = re.sub(r"(\]\()(\.\.?/[^)]+)(\))",
                         lambda m: m[1] + posixpath.normpath(path.parent.as_posix() + "/" + m[2]) + m[3],
                         content)
        review += f"\n\n## {title}\n\n{content}\n"
    review += "\n## Complete experimental source\n\n"
    for path in (*sorted(EXPERIMENT.rglob("*.rs")), *sorted(EXPERIMENT.rglob("*.wgsl")),
                 *sorted(EXPERIMENT.rglob("*.py")), BASE / "native/measured-presentation.rs"):
        review += appendix(path) + "\n"
    Path("REVIEW.md").write_text(review, encoding="utf-8")
    final = BASE / "final-review.md"
    final.write_text(review, encoding="utf-8")
    evidence = [p for p in BASE.rglob("*") if p.is_file() and p.name not in {
        "previous-review.md", "final-review.md", "manifest.json", ARCHIVE.name, ARCHIVE.name + ".sha256"}]
    bundle = sorted({Path("REVIEW.md"), *map(Path, names), *[
        p for p in evidence if p.suffix != ".ppm" and p.name != "capture-nearest.log"]})
    manifest = BASE / "manifest.json"
    manifest.write_text(json.dumps({
        "revision": REVISION,
        "bundle_members_sha256": {p.as_posix(): digest(p) for p in bundle},
        "locally_retained": {p.as_posix(): digest(p) for p in evidence if p not in bundle}
    }, indent=2) + "\n", encoding="utf-8")
    with ZipFile(ARCHIVE, "w", ZIP_DEFLATED, compresslevel=9) as zipped:
        for path in sorted([*bundle, manifest]):
            zipped.write(path, path.as_posix())
    with ZipFile(ARCHIVE) as zipped:
        assert zipped.testzip() is None
        assert set(zipped.namelist()) == {p.as_posix() for p in [*bundle, manifest]}
        assert all(zipped.read(p.as_posix()) == p.read_bytes() for p in [*bundle, manifest])
    ARCHIVE.with_suffix(".zip.sha256").write_text(digest(ARCHIVE) + "  " + ARCHIVE.name + "\n",
                                                  encoding="utf-8")
    print(f"Verified {len(names)} research paths and {len(bundle) + 1} archived files.")


if __name__ == "__main__":
    assemble()
