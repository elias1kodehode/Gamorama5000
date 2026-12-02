"""Prepare the isolated lifecycle probe from the preserved, exact Kira package."""
import argparse
import hashlib
import io
import shutil
import subprocess
import tarfile
import tomllib
from pathlib import Path
from zipfile import ZipFile

BASELINE = "41802e14928880b7a0dab45730def34564851f50"
KIRA_ARCHIVE_SHA256 = "92df3bfdb0c2f061c5899695d1c1c8616b427005970f4b7fb129f587435b4644"
CHECKPOINT_FILES = {
    "Cargo.lock": "candidate-Cargo.lock",
    "crates/engine/Cargo.toml": "candidate-engine-Cargo.toml",
    "sandbox/Cargo.toml": "candidate-sandbox-Cargo.toml",
}


def packages(lock):
    return {
        (package["name"], package["version"]): package
        for package in tomllib.loads(lock.read_text(encoding="utf-8"))["package"]
    }


def verify_lock(registry_lock, isolated_lock):
    before = packages(registry_lock)
    after = packages(isolated_lock)
    kira = ("kira", "0.12.6")
    if len(before) != 299 or before.keys() != after.keys():
        raise RuntimeError("Isolated resolution changed package identities")
    expected = before.pop(kira)
    actual = after.pop(kira)
    if before != after or {
        field: value for field, value in expected.items() if field not in {"source", "checksum"}
    } != actual:
        raise RuntimeError("Isolated resolution changed more than Kira's source identity")
    if expected["checksum"] != KIRA_ARCHIVE_SHA256:
        raise RuntimeError("Unexpected registry checksum for Kira")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=Path("target/kira-lifecycle-replay"))
    parser.add_argument("--checkpoint", type=Path, default=Path("evidence/010b2"))
    args = parser.parse_args()
    root = Path.cwd()
    output = args.output.resolve()
    target = root / "target"
    if not output.is_relative_to(target) or output == target or output.exists():
        parser.error("--output must be a fresh directory inside target/")
    here = Path(__file__).resolve().parent
    checkpoint = args.checkpoint.resolve()
    archive = checkpoint / "lifecycle/kira-0.12.6.crate"
    if hashlib.sha256(archive.read_bytes()).hexdigest() != KIRA_ARCHIVE_SHA256:
        raise RuntimeError("Kira archive checksum mismatch")
    for file, baseline in CHECKPOINT_FILES.items():
        if (root / file).read_bytes().replace(b"\r\n", b"\n") != (
            checkpoint / baseline
        ).read_bytes().replace(b"\r\n", b"\n"):
            raise RuntimeError(f"Registry workspace differs from the approved checkpoint at {file}")

    vendor = output / "vendor"
    vendor.mkdir(parents=True)
    with tarfile.open(archive) as package:
        package.extractall(vendor, filter="data")
    kira = vendor / "kira-0.12.6"
    patch_args = [
        "git", "-c", "core.safecrlf=false", "apply",
        f"--directory={kira.relative_to(root).as_posix()}",
    ]
    patch = here / "kira-0.12.6-lifecycle.patch"
    subprocess.run([*patch_args, "--check", str(patch)], check=True)
    subprocess.run([*patch_args, str(patch)], check=True)
    for notice in ("LICENSE-MIT", "LICENSE-APACHE"):
        shutil.copyfile(here / notice, kira / notice)

    workspace = output / "workspace"
    base = subprocess.check_output(["git", "archive", "--format=zip", BASELINE])
    with ZipFile(io.BytesIO(base)) as snapshot:
        snapshot.extractall(workspace)
    for file in CHECKPOINT_FILES:
        shutil.copyfile(root / file, workspace / file)
    with (workspace / "Cargo.toml").open("a", encoding="utf-8") as manifest:
        manifest.write('\n[patch.crates-io]\nkira = { path = "../vendor/kira-0.12.6" }\n')
    probe = workspace / "crates/engine/examples/kira_lifecycle.rs"
    probe.parent.mkdir(exist_ok=True)
    shutil.copyfile(here / "probe.rs", probe)
    command = ["cargo", "metadata", "--offline", "--all-features", "--format-version", "1"]
    with (output / "metadata.json").open("wb") as log:
        subprocess.run(command, cwd=workspace, stdout=log, check=True)
    verify_lock(root / "Cargo.lock", workspace / "Cargo.lock")
    print("All 299 package versions and edges match; only the isolated Kira source differs.")


if __name__ == "__main__":
    main()
