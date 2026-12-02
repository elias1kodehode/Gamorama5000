"""Reproduce the approved combined Kira source diff against the exact upstream crate."""

from difflib import unified_diff
from hashlib import sha256
from pathlib import Path
import subprocess
import tarfile
import tempfile


UPSTREAM_HASH = "92df3bfdb0c2f061c5899695d1c1c8616b427005970f4b7fb129f587435b4644"
LIFECYCLE_HASH = "5d176a3a1b44cf4902bed2102f1f5c68f8e8ea55c3d66cf8421fc1a6998744ea"
HEALTH_HASH = "e56df008a936b042af545c1345beb59433c83b8bb204bedaa8b7c8f002c14445"
HERE = Path(__file__).resolve().parent


def verify(path, expected):
    actual = path.read_bytes()
    if sha256(actual).hexdigest() != expected:
        raise ValueError(f"Unexpected checksum for {path}")
    return actual


def apply(tree, patch):
    subprocess.run(["git", "-c", "core.autocrlf=false", "-c", "core.safecrlf=false", "apply",
                    "--directory=" + tree.relative_to(Path.cwd()).as_posix(), "-"],
                   input=patch.replace(b"\r\n", b"\n"), check=True)


def snapshot(tree):
    sources = {}
    for path in (tree / "src").rglob("*.rs"):
        data = path.read_bytes().replace(b"\r\n", b"\n")
        path.write_bytes(data)
        sources[path.relative_to(tree).as_posix()] = data.decode()
    return sources


def main():
    archive = Path("evidence/010b2/lifecycle/kira-0.12.6.crate")
    verify(archive, UPSTREAM_HASH)
    lifecycle = verify(HERE.parent / "kira-lifecycle/kira-0.12.6-lifecycle.patch", LIFECYCLE_HASH)
    health = verify(HERE / "kira-0.12.6-health-candidate.patch", HEALTH_HASH)
    target = Path("target").resolve()
    if not target.is_relative_to(Path.cwd()):
        raise ValueError("target must resolve inside the workspace")
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="combine-kira-", dir=target) as temporary:
        with tarfile.open(archive) as source:
            source.extractall(temporary, filter="data")
        tree = Path(temporary) / "kira-0.12.6"
        original = snapshot(tree)
        apply(tree, lifecycle)
        apply(tree, health)
        adopted = snapshot(tree)
        if not original.keys() <= adopted.keys():
            raise ValueError("The adopted patch must not delete files")
    hunks = []
    for name, source in sorted(adopted.items()):
        before = original.get(name, "")
        if before != source:
            print(f"{'M' if name in original else 'A'} {name} {sha256(source.encode()).hexdigest()}")
            hunks.extend(unified_diff(before.splitlines(keepends=True), source.splitlines(keepends=True),
                                      fromfile=f"a/{name}" if name in original else "/dev/null", tofile=f"b/{name}"))
    output = HERE / "kira-0.12.6-production.patch"
    combined = "".join(hunks).encode()
    if output.exists() and output.read_bytes() != combined:
        raise ValueError("Combined patch differs from the existing artifact")
    output.write_bytes(combined)
    print(f"Combined SHA-256 {sha256(combined).hexdigest()}")


if __name__ == "__main__":
    main()
