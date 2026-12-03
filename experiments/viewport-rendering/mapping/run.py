"""Reproduce the standalone 011A A/D experiments using the installed Rust toolchain."""
import argparse
from collections import Counter
import csv
from hashlib import sha256
import json
import math
from pathlib import Path
import platform
import re
import statistics
import subprocess
import tempfile

SOURCE = Path("experiments/viewport-rendering/mapping")


def percentile(values, proportion):
    return sorted(values)[math.ceil(proportion * len(values)) - 1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path, help="fresh evidence directory")
    out = parser.parse_args().evidence
    out.mkdir(parents=True, exist_ok=False)
    scratch_root = Path("target/011a-mapping")
    scratch_root.mkdir(parents=True, exist_ok=True)
    scratch = Path(tempfile.mkdtemp(dir=scratch_root)).resolve()
    manifest = {"source_revision": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
                "platform": platform.platform(), "commands": []}
    manifest["files"] = {str(p): sha256(p.read_bytes()).hexdigest() for p in
                         [SOURCE / "main.rs", SOURCE / "trials.rs", SOURCE / "run.py",
                          Path("crates/engine/src/transform.rs")]}

    def save():
        (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")

    def run(name, arguments, *, stdin=None, large_output=None):
        entry = {"operation": name, "command": list(map(str, arguments))}
        manifest["commands"].append(entry)
        save()
        dest = large_output or out / (name + ".log")
        with dest.open("wb") as output:
            proc = subprocess.run(arguments, input=stdin, stdout=output, stderr=subprocess.PIPE)
        entry["exit"] = proc.returncode
        entry["stdout_sha256"] = sha256(dest.read_bytes()).hexdigest()
        if proc.stderr:
            (out / (name + ".stderr.log")).write_bytes(proc.stderr)
        save()
        if proc.returncode:
            raise RuntimeError(f"{name} exited {proc.returncode}; see {out}")
        return dest

    run("rustc-version", ["rustc", "--version", "--verbose"])
    run("clippy-version", ["clippy-driver", "--version"])
    if platform.system() == "Windows":
        run("cpu-model", ["reg", "query", r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
                          "/v", "ProcessorNameString"])
    for name in ["main.rs", "trials.rs"]:
        source = (SOURCE / name).read_bytes()
        rendered = run("fmt-" + name, ["rustfmt", "--emit", "stdout", "--edition", "2024"],
                       stdin=source, large_output=scratch / ("formatted-" + name))
        if rendered.read_bytes().replace(b"\r\n", b"\n") != source.replace(b"\r\n", b"\n"):
            raise ValueError(f"Formatting mismatch for {name}")

    compile_args = ["--edition", "2024", "-D", "warnings", str(SOURCE / "main.rs")]
    suffix = ".exe" if platform.system() == "Windows" else ""
    for mode, extra in (("bin", []), ("test", ["--test"])):
        run("clippy-" + mode, ["clippy-driver", *compile_args, *extra, "--emit=metadata",
                              "-o", str(scratch / (mode + ".rmeta"))])
    tests = scratch / ("tests" + suffix)
    binary = scratch / ("mapping" + suffix)
    run("compile-tests", ["rustc", *compile_args, "--test", "-o", str(tests)])
    results = run("unit-tests", [str(tests), "--test-threads=1"]).read_text()
    match = re.search(r"(\d+) passed; (\d+) failed; (\d+) ignored", results)
    manifest["unit_tests"] = dict(zip(("passed", "failed", "ignored"), map(int, match.groups())))
    run("compile-release", ["rustc", *compile_args, "-C", "opt-level=3", "-o", str(binary)])
    matrix = run("matrix", [str(binary), "matrix"], large_output=out / "matrix.csv")
    replay = run("matrix-replay", [str(binary), "matrix"], large_output=scratch / "replay.csv")
    if matrix.read_bytes() != replay.read_bytes():
        raise ValueError("Matrix replay differs")
    with matrix.open(newline="") as stream:
        rows = list(csv.DictReader(stream))
    accepted = [row for row in rows if row["status"] == "pass"]
    manifest["matrix"] = {"cases": len(rows), "valid_mappings": len(accepted),
                          "expected_rejections": dict(Counter(r["status"] for r in rows if r["status"] != "pass")),
                          "failed": 0, "ignored": 0, "interior_samples": len(accepted) * 16, "max_errors": {
                              k: max(float(row[k]) for row in accepted) for k in
                              ("max_world_error", "max_target_to_physical_error", "max_logical_error")}}
    bench = run("bench", [str(binary), "bench"], large_output=out / "cpu-batches.csv")
    save()
    with bench.open(newline="") as stream:
        rows = list(csv.DictReader(stream))
    assert len(rows) == 306
    with (out / "cpu-summary.csv").open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["stage", "repeat", "batches", "mean_ns_per_op", "median_ns_per_op", "p95_ns_per_op",
                         "p99_ns_per_op", "min_ns_per_op", "max_ns_per_op"])
        for stage in ("prepare", "cursor_to_world"):
            for repeat in ("0", "1", "2", "all"):
                subset = [r for r in rows if r["stage"] == stage and
                          (repeat == "all" or r["repetition"] == repeat)]
                values = [int(r["elapsed_ns"]) / int(r["operations"]) for r in subset]
                assert len(values) == (153 if repeat == "all" else 51)
                writer.writerow([stage, repeat, len(values), statistics.mean(values), statistics.median(values),
                                 percentile(values, 0.95), percentile(values, 0.99), min(values), max(values)])
    print(json.dumps({"unit_tests": manifest["unit_tests"], "matrix": manifest["matrix"]}))


if __name__ == "__main__":
    main()
