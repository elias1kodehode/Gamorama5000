"""Build and verify the native input assignment's rolling review archive."""

from pathlib import Path

import archive_physics_parallel_solver as archive


if __name__ == "__main__":
    archive.BASELINE = "e36c70c530d1da8e19588844f395083261aa35e5"
    archive.EVIDENCE = Path("evidence/native-input-lifecycle")
    archive.ARCHIVE = archive.EVIDENCE/"native-input-lifecycle-review.zip"
    archive.INDEX = archive.EVIDENCE/"archive-manifest.json"
    archive.CONTEXT = (
        "AGENTS.md", "CHECKPOINT.md", "REVIEW.md", "Cargo.toml", "Cargo.lock",
        "crates/engine/Cargo.toml", "sandbox/Cargo.toml", "docs/EVIDENCE.md",
        "crates/engine/src/viewport.rs", "crates/engine/src/presentation.rs",
        "crates/engine/src/presentation/pointer.rs", "crates/engine/src/timing.rs",
        "crates/engine/src/physics/runtime/schedule.rs",
        "benchmark/physics_ccd_scalability.py", "benchmark/physics_parallel_execution.py",
        "benchmark/validate_physics_parallel_solver.py", "benchmark/parallel_platform.py",
        "sandbox/src/presentation_lab/validation.rs", "sandbox/tools/capture_physics_parallel.py",
        "experiments/native-viewport/capture.py", "investigations/011f1/native.py",
        "tools/archive_physics_parallel_solver.py",
    )
    archive.main()
