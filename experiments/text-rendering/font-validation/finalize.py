"""Verify protected paths and publish the isolated review archive."""

import hashlib
import json
from pathlib import Path
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile


BASE = Path("evidence/011d2a1")
SOURCE = Path("experiments/text-rendering/font-validation")
HEAD = "a308ae74976cb65a9d73153548d9659b8c32e326"
DOC = Path("docs/TEXT_RENDERING_ARCHITECTURE.md")
NEW = {
    SOURCE / name for name in (
        "Cargo.lock", "Cargo.toml", "README.md", "finalize.py", "fixture.py",
        "retrieve.py", "run.py", "src/atlas.rs", "src/face.rs", "src/image.rs",
        "src/layout.rs", "src/main.rs", "src/tests.rs",
    )
}
CHECKS = (
    "02-retrieve-resume", "03-cargo-resolve", "05-font-retrieval", "06-unicode-notices",
    "07-font-fixture", "14-historical-inventory", "15-final-format", "16-final-check",
    "17-final-clippy", "18-final-tests", "19-final-build", "20-final-experiment",
)
HISTORICAL_SEALS = (
    "h004/historical.sha256", "010b2/production/release-artifacts.sha256",
    "010b3/final.sha256", "010c/final.sha256", "010c1/stage-a.sha256", "010c1/stage-b/final.sha256",
)


def read(path):
    raw = path.read_bytes()
    encoding = "utf-16" if raw.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    return raw.decode(encoding).replace("\r\n", "\n")


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git(*args):
    return subprocess.check_output(["git", "-c", "core.safecrlf=false", *args]).decode().strip()


def dump(path, record):
    path.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")


def hashes(paths):
    return {path.as_posix(): sha(path) for path in sorted(paths)}


def scope():
    assert git("rev-parse", "HEAD") == HEAD
    assert not git("diff", "--cached", "--name-only")
    assert git("diff", "HEAD", "--name-only").splitlines() == [DOC.as_posix()]
    assert set(git("ls-files", "--others", "--exclude-standard").splitlines()) == {p.as_posix() for p in NEW}
    git("diff", "--check")
    for path in NEW:
        text = read(path)
        assert text.endswith("\n") and all(line == line.rstrip() for line in text.splitlines()), path
    assert sha(Path("Cargo.lock")) == "6a7aa309a944a65e61c41ea48fedb19f2360110ab80163993c9de4eaea262b5f"
    assert sha(Path("docs/DEPENDENCY_INVENTORY.csv")) == "679bdd68f2836c81c934a7b05cb06e888c61e992faa80328f0d638071b1f11d6"
    git("check-ignore", "REVIEW.md", "evidence/011d2a1/font/NotoSans-Regular.ttf",
        "evidence/011d2a1/registry/archives/swash-0.2.10.crate", "target/011d2a1/build")
    return {
        "revision": HEAD, "index": "empty", "modified_tracked": [DOC.as_posix()],
        "new": [path.as_posix() for path in sorted(NEW)], "git_diff_check": "passed",
        "production_lock_and_inventory_sha256": hashes([Path("Cargo.lock"), Path("docs/DEPENDENCY_INVENTORY.csv")]),
    }


def historical():
    seals = {}
    for assignment in ("h005", "h006", "011a", "011b", "011c1", "011c2", "011d1"):
        path = Path("evidence", assignment, "external-review.zip")
        checksum = sha(path)
        assert read(path.with_suffix(".zip.sha256")).split()[0] == checksum
        with ZipFile(path) as archive:
            assert archive.testzip() is None
            seals[assignment] = {"sha256": checksum, "members": len(archive.namelist())}
    count = 0
    for name in HISTORICAL_SEALS:
        for row in read(Path("evidence", name)).splitlines():
            expected, filename = row.split("  ", 1)
            assert sha(Path(filename)) == expected
            count += 1
    return {"review_archives": seals, "other_file_hashes": count}


def verify():
    for name in CHECKS:
        assert read(BASE / f"checks/{name}.log").splitlines()[-1] == "exit=0", name
    assert "8 passed; 0 failed" in read(BASE / "checks/18-final-tests.log")
    assert "verified 16,875 files and 3,864 directories" in read(BASE / "checks/14-historical-inventory.log")
    result = BASE / "results"
    font = BASE / "font"
    registry = BASE / "registry"
    verified = json.loads(read(registry / "resolution-verification.json"))
    packages = verified["package_records"]
    assert len(packages) == 12 and sum(p["existing_lock_pin"] for p in packages) == 6
    for package in packages:
        path = registry / "archives" / f"{package['name']}-{package['version']}.crate"
        assert sha(path) == package["checksum"]
    fixture = json.loads(read(font / "provenance.json"))
    assert sha(font / "NotoSans-Regular.ttf") == fixture["sha256"]
    assert sha(font / "NotoSans-v2.015.zip") == fixture["archive_sha256"]
    assert sha(font / "OFL.txt") == fixture["notice_sha256"]
    binary = json.loads(read(result / "binary.json"))
    assert sha(Path(binary["path"])) == binary["sha256"]
    assert binary["identical_result_files"] == 10
    malformed = json.loads(read(result / "malformed.json"))
    assert len(malformed) == 11 and all(r["exit"] == 0 for r in malformed)
    assert "U+10FFFF" in read(result / "masks.tsv")
    return {"verified_registry_packages": 12, "fixture": fixture, "binary": binary,
            "tests_passed": 8, "successful_subprocesses": len(malformed),
            "successful_check_logs": list(CHECKS)}


def main():
    record = {"scope": scope(), "historical": historical(), "verification": verify()}
    dump(BASE / "validation.json", record)
    changes = "\n".join(f"- Added `{path.as_posix()}`." for path in sorted(NEW))
    review = f"""# 011D.2A.1 external review

Started at `{HEAD}` with 011D.1 committed and a clean tree and index. The owner approved the exact isolated graph, Noto Sans fixture retrieval and local CPU execution, then granted a scoped exception for the Unicode-derived tables in the exact Swash package. The experiment completed under those approvals. Production source, manifests, lockfile, workspace membership, vendored dependencies, dependency inventory and computational accounting tools match the preflight baseline.

## Exact changed-file inventory

- Modified `{DOC.as_posix()}` with findings on bounded mask generation, Swash metrics and actual atlas storage.
{changes}
- Replaced ignored `REVIEW.md` and added ignored `evidence/011d2a1/` records.

The protected-path audit passed, including `git diff --check`. The H001 migration inventory reverified 16,875 files and 3,864 directories. Seven historical review ZIPs and 80 other historical file-hash records passed. The release binary identity, fixture provenance, package checksums, resolved target and feature graph, complete license texts and raw results are recorded. The archive preserves the nested manifests and excludes package archives, font binaries, altered font specimens and executables.

Initial verification recorded an incorrect sparse-index path for the three-letter syn crate, an experimental import path error and a strict lint diagnostic. The final checks passed after those corrections. The first-pass measurements remain in local evidence. This archive uses the final release run.

## Findings and owner decision

"""
    review += read(SOURCE / "README.md").removeprefix("# 011D.2A.1 isolated font validation\n\n")
    Path("REVIEW.md").write_text(review, encoding="utf-8")
    (BASE / "final-review.md").write_text(review, encoding="utf-8")
    registry = BASE / "registry"
    font = BASE / "font"
    result = BASE / "results"
    groups = {
        registry: {
            path for path in registry.rglob("*") if path.is_file()
            and not path.is_relative_to(registry / "archives") and path.name != "manifest.json"
        },
        font: {font / "OFL.txt", font / "provenance.json"},
        result: {path for path in result.iterdir() if path.is_file() and path.name != "manifest.json"},
    }
    members = {Path("REVIEW.md"), DOC, *NEW, BASE / "validation.json"}
    members.update(BASE / name for name in (
        "preflight.txt", "checkpoint-a.md", "owner-approval.md", "license-checkpoint.md", "unicode-owner-approval.md",
    ))
    members.update((BASE / "checks").glob("*.log"))
    for directory, files in groups.items():
        nested = directory / "manifest.json"
        dump(nested, {"revision": HEAD, "members_sha256": hashes(files)})
        members.update(files | {nested})
    assert not any(p.suffix.lower() in {".ttf", ".otf", ".zip", ".crate", ".exe", ".ppm"} for p in members)
    manifest = BASE / "manifest.json"
    dump(manifest, {"revision": HEAD, "members_sha256": hashes(members)})
    members.add(manifest)
    path = BASE / "external-review.zip"
    with ZipFile(path, "w", ZIP_DEFLATED, compresslevel=9) as zipfile:
        for member in sorted(members):
            zipfile.write(member, member.as_posix())
    with ZipFile(path) as zipfile:
        assert zipfile.testzip() is None
        assert set(zipfile.namelist()) == {member.as_posix() for member in members}
        assert all(zipfile.read(member.as_posix()) == member.read_bytes() for member in members)
    path.with_suffix(".zip.sha256").write_text(f"{sha(path)}  {path.name}\n", encoding="utf-8")
    print(f"Verified protected paths, historical seals and {len(members)} archive members.")


if __name__ == "__main__":
    main()
