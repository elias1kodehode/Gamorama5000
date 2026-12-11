"""Assemble and verify the local external-review ZIP for this assignment."""

from hashlib import sha256
import json
from pathlib import Path
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parent.parent
EVIDENCE = Path("evidence/physics-materials-impulses")
DEST = ROOT / EVIDENCE / "physics-materials-impulses-review.zip"
MANIFEST = EVIDENCE / "review-manifest.json"
BASE = "56d23cb8732c2d17864967dc9050e0e9329aa175"


def paths(args):
    changed = subprocess.check_output(["git", *args], cwd=ROOT)
    return {Path(name) for name in changed.decode().split("\0") if name}


def main():
    files = paths(["diff", "--name-only", "-z", BASE]) | paths([
        "ls-files", "--others", "--exclude-standard", "-z"
    ])
    files |= {
        Path("REVIEW.md"), Path("experiments/native-viewport/capture.py"),
    }
    files |= {
        path.relative_to(ROOT) for path in (ROOT / EVIDENCE).rglob("*")
        if path.is_file() and path.suffix in {".csv", ".json", ".log", ".png", ".txt"}
        and path.name not in {"comparative.log", "comparative-build.log", "archive.txt"}
        and "recovery" not in path.parts
    }
    assert all(path.parts[0] not in {".git", "target", "third_party"} for path in files)
    temp = ROOT / "target" / f"{DEST.name}.tmp"
    temp.parent.mkdir(exist_ok=True)
    records = {}
    with ZipFile(temp, "w", compression=ZIP_DEFLATED, compresslevel=6) as bundle:
        for path in sorted(files):
            assert (ROOT / path).is_file(), path
            data = (ROOT / path).read_bytes()
            key = path.as_posix()
            records[key] = {"bytes": len(data), "sha256": sha256(data).hexdigest()}
            bundle.writestr(key, data)
        bundle.writestr(MANIFEST.as_posix(),
                        json.dumps({"baseline": BASE, "files": records}, indent=2) + "\n")
    with ZipFile(temp) as bundle:
        assert bundle.testzip() is None
        manifest = json.loads(bundle.read(MANIFEST.as_posix()))
        assert set(bundle.namelist()) == set(manifest["files"]) | {MANIFEST.as_posix()}
        for name, record in manifest["files"].items():
            data = bundle.read(name)
            assert len(data) == record["bytes"] and sha256(data).hexdigest() == record["sha256"]
    temp.replace(DEST)
    result = (
        f"{DEST}\n"
        f"{DEST.stat().st_size} bytes, {len(records) + 1} entries\n"
        f"SHA-256 {sha256(DEST.read_bytes()).hexdigest()}\n"
    )
    (DEST.parent / "archive.txt").write_text(result, encoding="utf-8")
    print(result, end="")


if __name__ == "__main__":
    main()
