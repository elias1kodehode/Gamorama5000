"""Verify scope, check records and preserve one 011G handover archive."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import winreg
from zipfile import ZIP_DEFLATED, ZipFile

from checks import BASE, CHECKS, ROOT, save

SOURCE = Path("experiments/native-presentation-lab")
PROTECTED = ("crates/engine", "sandbox/assets", "investigations", "third_party", "Cargo.lock", "Cargo.toml",
             "**/Cargo.toml", ".gitignore", "docs/DEPENDENCY_INVENTORY.csv", "docs/DEPENDENCY_LICENSING.md")
CHANGED = {Path(f"sandbox/src/{name}.rs") for name in ("main", "offscreen_demo", "text_demo")}


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def load(path):
    return json.loads(path.read_bytes())


def git(*args):
    return subprocess.check_output(["git", "-c", "core.safecrlf=false", *map(str, args)])


def scope():
    added = {Path("sandbox/src/presentation_lab.rs"), Path("docs/PRESENTATION_LAB.md")}
    added.update(Path("sandbox/src/presentation_lab").glob("*.rs"))
    added.update(p for p in SOURCE.iterdir() if p.is_file())
    assert git("rev-parse", "HEAD").decode().strip() == BASE
    assert not git("diff", "--cached", "--name-only")
    assert set(git("diff", BASE, "--name-only").decode().splitlines()) == {p.as_posix() for p in CHANGED}
    assert set(git("ls-files", "--others", "--exclude-standard").decode().splitlines()) == {p.as_posix() for p in added}
    assert not git("diff", BASE, "--", *PROTECTED)
    git("diff", "--check")
    for p in added | CHANGED:
        text = p.read_text(encoding="utf-8")
        assert text.endswith("\n") and all(line == line.rstrip() for line in text.splitlines()), p
        if p.suffix == ".py":
            compile(text, p.as_posix(), "exec")
    prior = ROOT.parent / "011f4/external-review.zip"
    assert sha(prior) == load(ROOT / "preflight.json")["prior_archive"]["sha256"]
    save(ROOT / "scope.json", {"baseline": BASE, "index_clean": True, "protected_paths": PROTECTED,
        "tracked_changes": sorted(p.as_posix() for p in CHANGED), "new_files": sorted(p.as_posix() for p in added)})
    return added


def patch(added):
    blocks = [git("diff", "--binary", BASE, "--", *sorted(CHANGED))]
    for p in sorted(added):
        result = subprocess.run(["git", "-c", "core.safecrlf=false", "diff", "--no-index", "--binary", "--",
                                 "/dev/null", p.as_posix()], capture_output=True)
        assert result.returncode == 1 and result.stdout.startswith(b"diff --git"), p
        blocks.append(result.stdout)
    path = ROOT / "implementation.patch"
    path.write_bytes(b"".join(blocks))
    git("apply", "--reverse", "--check", path)


def validate():
    checks = load(ROOT / "validation.json")
    assert set(checks) == set(CHECKS)
    assert all(checks[name]["command"] == command and checks[name]["exit"] == 0 for name, command in CHECKS.items())
    assert [checks[n]["passed"] for n in ("focused", "physics", "runtime", "workspace-all", "text-only-tests")] == [7, 67, 17, 533, 40]
    assert load(ROOT / "dependencies.json")["matches_reviewed_resolution_and_package_records"]
    native = load(ROOT / "native-complete/summary.json")
    assert native["reset_count"] == 4 and len(native["successful_captures"]) == 11
    assert native["overlays_equal"] and native["native_world_clip_verified"] and native["same_admission_draw_pairs"] > 30
    profiles = load(ROOT / "performance/summary.json")
    assert len(profiles) == 8 and {r["configuration"]["rate"] for r in profiles.values()} == {"30", "60", "120", "240"}
    assert all(r["presents"] >= 100 and r["native_interrupts"] == 0 for r in profiles.values())
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as key:
        cpu, _ = winreg.QueryValueEx(key, "ProcessorNameString")
    save(ROOT / "verification.json", {"reverse_patch_checked": True, "checks_passed": len(checks), "native": native,
        "performance_cases": len(profiles), "binary_sha256": sha(Path("target/release/gamorama5000-sandbox.exe")),
        "cpu": cpu, "logical_processors": os.cpu_count(), "native_panel_capability": "full client only"})


def storage():
    before = load(ROOT / "preflight.json")
    files = [p for p in Path("target").rglob("*") if p.is_file()]
    result = dict(before_bytes=before["target_bytes"], before_files=before["target_files"],
                  after_bytes=sum(p.stat().st_size for p in files), after_files=len(files),
                  strategy=before["storage_policy"], measurement="sum of logical file lengths under target")
    result["added_bytes"] = result["after_bytes"] - result["before_bytes"]
    save(ROOT / "storage.json", result)


def main():
    archive = ROOT / "external-review.zip"
    assert not archive.exists(), archive
    added = scope()
    patch(added)
    validate()
    storage()
    support = {Path(name) for name in ("REVIEW.md", "experiments/native-viewport/capture.py", "investigations/011f1/native.py",
        "experiments/native-interpolation/validate_lifecycle.py", "experiments/native-text/validate.py",
        "docs/NATIVE_VIEWPORT_PRESENTATION.md", "docs/OFFSCREEN_WORLD_RENDERING.md", "docs/NATIVE_UI.md",
        "docs/RENDER_INTERPOLATION.md", "docs/TEXT_CORE.md", "docs/TEXT_RENDERING_ARCHITECTURE.md",
        "sandbox/assets/fonts/noto-sans-ofl.txt", "evidence/011f4/archive-verification.json")}
    top = {ROOT / name for name in ("report.md", "api-audit.md", "compatibility.md", "preflight.json", "previous-review.md",
        "cold-build.log", "release-build.log", "release-final.log", "scope.json", "validation.json", "verification.json", "dependencies.json",
        "storage.json", "implementation.patch", "native-011f-control/summary.json", "native/native.log")}
    members = top | support | added | CHANGED
    for folder in ("checks", "native-complete", "performance"):
        members.update(p for p in (ROOT / folder).rglob("*") if p.is_file())
    assert all(p.suffix in {".rs", ".py", ".md", ".txt", ".log", ".json", ".png", ".patch"} for p in members)
    manifest = ROOT / "archive-manifest.json"
    sums = {p.as_posix(): sha(p) for p in sorted(members)}
    save(manifest, {"baseline": BASE, "members_sha256": sums})
    names = sorted(set(sums) | {manifest.as_posix()})
    with ZipFile(archive, "x", ZIP_DEFLATED, compresslevel=6) as z:
        for name in names:
            z.write(name, name)
    with ZipFile(archive) as z:
        assert z.testzip() is None and sorted(z.namelist()) == names
        assert z.read(manifest.as_posix()) == manifest.read_bytes()
        for name, expected in sums.items():
            with z.open(name) as stream:
                assert hashlib.file_digest(stream, "sha256").hexdigest() == expected == sha(Path(name)), name
    digest = sha(archive)
    archive.with_suffix(".zip.sha256").write_text(f"{digest}  {archive.as_posix()}\n", encoding="ascii")
    result = dict(path=archive.as_posix(), bytes=archive.stat().st_size, members=len(names), sha256=digest,
                  archive_crc_passed=True, all_member_hashes_match=True, originals_preserved=True,
                  relative_paths_verified=True)
    save(ROOT / "archive-verification.json", result)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
