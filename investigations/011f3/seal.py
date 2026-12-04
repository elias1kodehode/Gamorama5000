"""Validate the 011F.3 experiments and seal the external-review archive."""

import csv
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

from run import BASE, digest_rows, run, write
from summarize import parse

ROOT = Path("evidence/011f3")
SOURCE = Path("investigations/011f3")
MODES = "ABCDE"
DIAGNOSTIC_BASE = "8e0881b955e1e41cca4792f4fb95846154354e0b"


def load(path):
    return json.loads(path.read_bytes())


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git(*args):
    return subprocess.check_output(["git", "-c", "core.safecrlf=false", *args])


def verify_members(path, manifest):
    with ZipFile(path) as bundle:
        contents = bundle.read(manifest.as_posix())
        if manifest.is_relative_to(ROOT):
            assert contents == manifest.read_bytes()
        sums = json.loads(contents)["members_sha256"]
        assert sorted(bundle.namelist()) == sorted(set(sums) | {manifest.as_posix()})
        assert bundle.testzip() is None
        for name, expected in sums.items():
            with bundle.open(name) as stream:
                assert hashlib.file_digest(stream, "sha256").hexdigest() == expected, name
    return sums


def validate_scope(sources):
    assert git("rev-parse", "HEAD").decode().strip() == BASE
    assert not git("diff", "--cached", "--name-only")
    assert not git("diff", "HEAD", "--name-only")
    assert not git("diff", DIAGNOSTIC_BASE, "HEAD", "--", "crates/engine/src/physics")
    assert set(git("ls-files", "--others", "--exclude-standard").decode().splitlines()) == {
        p.as_posix() for p in sources
    }
    git("diff", "--check")
    for path in sources:
        source = path.read_text(encoding="utf-8")
        assert source.endswith("\n") and all(line == line.rstrip() for line in source.splitlines()), path
        if path.suffix == ".py":
            compile(source, path.as_posix(), "exec")
    for p in sorted(sources):
        if p.suffix == ".rs":
            run(["rustfmt", "--edition", "2024", "--check", p.as_posix()],
                ROOT / "checks" / (p.stem + "-rustfmt.log"))
    run(["cargo", "fmt", "--all", "--", "--check"], ROOT / "checks/workspace-fmt.log")

    prior = []
    for folder, archive, manifest in [("011f", "final-review", "final-manifest.json"),
                                      ("011f1", "external-review", "archive-manifest.json"),
                                      ("011f2", "external-review", "archive-manifest.json")]:
        path = Path("evidence", folder, archive + ".zip")
        digest = sha(path)
        assert digest == path.with_suffix(".zip.sha256").read_text(encoding="utf-8-sig").split()[0]
        sums = verify_members(path, path.parent / manifest)
        prior.append({"path": path.as_posix(), "sha256": digest, "members": len(sums) + 1,
                      "integrity_and_member_hashes_verified": True})
    write(ROOT / "scope.json", {"base": BASE, "diagnostic_base": DIAGNOSTIC_BASE,
                                "tracked_tree_and_index_clean": True, "production_physics_matches_011f1": True,
                                "new_sources": sorted(p.as_posix() for p in sources), "prior_archives": prior})


def validate_dependencies():
    approved = load(Path("evidence/011f/final-dependencies.json"))
    inventory = Path("docs/DEPENDENCY_INVENTORY.csv")
    assert sha(inventory) == approved["inventory_sha256"]
    assert sha(Path("Cargo.lock")) == approved["lock_sha256"]
    with inventory.open(encoding="utf-8", newline="") as stream:
        assert len(list(csv.DictReader(stream))) == approved["records"] == 305
    cache = Path("target/011d2a2/cargo-home")
    extra = {"CARGO_HOME": str(cache.resolve())} if cache.is_dir() else {}
    result = json.loads(subprocess.check_output(approved["command"], env=os.environ | extra))
    baseline = load(Path("evidence/011d2a2/licensing/metadata-full.json"))
    sandbox = next(p for p in result["packages"] if p["name"] == "gamorama5000-sandbox")
    assert sandbox["features"].pop("text") == ["gamorama5000-engine/text"]
    node = next(n for n in result["resolve"]["nodes"] if n["id"] == sandbox["id"])
    node["features"].remove("text")
    assert result["packages"] == baseline["packages"] and result["resolve"] == baseline["resolve"]
    fields = ("inventory_sha256", "lock_sha256", "records", "command", "known_first_party_forwarder")
    write(ROOT / "dependencies.json", {key: approved[key] for key in fields} |
          {"resolved_metadata_matches_approved_graph": True})


def validate_results():
    baseline = load(ROOT / "phase-a-replay.json")
    assert len(baseline) == len({row["approved_log"] for row in baseline}) == 52
    for row in baseline:
        match = re.search(r"\bdigest=([0-9a-f]+)", Path(row["approved_log"]).read_text(encoding="utf-8"))
        assert row["exit"] == 0 and row["digest"] == match.group(1)
    main = load(ROOT / "trial/matrix-verification.json")
    analysis = load(ROOT / "analysis/verification.json")
    repeat = load(ROOT / "repeat/verification.json")
    supplement = load(ROOT / "supplement/checks.json")
    assert analysis["matrix_and_instrumentation_parity"] and analysis["analytic_circle_response_verified"]
    rows = []
    for mode in MODES:
        folder = ROOT / "trial" / f"{mode}-plain"
        trace = ROOT / "trial" / f"{mode}-trace"
        assert main[mode]["regression_exit"] == 0
        assert any("65 passed; 0 failed; 1 ignored" in line for line in main[mode]["regression_summary"])
        digests = digest_rows(folder / "matrix.psv")
        assert {key: list(value) for key, value in digests.items()} == main[mode]["plain"] == main[mode]["trace"]
        assert len(digests) == repeat[mode]["matched_scenario_digests"] == 50
        assert digests == digest_rows(trace / "matrix.psv") == digest_rows(ROOT / "repeat" / mode / "matrix.psv")
        assert analysis["circles_exact"][mode] and analysis["case_counts"][mode] == 54
        assert all(fixture.startswith("finite-") for fixture in analysis["failures"][mode])
        assert repeat[mode]["lifecycle_exit"] == supplement[mode]["exit"] == 0
        assert [(r["solver_hz"], r["removed_at"], r["committed"]) for r in repeat[mode]["lifecycle"]] == [
            (30, 123, 7200), (120, 588, 28800)
        ]
        assert supplement[mode]["fallback_dispatch_checked"] == (mode in "CD")
        cases = parse(ROOT / "supplement" / f"{mode}-trace/supplement.psv")
        assert len(cases) == 13
        for fixture, case in cases.items():
            assert case["failure"] is None
            if case["name"].startswith("perf_"):
                continue
            escaped = sum(b["escaped_tick"] > 0 for b in case["bodies"])
            assert escaped == 0
            if case["seconds"] == 1800:
                assert case["committed"] == 54000 and case["settled_s"] is None
            elif mode == "B":
                assert 5.56 <= case["settled_s"] <= 6.14 and case["contacts"]["suppressed"] == 2
            rows.append(dict(mode=mode, fixture=fixture, committed=case["committed"], settled_s=case["settled_s"],
                             escaped=escaped, targets=case["contacts"]["targets"],
                             suppressed=case["contacts"]["suppressed"],
                             tail_kinetic_j=sum(b["tail"]["kinetic_trans"] + b["tail"]["kinetic_rot"]
                                                for b in case["bodies"])))
    assert len(rows) == 45
    with (ROOT / "analysis/sensitivity.csv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    write(ROOT / "verification.json", {"matched_historical_replays": len(baseline), "modes": MODES,
          "matched_physical_digests_per_mode": 50, "existing_physics_regressions_passed_per_mode": 58,
          "horizon_and_perturbation_rows": len(rows), "lifecycle_and_fallback_dispatch_passed": True})
    return {Path(row["approved_log"]) for row in baseline}


def main():
    path = ROOT / "external-review.zip"
    assert not path.exists(), path
    (ROOT / "checks").mkdir(exist_ok=True)
    sources = set(p for p in SOURCE.iterdir() if p.is_file())
    validate_scope(sources)
    validate_dependencies()
    historical = validate_results()
    assert (ROOT / "checks/clippy-combined.log").read_text(encoding="utf-8").rstrip().endswith("exit=0")
    evidence = {ROOT / name for name in ("report.md", "preflight.txt", "previous-review.md", "phase-a-replay.json",
                                           "scope.json", "verification.json", "dependencies.json")}
    for folder in ("checks", "trial", "analysis", "supplement", "repeat"):
        evidence.update(p for p in (ROOT / folder).rglob("*") if p.is_file())
    assert all(p.suffix in {".txt", ".json", ".md", ".csv", ".psv", ".log"} for p in evidence)
    nested = ROOT / "evidence-manifest.json"
    write(nested, {"members_sha256": {p.as_posix(): sha(p) for p in sorted(evidence)}})
    files = sources | evidence | historical | {nested, Path("REVIEW.md"), Path("evidence/011f1/report.md"),
             Path("evidence/011f1/headless/runs.json"), Path("evidence/011f1/headless-long/runs.json"),
             Path("evidence/011f2/report.md"), Path("investigations/011f1/startup.rs")}
    sums = {p.as_posix(): sha(p) for p in sorted(files)}
    manifest = ROOT / "archive-manifest.json"
    write(manifest, {"base_revision": BASE, "members_sha256": sums})
    with ZipFile(path, "x", ZIP_DEFLATED, compresslevel=6) as bundle:
        for p in sorted(files | {manifest}):
            bundle.write(p, p.as_posix())
    assert verify_members(path, manifest) == sums
    assert all(sha(p) == sums[p.as_posix()] for p in files)
    assert all(sums[name] == digest for name, digest in load(nested)["members_sha256"].items())
    digest = sha(path)
    path.with_suffix(".zip.sha256").write_text(f"{digest}  {path.as_posix()}\n", encoding="ascii")
    result = {"path": path.as_posix(), "bytes": path.stat().st_size, "members": len(sums) + 1,
              "sha256": digest, "archive_crc_passed": True, "all_member_hashes_match": True,
              "originals_preserved": True, "relative_paths_verified": True}
    write(ROOT / "archive-verification.json", result)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
