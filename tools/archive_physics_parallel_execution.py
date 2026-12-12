"""Package and verify the parallel physics assignment for external review."""

import hashlib
import json
from pathlib import Path
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
BASELINE = "70420e12906e556c8adfa90acce30b1dc895ef47"
EVIDENCE = Path("evidence/physics-parallel-execution")
ARCHIVE = EVIDENCE / "physics-parallel-execution-review.zip"
MANIFEST = EVIDENCE / "review-manifest.json"
CONTEXT = (
    "AGENTS.md", "REVIEW.md", "Cargo.toml", "Cargo.lock",
    "crates/engine/Cargo.toml", "sandbox/Cargo.toml", "benchmark/Cargo.toml",
    "docs/EVIDENCE.md", "docs/PHYSICS_SIMULATION.md", "docs/PHYSICS_CCD_SCALABILITY.md",
    "docs/PHYSICS_PERFORMANCE.md", "docs/PHYSICS_SENSORS_SNAPSHOTS.md",
    "benchmark/physics_ccd_scalability.py", "benchmark/physics_performance.py",
    "benchmark/examples/physics_ccd.rs", "benchmark/examples/physics_materials.rs",
    "benchmark/examples/physics_transactions_angular_queries.rs",
    "experiments/native-viewport/capture.py", "investigations/011f1/native.py",
)


def git_paths(*args):
    raw = subprocess.check_output(["git", "-c", "core.safecrlf=false", *args], cwd=ROOT)
    return {Path(name) for name in raw.decode().split("\0") if name}


def sources_and_evidence():
    changed = git_paths("diff", "--name-only", "-z", BASELINE)
    changed |= git_paths("ls-files", "--others", "--exclude-standard", "-z")
    changed |= set(map(Path, CONTEXT))
    files = {
        p for p in changed
        if p.parts[0] not in {".git", "target", "third_party", "evidence"}
        and "__pycache__" not in p.parts and p.suffix != ".pyc" and (ROOT / p).is_file()
    }
    files |= {
        p.relative_to(ROOT) for p in (ROOT / EVIDENCE).rglob("*")
        if p.is_file() and p.suffix in {".csv", ".json", ".log", ".txt", ".png", ".md"}
        and "prior-assignment" not in p.parts and p.name != "archive.txt"
        and p.relative_to(ROOT) != MANIFEST
    }
    assert all((ROOT / p).is_file() for p in map(Path, CONTEXT))
    return sorted(files)


def main():
    draft = ROOT / "target" / (ARCHIVE.name + ".tmp")
    draft.parent.mkdir(exist_ok=True)
    index = {}
    with ZipFile(draft, "w", ZIP_DEFLATED, compresslevel=6) as bundle:
        for path in sources_and_evidence():
            data = (ROOT / path).read_bytes()
            key = path.as_posix()
            bundle.writestr(key, data)
            index[key] = {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
        bundle.writestr(MANIFEST.as_posix(), json.dumps(
            {"baseline": BASELINE, "files": index}, indent=2) + "\n")
    with ZipFile(draft) as bundle:
        assert bundle.testzip() is None
        manifest = json.loads(bundle.read(MANIFEST.as_posix()))
        assert set(bundle.namelist()) == set(manifest["files"]) | {MANIFEST.as_posix()}
        for key, metadata in manifest["files"].items():
            data = bundle.read(key)
            assert len(data) == metadata["bytes"], key
            assert hashlib.sha256(data).hexdigest() == metadata["sha256"], key
    output = ROOT / ARCHIVE
    draft.replace(output)
    with output.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    seal = f"{output}\n{output.stat().st_size} bytes, {len(index) + 1} entries\nSHA-256 {digest}\n"
    (output.parent / "archive.txt").write_text(seal, encoding="utf-8")
    print(seal, end="")


if __name__ == "__main__":
    main()
