"""Build and verify the CCD scalability review archive."""

from hashlib import sha256
import json
from pathlib import Path
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
BASE = "a82cca36d016e8e64752593bfac019090d7d1d4f"
EVIDENCE = Path("evidence/physics-ccd-scalability")
ARCHIVE = EVIDENCE / "physics-ccd-scalability-review.zip"
MANIFEST = EVIDENCE / "review-manifest.json"


def git_paths(*args):
    data = subprocess.check_output(["git", "-c", "core.safecrlf=false", *args], cwd=ROOT)
    return {Path(path) for path in data.decode().split("\0") if path}


def main():
    files = git_paths("diff", "--name-only", "-z", BASE)
    files |= git_paths("ls-files", "--others", "--exclude-standard", "-z")
    files |= {Path(name) for name in (
        "REVIEW.md", "AGENTS.md", "Cargo.toml", "Cargo.lock",
        "crates/engine/Cargo.toml", "sandbox/Cargo.toml", "benchmark/Cargo.toml",
        "docs/PHYSICS_QUERIES_AND_CONTACTS.md", "docs/PHYSICS_SIMULATION.md", "docs/PHYSICS_PERFORMANCE.md", "docs/PHYSICS_SENSORS_SNAPSHOTS.md",
        "docs/PHYSICS_TRANSACTIONS_ANGULAR_QUERIES.md",
        "docs/PHYSICS_CCD_RESEARCH.md", "docs/PHYSICS_CCD_VERIFICATION.md", "docs/EVIDENCE.md",
        "experiments/native-viewport/capture.py", "investigations/011f1/native.py",
        "benchmark/physics_ccd.py", "benchmark/examples/physics_materials.rs",
        "benchmark/examples/physics_materials_support/inputs.rs",
        "benchmark/examples/physics_ccd.rs", "benchmark/examples/physics_ccd_observation_replay.rs",
        "benchmark/examples/physics_ccd_support/matrix.rs",
        "benchmark/examples/physics_queries_contacts.rs",
        "benchmark/examples/physics_rotational_ccd.rs",
        "benchmark/examples/physics_rotational_ccd_support/reference.rs",
        "benchmark/examples/physics_sensors_snapshots.rs",
        "benchmark/examples/physics_transactions_angular_queries.rs",
        "crates/engine/src/physics/runtime/schedule.rs",
        "crates/engine/tests/physics_angular_queries.rs",
        "crates/engine/tests/physics_sensors_snapshots.rs",
        "docs/PHYSICS_SENSORS_SNAPSHOTS_VERIFICATION.md",
    )}
    files = {p for p in files if "__pycache__" not in p.parts and p.suffix != ".pyc"}
    files |= {
        path.relative_to(ROOT) for path in (ROOT / EVIDENCE).rglob("*")
        if path.is_file() and path.suffix in {".csv", ".json", ".log", ".txt", ".png", ".md"}
        and "prior-assignment" not in path.parts and path.name != "archive.txt"
    }
    assert all(p.parts[0] not in {".git", "target", "third_party"} for p in files)
    draft = ROOT / "target" / (ARCHIVE.name + ".tmp")
    draft.parent.mkdir(exist_ok=True)
    manifest = {}
    with ZipFile(draft, "w", ZIP_DEFLATED, compresslevel=6) as bundle:
        for path in sorted(files):
            data = (ROOT / path).read_bytes()
            key = path.as_posix()
            bundle.writestr(key, data)
            manifest[key] = dict(bytes=len(data), sha256=sha256(data).hexdigest())
        bundle.writestr(MANIFEST.as_posix(), json.dumps(dict(baseline=BASE, files=manifest), indent=2) + "\n")
    with ZipFile(draft) as bundle:
        index = json.loads(bundle.read(MANIFEST.as_posix()))["files"]
        assert bundle.testzip() is None
        assert set(bundle.namelist()) == set(index) | {MANIFEST.as_posix()}
        for name, recorded in index.items():
            data = bundle.read(name)
            assert len(data) == recorded["bytes"] and sha256(data).hexdigest() == recorded["sha256"], name
    output = ROOT / ARCHIVE
    draft.replace(output)
    seal = f"{output}\n{output.stat().st_size} bytes, {len(manifest) + 1} entries\nSHA-256 {sha256(output.read_bytes()).hexdigest()}\n"
    (output.parent / "archive.txt").write_text(seal, encoding="utf-8")
    print(seal, end="")


if __name__ == "__main__":
    main()




