"""Build a diagnostic high-budget engine from the pinned source revision."""

from hashlib import sha256
import difflib
from pathlib import Path
import subprocess
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
REV = "a82cca36d016e8e64752593bfac019090d7d1d4f"
TARGET = ROOT / "target/physics-ccd-scalability"
OUT = ROOT / "evidence/physics-ccd-scalability/reference"
ENGINE = Path("crates/engine/src/physics/simulation/ccd.rs")
HARNESS = Path("benchmark/examples/physics_performance.rs")


def main():
    OUT.mkdir(exist_ok=True, parents=True)
    source = TARGET / "reference-source"
    archive = TARGET / "reference-source.zip"
    subprocess.run(["git", "archive", "--format=zip", "-o", str(archive), REV], cwd=ROOT, check=True)
    with ZipFile(archive) as bundle:
        bundle.extractall(source)
    before = (source / ENGINE).read_text(encoding="utf-8")
    after = before.replace("const MAX_ADVANCES: u8 = 32;", "const MAX_ADVANCES: u8 = u8::MAX;")
    after = after.replace("max_advances: 16,", "max_advances: u8::MAX,")
    assert before != after and after.count("u8::MAX") == before.count("u8::MAX") + 2
    (source / ENGINE).write_text(after, encoding="utf-8")
    changed = "".join(difflib.unified_diff(before.splitlines(True), after.splitlines(True),
                                          fromfile=str(ENGINE), tofile=str(ENGINE)))
    (OUT / "diagnostic-limit-change.txt").write_text(changed, encoding="utf-8")
    original = (source / HARNESS).read_text(encoding="utf-8")
    patched = original.replace("    for i in 0..ticks + 40 {",
        '    let warm = if std::env::var_os("GAMORAMA_CCD_RECORD_WARM").is_some() { 0 } else { 40 };\n'
        "    for i in 0..ticks + 40 {", 1)
    patched = patched.replace("if i < 40 {", "if i < warm {", 1)
    patched = patched.replace("i - 40,", "i - warm,", 2)
    assert patched.count("i - warm,") == 2
    (source / HARNESS).write_text(patched, encoding="utf-8")
    (OUT / "reference-harness-change.txt").write_text(
        "".join(difflib.unified_diff(original.splitlines(True), patched.splitlines(True),
                                     fromfile=str(HARNESS), tofile=str(HARNESS))), encoding="utf-8")
    build = TARGET / "reference-build"
    command = ["cargo", "build", "--offline", "--locked", "--release", "--all-features",
               "-p", "gamorama5000-benchmark", "--example", "physics_performance",
               "--manifest-path", str(source / "Cargo.toml"), "--target-dir", str(build)]
    with (OUT / "build.log").open("wb") as log:
        log.write((" ".join(command) + "\n").encode())
        log.flush()
        subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, check=True)
    binary = build / "release/examples/physics_performance.exe"
    (OUT / "binary.txt").write_text(f"{REV}\n{sha256(binary.read_bytes()).hexdigest()}\n",
                                    encoding="utf-8")


if __name__ == "__main__":
    main()

