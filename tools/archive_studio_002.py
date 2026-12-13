"""Seal the STUDIO-002 working tree, checkpoints and raw evidence."""
from pathlib import Path
import archive_physics_parallel_solver as archive

if __name__ == "__main__":
    archive.BASELINE = "ba41455ad7da9e9aaec9d607729e70d36aaca4b0"
    archive.EVIDENCE = Path("evidence/studio-002")
    archive.ARCHIVE = archive.EVIDENCE / "gamorama-studio-002-review.zip"
    archive.INDEX = archive.EVIDENCE / "archive-manifest.json"
    archive.CONTEXT = tuple(Path(p) for p in (
        "AGENTS.md", "CHECKPOINT.md", "REVIEW.md", "Cargo.toml", "Cargo.lock",
        "crates/engine/Cargo.toml", "sandbox/Cargo.toml", "docs/DECISIONS.md", "docs/EVIDENCE.md",
        "docs/DEPENDENCY_INVENTORY.csv", "docs/NATIVE_INPUT_LIFECYCLE.md",
        "benchmark/verify_native_input.py", "benchmark/physics_parallel_execution.py",
        "benchmark/validate_physics_parallel_solver.py", "benchmark/physics_ccd_scalability.py",
        "benchmark/physics_parallel_solver.py", "crates/engine/src/input/events.rs",
        "crates/engine/src/physics/runtime/schedule.rs",
        "crates/engine/src/physics/transaction.rs", "crates/engine/src/physics/prediction.rs",
        "crates/engine/src/ui/geometry.rs", "crates/engine/src/ui/paint.rs",
        "sandbox/assets/fonts/noto-sans-regular.ttf", "sandbox/assets/fonts/noto-sans-ofl.txt",
        "sandbox/tools/capture_native_input.py", "sandbox/tools/capture_physics_parallel.py",
        "experiments/native-viewport/capture.py", "investigations/011f1/native.py",
        "tools/archive_physics_parallel_solver.py",
    ))
    archive.main()
