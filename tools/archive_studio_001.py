"""Seal the working Studio sources, native evidence and hash manifest."""
from pathlib import Path
import archive_physics_parallel_solver as archive

if __name__ == "__main__":
    archive.BASELINE = "ba41455ad7da9e9aaec9d607729e70d36aaca4b0"
    archive.EVIDENCE = Path("evidence/studio-001")
    archive.ARCHIVE = archive.EVIDENCE / "gamorama-studio-001-review.zip"
    archive.INDEX = archive.EVIDENCE / "archive-manifest.json"
    archive.CONTEXT = ("AGENTS.md","CHECKPOINT.md","REVIEW.md","Cargo.toml","Cargo.lock",
                       "crates/engine/Cargo.toml","sandbox/Cargo.toml","docs/DECISIONS.md",
                       "docs/NATIVE_INPUT_LIFECYCLE.md","docs/EVIDENCE.md","crates/engine/src/ui.rs",
                       "sandbox/assets/fonts/noto-sans-ofl.txt","sandbox/assets/fonts/noto-sans-regular.ttf",
                       "crates/engine/src/input/events.rs","crates/engine/src/text/backend.rs",
                       "crates/engine/src/physics/runtime/mod.rs","crates/engine/src/physics/runtime/schedule.rs","crates/engine/tests/physics_prediction_executor.rs",
                       "crates/engine/src/ui/geometry.rs","crates/engine/src/ui/paint.rs",
                       "crates/engine/src/physics/prediction.rs","crates/engine/src/physics/transaction.rs",
                       "sandbox/tools/capture_native_input.py","sandbox/tools/capture_physics_parallel.py",
                       "experiments/native-viewport/capture.py","investigations/011f1/native.py",
                       "benchmark/verify_native_input.py","benchmark/physics_parallel_execution.py",
                       "benchmark/validate_physics_parallel_solver.py","benchmark/physics_ccd_scalability.py",
                       "benchmark/physics_parallel_solver.py","tools/archive_physics_parallel_solver.py")
    archive.main()
