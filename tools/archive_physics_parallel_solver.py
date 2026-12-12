"""Package the solver assignment and verify each archived source and evidence file."""

import hashlib
import json
from pathlib import Path
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
BASELINE = "c738abbd76dcd21d7be4bfd1eac7c8ca775099a3"
EVIDENCE = Path("evidence/physics-parallel-solver")
ARCHIVE = EVIDENCE / "physics-parallel-solver-review.zip"
INDEX = EVIDENCE / "archive-manifest.json"
CONTEXT = (
    "AGENTS.md", "CHECKPOINT.md", "REVIEW.md", "Cargo.toml", "Cargo.lock",
    "crates/engine/Cargo.toml", "benchmark/Cargo.toml", "sandbox/Cargo.toml",
    "crates/engine/src/physics/simulation/position.rs",
    "crates/engine/src/physics/simulation/ccd/budget.rs",
    "crates/engine/src/physics/simulation/ccd/sweep.rs",
    "crates/engine/src/physics/simulation/detail.rs",
    "docs/EVIDENCE.md", "docs/PHYSICS_CCD_SCALABILITY.md", "docs/PHYSICS_PERFORMANCE.md",
    "benchmark/physics_parallel_execution.py", "benchmark/physics_ccd_scalability.py",
    "benchmark/parallel_platform.py", "benchmark/examples/physics_materials_support/inputs.rs",
    "sandbox/tools/capture_physics_parallel.py", "experiments/native-viewport/capture.py",
    "investigations/011f1/native.py",
)


def source_paths(*args):
    raw = subprocess.check_output(["git", "-c", "core.safecrlf=false", *args], cwd=ROOT)
    return {Path(p) for p in raw.decode().split("\0") if p}


def files():
    sources = source_paths("diff", "--name-only", "-z", BASELINE)
    sources |= source_paths("ls-files", "--others", "--exclude-standard", "-z")
    sources |= set(map(Path, CONTEXT))
    valid = {
        p for p in sources if (ROOT/p).is_file()
        and p.parts[0] not in {".git", "target", "evidence", "third_party"}
        and "__pycache__" not in p.parts and p.suffix not in {".pyc", ".exe", ".dll", ".zip"}
    }
    assert set(map(Path, CONTEXT)) <= valid
    return sorted(valid | {
        p.relative_to(ROOT) for p in (ROOT/EVIDENCE).rglob("*")
        if p.is_file() and p.suffix in {".csv", ".log", ".txt", ".json", ".png", ".md"}
        and "prior-assignment" not in p.parts and p.name not in {"archive.txt", INDEX.name}
    })


def main():
    contents = {}
    temporary = ROOT / "target" / f"{ARCHIVE.name}.tmp"
    temporary.parent.mkdir(exist_ok=True)
    with ZipFile(temporary, "w", ZIP_DEFLATED, compresslevel=6) as archive:
        for p in files():
            blob = (ROOT/p).read_bytes()
            name = p.as_posix()
            archive.writestr(name, blob)
            contents[name] = {"bytes": len(blob), "sha256": hashlib.sha256(blob).hexdigest()}
        archive.writestr(INDEX.as_posix(), json.dumps(
            {"baseline": BASELINE, "files": contents}, indent=2) + "\n")
    with ZipFile(temporary) as archive:
        assert archive.testzip() is None
        index = json.loads(archive.read(INDEX.as_posix()))
        assert set(archive.namelist()) == set(index["files"]) | {INDEX.as_posix()}
        for name, record in index["files"].items():
            blob = archive.read(name)
            assert len(blob) == record["bytes"] and hashlib.sha256(blob).hexdigest() == record["sha256"]
    result = ROOT / ARCHIVE
    temporary.replace(result)
    with result.open("rb") as stream:
        checksum = hashlib.file_digest(stream, "sha256").hexdigest()
    seal = f"{result}\n{result.stat().st_size} bytes, {len(contents) + 1} entries\nSHA-256 {checksum}\n"
    (result.parent/"archive.txt").write_text(seal, encoding="utf-8")
    print(seal, end="")


if __name__ == "__main__":
    main()
