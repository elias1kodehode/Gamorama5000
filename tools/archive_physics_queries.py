"""Build and verify the physics query and contact review ZIP."""

from hashlib import sha256
import json
from pathlib import Path
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
BASE = "5e8b08e3bb8d5b5a86bb1473ed5d8cbc6638b835"
EVIDENCE = Path("evidence/physics-queries-contacts")
ARCHIVE = EVIDENCE / "physics-queries-contacts-review.zip"
MANIFEST = EVIDENCE / "review-manifest.json"


def git_paths(*args):
    result = subprocess.check_output(["git", "-c", "core.safecrlf=false", *args], cwd=ROOT)
    return {Path(item) for item in result.decode().split("\0") if item}


def main():
    files = git_paths("diff", "--name-only", "-z", BASE)
    files |= git_paths("ls-files", "--others", "--exclude-standard", "-z")
    files |= {Path(name) for name in (
        "REVIEW.md", "AGENTS.md", "docs/PHYSICS_INTERACTION.md",
        "docs/PHYSICS_MATERIALS_VERIFICATION.md", "experiments/native-viewport/capture.py",
        "benchmark/examples/physics_materials.rs", "benchmark/examples/physics_materials_support/inputs.rs",
    )}
    files |= {
        path.relative_to(ROOT) for path in (ROOT / EVIDENCE).rglob("*")
        if path.is_file() and path.suffix in {".csv", ".json", ".log", ".txt", ".png"}
        and "prior-assignment" not in path.parts and path.name != "archive.txt"
    }
    assert all(path.parts[0] not in {"target", ".git", "third_party"} for path in files)
    draft = ROOT / "target" / (ARCHIVE.name + ".tmp")
    draft.parent.mkdir(exist_ok=True)
    index = {}
    with ZipFile(draft, "w", ZIP_DEFLATED, compresslevel=6) as archive:
        for rel in sorted(files):
            data = (ROOT / rel).read_bytes()
            key = rel.as_posix()
            archive.writestr(key, data)
            index[key] = dict(bytes=len(data), sha256=sha256(data).hexdigest())
        archive.writestr(MANIFEST.as_posix(), json.dumps(dict(baseline=BASE, files=index), indent=2) + "\n")
    with ZipFile(draft) as archive:
        assert archive.testzip() is None
        rows = json.loads(archive.read(MANIFEST.as_posix()))["files"]
        assert set(archive.namelist()) == set(rows) | {MANIFEST.as_posix()}
        for name, entry in rows.items():
            data = archive.read(name)
            assert len(data) == entry["bytes"] and sha256(data).hexdigest() == entry["sha256"], name
    output = ROOT / ARCHIVE
    draft.replace(output)
    summary = f"{output}\n{output.stat().st_size} bytes, {len(index) + 1} files\nSHA-256 {sha256(output.read_bytes()).hexdigest()}\n"
    (output.parent / "archive.txt").write_text(summary, encoding="utf-8")
    print(summary, end="")


if __name__ == "__main__":
    main()
