"""Verify 011F.4 scope and results and create the single review ZIP."""

import csv
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import winreg
from zipfile import ZIP_DEFLATED, ZipFile

from run import BASE, PRODUCTION, ROOT, WORK, cargo_env, save
from validate import CHECKS

SOURCE = Path("investigations/011f4")
DOCS = [Path(name) for name in ("docs/DECISIONS.md", "docs/PHYSICS_SIMULATION.md")]


def read(path):
    return json.loads(path.read_bytes())


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git(*args):
    return subprocess.check_output(["git", "-c", "core.safecrlf=false", *map(str, args)])


def scope(sources):
    assert git("rev-parse", "HEAD").decode().strip() == BASE
    assert not git("diff", "--cached", "--name-only")
    paths = {p.as_posix() for p in [*PRODUCTION[:-1], *DOCS]}
    assert set(git("diff", "HEAD", "--name-only").decode().splitlines()) == paths
    added = {*sources, PRODUCTION[-1]}
    assert set(git("ls-files", "--others", "--exclude-standard").decode().splitlines()) == {p.as_posix() for p in added}
    git("diff", "--check")
    for p in added:
        text = p.read_text(encoding="utf-8")
        assert text.endswith("\n") and all(line == line.rstrip() for line in text.splitlines()), p
        if p.suffix == ".py":
            compile(text, p.as_posix(), "exec")
    protected = ["investigations/011f1", "investigations/011f3", "sandbox", "third_party", "Cargo.toml", "Cargo.lock",
                 "docs/DEPENDENCY_INVENTORY.csv", "docs/DEPENDENCY_LICENSING.md", ".gitignore"]
    assert not git("diff", "HEAD", "--", *protected)

    for name in ["external-review.zip", "report.md", "trial/matrix-verification.json", "supplement/checks.json"]:
        previous = ROOT.parent / "011f3"
        path = previous / name
        expected = (read(previous / "archive-verification.json")["sha256"] if path.suffix == ".zip"
                    else read(previous / "archive-manifest.json")["members_sha256"][path.as_posix()])
        assert digest(path) == expected, path
    save(ROOT / "scope.json", {"base": BASE, "index_clean": True, "modified": sorted(paths),
         "added": sorted(p.as_posix() for p in added), "protected": protected})


def patch():
    tracked = git("diff", "--binary", "HEAD", "--", *PRODUCTION[:-1], *DOCS)
    result = subprocess.run(["git", "-c", "core.safecrlf=false", "diff", "--no-index", "--binary", "--", "/dev/null",
                             PRODUCTION[-1].as_posix()], capture_output=True)
    assert result.returncode == 1 and result.stdout.startswith(b"diff --git")
    path = ROOT / "production.patch"
    path.write_bytes(tracked + result.stdout)
    git("apply", "--reverse", "--check", path)


def dependencies():
    approved = read(ROOT.parent / "011f/final-dependencies.json")
    inventory = Path("docs/DEPENDENCY_INVENTORY.csv")
    assert digest(inventory) == approved["inventory_sha256"]
    assert digest(Path("Cargo.lock")) == approved["lock_sha256"]
    with inventory.open(encoding="utf-8", newline="") as stream:
        assert len(list(csv.DictReader(stream))) == approved["records"] == 305
    cargo_env()
    result = json.loads(subprocess.check_output(approved["command"]))
    baseline = read(ROOT.parent / "011d2a2/licensing/metadata-full.json")
    sandbox = next(p for p in result["packages"] if p["name"] == "gamorama5000-sandbox")
    assert sandbox["features"].pop("text") == ["gamorama5000-engine/text"]
    node = next(n for n in result["resolve"]["nodes"] if n["id"] == sandbox["id"])
    node["features"].remove("text")
    assert result["packages"] == baseline["packages"] and result["resolve"] == baseline["resolve"]
    save(ROOT / "dependencies.json", {k: approved[k] for k in
         ("command", "inventory_sha256", "lock_sha256", "records", "known_first_party_forwarder")} |
         {"resolved_metadata_matches_approved_graph": True})


def results():
    matrix = read(ROOT / "validation.json")
    assert set(matrix) == set(CHECKS)
    for name, row in matrix.items():
        assert row["command"] == CHECKS[name]
        assert row["matches_known_diagnostics"] if name == "text-clippy" else row["exit"] == 0
    lifecycle = (ROOT / "checks/lifecycle.log").read_text(encoding="utf-8")
    assert "cull at tick 123, committed 7200" in lifecycle and "cull at tick 588, committed 28800" in lifecycle
    assert [matrix[k]["passed"] for k in ("focused", "physics", "runtime", "lifecycle")] == [9, 67, 17, 7]
    replay = read(ROOT / "replays-final/verification.json")
    for run in replay.values():
        assert [run[k] for k in ("primary_cases_exact", "supplement_cases_exact", "circle_cases_exact_vs_original")] == [50, 9, 8]
    general = read(ROOT / "analysis/physical.json")
    cases = general["production"]["general"]
    assert len(cases) == 11 and all(not case["failure"] for case in cases.values())
    marginal = [p for p in cases["marginal_pulse-30-0.65-30"]["pulse"] if p["suppression_count"] > 0]
    assert marginal[0]["tick"] == 31
    performance = read(ROOT / "analysis/performance.json")
    assert all(m["samples"] == 2880 for group in performance["aggregate"].values() for m in group.values())
    layout = read(ROOT / "performance-final/layout.json")
    assert layout["baseline"] == layout["production"] == {"cache_entry": 136, "group": 200, "row": 112}
    control = read(ROOT / "analysis/matching-control.json")
    assert len(control) == 4

    normal = read(ROOT / "native-065-final/summary.json")
    high = read(ROOT / "native-lifecycle-final/summary.json")
    assert normal["last_above_cutoff_tick"] == 221
    assert normal["snapshot_pairs_verified"] > 60 and normal["same_admission_draw_pairs_held"] > 60
    assert high["natural_escape"]["tick"] == 123 and high["beyond_original_failure"]["tick"] >= 4400
    assert high["observed_focus_losses"] >= 1 and high["frozen_presents"] >= 60
    assert high["reset"]["tick"] == high["reset"]["admitted_ns"] == 0 and high["resumed"]["tick"] >= 12
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as cpu:
        name, _ = winreg.QueryValueEx(cpu, "ProcessorNameString")
    save(ROOT / "verification.json", {"protected_scope_and_reverse_patch_checked": True, "release_parity_verified": True,
         "native_checks_verified": True, "workspace_matrix_verified": True, "cpu": name, "os": platform.platform(),
         "logical_processors": os.cpu_count(), "native_production_sha256": digest(WORK / "interpolation-final.exe"),
         "native_diagnostic_sha256": digest(WORK / "native-final.exe")})


def main():
    output = ROOT / "external-review.zip"
    assert not output.exists()
    sources = {p for p in SOURCE.iterdir() if p.is_file()}
    scope(sources)
    patch()
    dependencies()
    results()
    evidence = {ROOT / name for name in ("report.md", "preflight.json", "dependencies.json", "scope.json",
                "verification.json", "native-build-final.log", "previous-review.md", "production.patch", "validation.json")}
    for folder in ("checks", "replays-final", "analysis", "performance-release", "performance-final", "matching-final",
                   "native-065-final", "native-build-final-details", "native-lifecycle-final"):
        evidence.update(p for p in (ROOT / folder).rglob("*") if p.is_file())
    assert all(p.suffix in {".log", ".txt", ".json", ".md", ".patch", ".psv", ".csv", ".png"} for p in evidence)
    support = {Path(name) for name in (
        "REVIEW.md", "evidence/011f3/report.md", "evidence/011f2/report.md", "evidence/011f3/preflight.txt",
        "evidence/011f3/trial/matrix-verification.json", "evidence/011f3/supplement/A-trace/supplement.psv",
        "evidence/011f3/supplement/B-trace/supplement.psv", "evidence/011f3/trial/B-trace/finite-30-0.65-240.psv",
        "evidence/011f3/analysis/performance.json", "evidence/011f3/archive-verification.json",
        "investigations/011f3/fixtures.rs", "investigations/011f3/matrix.rs", "investigations/011f3/restitution.rs",
        "investigations/011f1/native.py", "experiments/native-viewport/capture.py",
        "experiments/native-interpolation/validate.py", "experiments/native-interpolation/validate_lifecycle.py")}
    manifest = ROOT / "archive-manifest.json"
    files = evidence | support | sources | set(PRODUCTION) | set(DOCS)
    sums = {p.as_posix(): digest(p) for p in sorted(files)}
    save(manifest, {"base_revision": BASE, "members_sha256": sums})
    names = sorted(set(sums) | {manifest.as_posix()})
    with ZipFile(output, "x", ZIP_DEFLATED, compresslevel=6) as bundle:
        for name in names:
            bundle.write(name, name)
    with ZipFile(output) as bundle:
        assert bundle.testzip() is None and sorted(bundle.namelist()) == names
        assert bundle.read(manifest.as_posix()) == manifest.read_bytes()
        for name, sha in sums.items():
            with bundle.open(name) as stream:
                assert hashlib.file_digest(stream, "sha256").hexdigest() == sha == digest(Path(name)), name
    sha = digest(output)
    output.with_suffix(".zip.sha256").write_text(f"{sha}  {output.as_posix()}\n", encoding="ascii")
    record = dict(path=output.as_posix(), bytes=output.stat().st_size, members=len(names), sha256=sha,
                  archive_crc_passed=True, all_member_hashes_match=True, originals_preserved=True,
                  relative_paths_verified=True)
    save(ROOT / "archive-verification.json", record)
    print(json.dumps(record, indent=2), flush=True)


if __name__ == "__main__":
    main()
