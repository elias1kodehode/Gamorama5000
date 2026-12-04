"""Verify the diagnostic record and create one external-review ZIP."""

import gzip
import hashlib
import itertools
import json
from pathlib import Path
import re
import shutil
import subprocess
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile

from run import CURRENT, PREVIOUS, sha

ROOT = Path("evidence/011f1")
SOURCE = Path("investigations/011f1")


def git(*args):
    return subprocess.check_output(["git", "-c", "core.safecrlf=false", *args])


def save(path, record):
    path.write_text(json.dumps(record, sort_keys=True, indent=2) + "\n", encoding="utf-8")


def verify_scope():
    assert git("rev-parse", "HEAD").decode().strip() == CURRENT
    assert git("rev-parse", "HEAD^").decode().strip() == PREVIOUS
    assert not git("diff", "--cached", "--name-only")
    assert not git("diff", "HEAD", "--name-only")
    git("diff", "--check")
    changed = set(git("ls-files", "--others", "--exclude-standard").decode().splitlines())
    assert changed and all(path.startswith(SOURCE.as_posix() + "/") for path in changed), changed
    for path in map(Path, changed):
        text = path.read_text(encoding="utf-8")
        assert text.endswith("\n") and all(line == line.rstrip() for line in text.splitlines()), path
        if path.suffix == ".py":
            compile(text, str(path), "exec")
    assert sha(Path("Cargo.lock")) == "cd9c0152b7c5a26900d1fa348ba55a4f40b60f7130a1ea2f3908377fe79530b7"
    assert sha(Path("docs/DEPENDENCY_INVENTORY.csv")) == "1dd34b2850bfca06088b490a65622845be84f3d95405abdcfa720b0db8b67ccf"
    provenance = json.loads((ROOT / "provenance.json").read_bytes())
    previous = Path("evidence/011f/final-review.zip")
    assert sha(previous) == provenance["archive_011f_sha256"]
    manifest_path = "evidence/011f/final-manifest.json"
    with ZipFile(previous) as bundle:
        manifest = json.loads(bundle.read(manifest_path))["members_sha256"]
        assert bundle.testzip() is None and sorted(bundle.namelist()) == sorted(set(manifest) | {manifest_path})
        for member, expected in manifest.items():
            assert hashlib.sha256(bundle.read(member)).hexdigest() == expected
        names = git("diff", "--name-only", PREVIOUS, CURRENT).decode().splitlines()
        assert names == provenance["normalized_sources_equal_to_011f_archive"]
        for name in names:
            assert bundle.read(name).replace(b"\r\n", b"\n") == git("show", f"{CURRENT}:{name}")
    for path in provenance["unchanged_physics_paths"]:
        assert not git("diff", "--name-only", PREVIOUS, CURRENT, "--", path)
    save(ROOT / "scope-verification.json", {
        "head": CURRENT, "index_clean": True, "tracked_worktree_clean": True,
        "tracked_production_changes": [], "new_diagnostic_sources": sorted(changed),
        "lock_sha256": sha(Path("Cargo.lock")), "inventory_sha256": sha(Path("docs/DEPENDENCY_INVENTORY.csv")),
        "historical_011f_archive_and_member_hashes_verified": True,
    })
    return {Path(path) for path in changed}


def verify_results():
    main = ROOT / "headless"
    long = ROOT / "headless-long"
    raw_count = raw_bytes = 0
    for folder in (main, long):
        ledger = json.loads((folder / "runs.json").read_bytes())
        assert ledger["base_revisions"] == {"current": CURRENT, "previous": PREVIOUS}
        assert all(sha(Path(f"target/011f1/matrix-{name}.exe")) == digest
                   for name, digest in ledger["binaries_sha256"].items())
        for case in ledger["cases"]:
            log = (folder / case["log"]).read_text(encoding="utf-8")
            assert f"digest={case['digest']}" in log and log.endswith("exit=0\n")
            if trace := case.get("trace"):
                read = 0
                with gzip.open(folder / trace, "rb") as stream:
                    while block := stream.read(1024 * 1024):
                        read += len(block)
                assert read == case["raw_bytes"]
                raw_count += 1
                raw_bytes += read
        group = [c for c in ledger["cases"] if c["fixture"] not in ("cold", "failure-control")]
        for _, copies in itertools.groupby(sorted(group, key=lambda c: (c["hz"], c["restitution"])),
                                            key=lambda c: (c["hz"], c["restitution"])):
            matches = list(copies)
            assert len(matches) == 4 and len({c["digest"] for c in matches}) == 1
    assert raw_count == 20
    analysis = json.loads((ROOT / "analysis/diagnostic-summary.json").read_bytes())
    control = next(row for row in analysis if row["case"]["trace"] == "current-30hz-e0.9-native60.csv.gz")
    assert control["admissions"]["committed_ticks"] == 4357 and control["admissions"]["failed"] == 2843
    assert control["first_rollback"]["tick"] == 4358
    assert control["first_rollback"]["typed_error"] == 'SimulationNumerical("pose outside the admitted domain")'
    value = float(re.search(r"position: \[[^,]+, ([^\]]+)", control["first_bad_pose"]["pose"])[1])
    assert value < -100_000
    headless_log = (main / control["case"]["log"]).read_text(encoding="utf-8")
    assert "same_tick=2843 rollback_equal=2843 history_collapsed=2843 recovered=false" in headless_log
    assert "committed=4357 discarded=0 begins=341" in headless_log
    reference_state = headless_log.split("first_failed_state ", 1)[1].split("; ", 1)[0]
    assert len(analysis) == raw_count
    assert len((ROOT / "analysis/energy-windows.csv").read_text(encoding="utf-8").splitlines()) == 207
    for k, minimum_losses in [("native/foreground", 0), ("native-focus/focus-change", 2)]:
        folder = ROOT / k
        summary = json.loads((folder / "summary.json").read_bytes())
        execution = json.loads((folder / "execution.json").read_bytes())
        assert execution["exit"] == 0
        assert summary["last_successful_tick"] == 4357 and summary["contact_begins"] == 341
        assert summary["renders_after_first_failure"] >= 840
        assert summary["distinct_failure_remainders"] == 9
        assert summary["focus_records_before_failure"].count("focus,false") == minimum_losses
        observed = [line for line in (folder / "native.log").read_text(encoding="utf-8").splitlines()
                    if line.startswith("failure,")]
        assert len(observed) == summary["failure_observations"]
        pose, velocity = reference_state.split(" Velocity2d ")
        for row in observed:
            fields = row.split("|")
            assert fields[0].split(",")[1:3] == ["4357", "341"]
            assert "Step" + "(" + control["first_rollback"]["typed_error"] + ")" == fields[1]
            assert f"pose: {pose}, velocity: Velocity2d {velocity}," in fields[2]
        assert (folder / "frozen.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    validation = json.loads((ROOT / "validation.json").read_bytes())
    assert all(item["exit"] == 0 for item in validation.values())
    save(ROOT / "evidence-verification.json", {
        "passed_build_and_regression_checks": sorted(validation),
        "matched_matrix_cases": 12, "matched_extended_cases": 1,
        "gzip_traces_sequentially_verified": raw_count, "decompressed_trace_bytes": raw_bytes,
        "native_passes": 2, "same_exact_rolled_back_body_as_headless": True,
        "native_diagnostic_binary_sha256": sha(Path("target/011f1/native-diagnostic.exe")),
    })


def main():
    source = verify_scope()
    verify_results()
    evidence = {ROOT / name for name in [
        "report.md", "preflight.txt", "provenance.json", "scope-verification.json",
        "validation.json", "evidence-verification.json", "production-format.log", "diagnostic-format.log",
        "production-physics-tests.log", "diff-check.log",
    ]}
    for folder in ["headless", "headless-long", "analysis", "native", "native-focus", "native-verified"]:
        evidence.update(path for path in (ROOT / folder).rglob("*") if path.is_file())
    assert all(path.suffix in {".gz", ".log", ".json", ".txt", ".md", ".csv", ".png"} for path in evidence)
    support = {Path(name) for name in [
        "REVIEW.md", "crates/engine/src/physics/simulation/mod.rs",
        "crates/engine/src/physics/simulation/constraints.rs", "crates/engine/src/physics/simulation/cache.rs",
        "crates/engine/src/physics/simulation/position.rs", "crates/engine/src/physics/types.rs",
        "crates/engine/src/physics/runtime/mod.rs", "crates/engine/src/physics/runtime/schedule.rs",
        "sandbox/src/interpolation_demo.rs", "sandbox/src/interpolation_demo/validation.rs",
        "experiments/native-viewport/capture.py",
    ]}
    nested = ROOT / "evidence-manifest.json"
    save(nested, {"members_sha256": {path.as_posix(): sha(path) for path in sorted(evidence)}})
    manifest = ROOT / "archive-manifest.json"
    files = source | support | evidence | {nested}
    sums = {path.as_posix(): sha(path) for path in sorted(files)}
    save(manifest, {"base_revision": CURRENT, "members_sha256": sums})
    files.add(manifest)
    archive_path = ROOT / "external-review.zip"
    with ZipFile(archive_path, "x", compression=ZIP_DEFLATED, compresslevel=6) as bundle:
        for path in sorted(files):
            compression = ZIP_STORED if path.suffix in {".png", ".gz"} else ZIP_DEFLATED
            bundle.write(path, path.as_posix(), compress_type=compression)
    with ZipFile(archive_path) as bundle:
        assert bundle.testzip() is None
        assert sorted(bundle.namelist()) == sorted(path.as_posix() for path in files)
        assert bundle.read(manifest.as_posix()) == manifest.read_bytes()
        for path, value in sums.items():
            with bundle.open(path) as stream:
                assert hashlib.file_digest(stream, "sha256").hexdigest() == value
        for path, value in json.loads(bundle.read(nested.as_posix()))["members_sha256"].items():
            assert sums[path] == value
    digest = sha(archive_path)
    archive_path.with_suffix(".zip.sha256").write_text(
        f"{digest}  {archive_path.as_posix()}\n", encoding="ascii")
    info = {"archive": archive_path.as_posix(), "size_bytes": archive_path.stat().st_size,
            "members": len(files), "sha256": digest, "integrity_and_all_manifest_hashes_verified": True}
    save(ROOT / "archive-verification.json", info)
    print(json.dumps(info))


if __name__ == "__main__":
    main()
