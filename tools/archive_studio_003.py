"""Build a single review archive from an explicit project-relative allowlist."""
from pathlib import Path
import hashlib
import json
import zipfile

root = Path(__file__).resolve().parents[1]
out = root/"evidence/studio-003"
archive = out/"gamorama-studio-003-review.zip"
files = set()
for pattern in [
    "AGENTS.md","REVIEW.md","CHECKPOINT.md","Cargo.*","sandbox/Cargo.toml",
    "sandbox/src/main.rs","sandbox/tools/verify_studio_002.py",
    "experiments/native-viewport/capture.py","investigations/011f1/native.py",
    "benchmark/verify_native_input.py","benchmark/physics_ccd_scalability.py",
    "benchmark/validate_physics_parallel_solver.py","benchmark/physics_parallel_solver.py",
    "benchmark/physics_parallel_execution.py",
    "crates/engine/src/ui/components.rs","crates/engine/src/ui/tree.rs",
    "crates/engine/src/physics/prediction.rs","crates/engine/src/physics/transaction.rs",
    "crates/engine/src/physics/runtime/schedule.rs","crates/engine/src/physics/snapshot.rs",
    "docs/PHYSICS_WORLD.md","docs/PHYSICS_TRANSACTIONS_ANGULAR_QUERIES.md",
    "docs/PHYSICS_SENSORS_SNAPSHOTS.md","docs/NATIVE_INPUT_LIFECYCLE.md","docs/EVIDENCE.md",
    "sandbox/src/studio/*.rs","sandbox/assets/studio/*","sandbox/tools/verify_studio_003.py",
    "sandbox/tools/capture_native_input.py","sandbox/tools/capture_physics_parallel.py",
    "sandbox/tools/verify_studio_tools.py","tools/*studio_003.py","benchmark/*studio_003.py",
    "docs/STUDIO*.md","docs/GCSS.md","docs/DECISIONS.md","evidence/studio-003/**/*",
]:
    files.update(p for p in root.glob(pattern) if p.is_file() and p.suffix in
                 {".md",".rs",".toml",".lock",".gcss",".scene",".py",".txt",".log",".json",".csv",".png"})
manifest={}
temp=archive.with_suffix(".tmp")
with zipfile.ZipFile(temp,"w",zipfile.ZIP_DEFLATED,compresslevel=7) as z:
    for path in sorted(files):
        name=path.relative_to(root).as_posix()
        data=path.read_bytes()
        manifest[name]=dict(bytes=len(data),sha256=hashlib.sha256(data).hexdigest())
        z.writestr(name,data)
    z.writestr("manifest.json",json.dumps(manifest,indent=2))
with zipfile.ZipFile(temp) as z:
    assert not z.testzip()
    assert set(z.namelist())==set(manifest)|{"manifest.json"}
    assert json.loads(z.read("manifest.json"))==manifest
    for name,entry in manifest.items():
        assert z.getinfo(name).file_size==entry["bytes"]
        assert hashlib.sha256(z.read(name)).hexdigest()==entry["sha256"]
temp.replace(archive)
print(archive,archive.stat().st_size,hashlib.sha256(archive.read_bytes()).hexdigest())
