"""Compile and benchmark the unchanged viewport and camera sources without Cargo."""
import argparse
import csv
import hashlib
import json
import math
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile

HARNESS = Path(__file__).with_name("main.rs")
SOURCE = Path("crates/engine/src")
FILES = ("transform.rs", "viewport.rs", "viewport/tests.rs")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path, help="fresh output directory")
    args = parser.parse_args()
    out = args.evidence
    out.mkdir(parents=True, exist_ok=False)
    work = Path("target/011b-isolated")
    work.mkdir(parents=True, exist_ok=True)
    scratch = Path(tempfile.mkdtemp(dir=work)).resolve()
    result = {"commands": [], "source": {}}

    def run(label, *args):
        command = list(map(str, args))
        proc = subprocess.run(command, capture_output=True)
        result["commands"].append({"name": label, "command": command, "exit": proc.returncode})
        (out / f"{label}.log").write_bytes(proc.stdout + proc.stderr)
        (out / "manifest.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        proc.check_returncode()
        return proc.stdout

    for name in FILES:
        dest = scratch / name
        dest.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(SOURCE / name, dest)
        checksum = sha(SOURCE / name)
        assert checksum == sha(dest)
        result["source"][name] = checksum
    shutil.copyfile(HARNESS, scratch / "main.rs")
    result["harness_sha256"] = sha(HARNESS)
    root = scratch / "main.rs"
    tests = scratch / "isolated-tests.exe"
    bench = scratch / "isolated-bench.exe"
    common = ["--edition", "2024", "-D", "warnings", root]
    run("toolchain", "rustc", "-vV")
    run("hardware", "reg", "query", r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0", "/v",
        "ProcessorNameString")
    run("format", "rustfmt", "--edition", "2024", "--check", root)
    run("compile-tests", "rustc", *common, "--test", "-o", tests)
    run("tests", tests, "--test-threads=1")
    for label, flags in (("normal", ()), ("tests", ("--test",))):
        run(f"clippy-{label}", "clippy-driver", *common, *flags, "--emit=metadata",
            "-o", scratch / f"{label}.rmeta")
    run("compile-optimized", "rustc", *common, "-C", "opt-level=3", "-o", bench)
    raw = run("benchmark", bench)
    (out / "samples.csv").write_bytes(raw)
    rows = list(csv.DictReader(raw.decode().splitlines()))
    assert len(rows) == 3 * 3 * 51
    with (out / "summary.csv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["stage", "batches", "operations", "mean_ns", "median_ns", "p95_ns"])
        for stage in ("construct", "project", "pick"):
            subset = [r for r in rows if r["stage"] == stage]
            durations = sorted(int(r["elapsed_ns"]) / int(r["operations"]) for r in subset)
            writer.writerow([stage, len(subset), sum(int(r["operations"]) for r in subset),
                             statistics.mean(durations), statistics.median(durations),
                             durations[math.ceil(len(durations) * .95) - 1]])


if __name__ == "__main__":
    main()
