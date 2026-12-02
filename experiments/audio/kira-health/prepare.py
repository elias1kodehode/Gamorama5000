"""Reproduce the isolated Stage A candidate from the frozen production baseline."""

import argparse
import hashlib
import io
from pathlib import Path
import shutil
import subprocess
from zipfile import ZipFile


BASE = "c1989b39e0c577c40c40b28d7740147d27764e42"
PACKAGE = Path("third_party/kira-0.12.6")
APPROVED_PATCH = "experiments/audio/kira-lifecycle/kira-0.12.6-lifecycle.patch"
APPROVED_HASH = "5d176a3a1b44cf4902bed2102f1f5c68f8e8ea55c3d66cf8421fc1a6998744ea"
CHANGED = (
    "src/backend/cpal.rs",
    "src/backend/cpal/desktop.rs",
    "src/backend/cpal/desktop/stream_health.rs",
    "src/backend/cpal/desktop/stream_manager.rs",
)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="fresh directory under target/")
    parser.add_argument("--baseline-only", action="store_true")
    args = parser.parse_args()
    root = Path.cwd()
    target = (root / "target").resolve()
    output = args.output.resolve()
    if output == target or not output.is_relative_to(target) or output.exists():
        parser.error("choose a fresh directory inside target/")
    here = Path(__file__).resolve().parent
    workspace = output / "workspace"
    package = workspace / PACKAGE
    data = subprocess.check_output(["git", "archive", "--format=zip", BASE])
    with ZipFile(io.BytesIO(data)) as snapshot:
        patch = snapshot.read(APPROVED_PATCH)
        if hashlib.sha256(patch).hexdigest() != APPROVED_HASH:
            raise RuntimeError("The baseline history does not contain the approved lifecycle patch")
        snapshot.extractall(workspace)

    # The previous patch contains mixed line endings. Normalize only the
    # touched files in this disposable checkout for the incremental LF patch.
    for name in CHANGED:
        path = package / name
        if path.is_file():
            path.write_bytes(path.read_bytes().replace(b"\r\n", b"\n"))

    if not args.baseline_only:
        command = ["git", "-c", "core.autocrlf=false", "-c", "core.safecrlf=false", "apply",
                   f"--directory={package.relative_to(root).as_posix()}"]
        candidate = here / "kira-0.12.6-health-candidate.patch"
        subprocess.run([*command, "--check", str(candidate)], check=True)
        subprocess.run([*command, str(candidate)], check=True)
        shutil.copyfile(here / "health_tests.rs", output / "health_tests.rs")
        examples = workspace / "crates/engine/examples"
        examples.mkdir(exist_ok=True)
        shutil.copyfile(here / "native_probe.rs", examples / "kira_health.rs")
        shutil.copyfile(workspace / "experiments/audio/kira-lifecycle/probe.rs",
                        examples / "kira_lifecycle_approved.rs")
    print(f"Prepared {workspace.relative_to(root)} from {BASE}")


if __name__ == "__main__":
    main()
