"""Verify 011G.1 scope and seal the complete external-review archive."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import winreg
from zipfile import ZIP_DEFLATED, ZipFile

from check_panels import BASE, ROOT, checks

HERE = Path("experiments/native-world-panels")
CHANGED = {
    "crates/engine/src/presentation.rs", "crates/engine/src/presentation/pointer/tests.rs",
    "crates/engine/src/presentation/tests.rs", "crates/engine/src/rendering.rs",
    "crates/engine/src/rendering/offscreen/pool/tests.rs", "crates/engine/src/ui/tests.rs",
    "docs/DECISIONS.md", "docs/NATIVE_VIEWPORT_PRESENTATION.md", "docs/OFFSCREEN_WORLD_RENDERING.md",
    "docs/PRESENTATION_LAB.md", "sandbox/src/presentation_lab.rs", "sandbox/src/presentation_lab/panels.rs",
    "sandbox/src/presentation_lab/tests.rs", "sandbox/src/presentation_lab/validation.rs",
}
ADDED = {"crates/engine/src/presentation/tests/panels.rs", "docs/PRESENTATION_API_AUDIT.md"}
PROTECTED = ["crates/engine/src/physics", "crates/engine/src/audio", "sandbox/assets", "sandbox/src/presentation_lab/scene.rs",
             "investigations", "third_party", "Cargo.lock", "Cargo.toml", "**/Cargo.toml", ".gitignore",
             "docs/DEPENDENCY_INVENTORY.csv", "docs/DEPENDENCY_LICENSING.md"]


def read(path):
    return json.loads(path.read_bytes())


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git(*args):
    return subprocess.check_output(["git", "-c", "core.safecrlf=false", *map(str, args)])


def scope():
    added = ADDED | {p.as_posix() for p in HERE.iterdir() if p.is_file()}
    assert git("rev-parse", "HEAD").decode().strip() == BASE
    assert not git("diff", "--cached", "--name-only")
    assert set(git("diff", BASE, "--name-only").decode().splitlines()) == CHANGED
    assert set(git("ls-files", "--others", "--exclude-standard").decode().splitlines()) == added
    assert not git("diff", BASE, "--", *PROTECTED)
    git("diff", "--check")
    for name in CHANGED | added:
        text = Path(name).read_text(encoding="utf-8")
        assert text.endswith("\n") and all(line == line.rstrip() for line in text.splitlines()), name
        if name.endswith(".py"):
            compile(text, name, "exec")
    previous = ROOT.parent / "011g/external-review.zip"
    assert digest(previous) == read(ROOT / "preflight.json")["previous_review"]["sha256"]
    checks.save(ROOT / "scope.json", dict(baseline=BASE, tracked_changes=sorted(CHANGED), new_files=sorted(added),
                                         protected=PROTECTED, index_clean=True, previous_archive_verified=True))
    return added


def patch(added):
    parts = [git("diff", "--binary", BASE, "--", *sorted(CHANGED))]
    for name in sorted(added):
        result = subprocess.run(["git", "-c", "core.safecrlf=false", "diff", "--no-index", "--binary", "--",
                                 "/dev/null", name], capture_output=True)
        assert result.returncode == 1 and result.stdout.startswith(b"diff --git"), name
        parts.append(result.stdout)
    path = ROOT / "implementation.patch"
    path.write_bytes(b"".join(parts))
    git("apply", "--reverse", "--check", path)


def verify():
    ledger = read(ROOT / "validation.json")
    assert set(ledger) == set(checks.CHECKS)
    assert all(ledger[name]["command"] == cmd and ledger[name]["exit"] == 0 for name, cmd in checks.CHECKS.items())
    assert [ledger[k]["passed"] for k in ("focused", "panels", "workspace-all")] == [8, 11, 542]
    dep = read(ROOT / "dependencies.json")
    assert dep["inventory_entries"] == 305 and dep["matches_reviewed_resolution_and_package_records"]
    native = read(ROOT / "native-final/summary.json")
    assert native["allocations"] == 1 and native["panel_changes_with_same_fixed_target"] == 8
    assert native["continuous_composite"]["nearest_max_channel_error"] <= 1
    assert native["continuous_composite"]["linear_max_channel_error"] <= 5
    assert native["native_focus"] and native["overlay_title_pixels_equal"] and native["screenshots"] == 10
    perf = read(ROOT / "performance-final/summary.json")
    assert len(perf["native"]) == len(perf["preparation"]) == 4
    assert all(n["presents"] >= 100 and n["native_interrupts"] == 0 for n in perf["native"].values())
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as key:
        cpu, _ = winreg.QueryValueEx(key, "ProcessorNameString")
    commands = {name: subprocess.check_output([name, "-V"], text=True).strip() for name in ("cargo", "rustc")}
    checks.save(ROOT / "verification.json", dict(reverse_patch_checked=True, validation_checks=len(ledger), native=native,
        performance_cases=4, preparation_rounds_per_case=10, cpu=cpu, logical_processors=os.cpu_count(), toolchain=commands,
        binary_sha256=digest(Path("target/release/gamorama5000-sandbox.exe"))))


def storage():
    old = read(ROOT / "preflight.json")
    files = [p for p in Path("target").rglob("*") if p.is_file()]
    current = sum(p.stat().st_size for p in files)
    checks.save(ROOT / "storage.json", dict(before_bytes=old["target_bytes"], before_files=old["target_files"],
        after_bytes=current, after_files=len(files), added_bytes=current - old["target_bytes"],
        method="Sum of logical file lengths in the shared target tree"))


def main():
    output = ROOT / "external-review.zip"
    assert not output.exists(), output
    added = scope()
    patch(added)
    verify()
    storage()
    top = {ROOT / name for name in ("preflight.json", "scope.json", "previous-review.md", "report.md",
        "implementation.patch", "dependencies.json", "validation.json", "verification.json", "storage.json", "release.log")}
    support = {Path(name) for name in ("REVIEW.md", "evidence/011g/api-audit.md", "evidence/011g/archive-verification.json",
        "docs/NATIVE_UI.md", "docs/RENDER_INTERPOLATION.md", "experiments/native-presentation-lab/checks.py",
        "experiments/native-presentation-lab/measure.py", "experiments/native-presentation-lab/validate.py",
        "experiments/native-viewport/capture.py", "experiments/native-text/validate.py",
        "experiments/native-interpolation/validate_lifecycle.py", "investigations/011f1/native.py")}
    files = top | support | set(map(Path, CHANGED | added))
    for folder in ("checks", "native-final", "performance-final"):
        files.update(p for p in (ROOT / folder).rglob("*") if p.is_file())
    assert all(p.suffix in {".rs", ".py", ".md", ".txt", ".log", ".json", ".png", ".patch"} for p in files)
    manifest = ROOT / "archive-manifest.json"
    sums = {p.as_posix(): digest(p) for p in sorted(files)}
    checks.save(manifest, dict(baseline=BASE, members_sha256=sums))
    names = sorted(set(sums) | {manifest.as_posix()})
    with ZipFile(output, "x", ZIP_DEFLATED, compresslevel=6) as z:
        for name in names:
            z.write(name, name)
    with ZipFile(output) as z:
        assert z.testzip() is None and sorted(z.namelist()) == names
        assert z.read(manifest.as_posix()) == manifest.read_bytes()
        for name, sha in sums.items():
            with z.open(name) as stream:
                assert hashlib.file_digest(stream, "sha256").hexdigest() == sha == digest(Path(name)), name
    sha = digest(output)
    output.with_suffix(".zip.sha256").write_text(f"{sha}  {output.as_posix()}\n", encoding="ascii")
    result = dict(path=output.as_posix(), bytes=output.stat().st_size, members=len(names), sha256=sha,
        archive_crc_passed=True, all_member_hashes_match=True, originals_preserved=True, relative_paths_verified=True)
    checks.save(ROOT / "archive-verification.json", result)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
