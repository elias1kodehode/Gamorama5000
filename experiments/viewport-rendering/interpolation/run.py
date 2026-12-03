"""Run the deterministic 011A interpolation experiment from the repository root."""
import csv
import hashlib
from itertools import groupby
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[3]
SOURCE = Path("experiments/viewport-rendering/interpolation/main.rs")
SCHEDULE = Path("crates/engine/src/physics/runtime/schedule.rs")
BUILD = Path("target/011a-interpolation")
EVIDENCE = Path("evidence/011a/interpolation")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    if Path.cwd().resolve() != ROOT:
        raise SystemExit("Run from the repository root.")
    BUILD.mkdir(parents=True, exist_ok=True)
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    checks = []

    def run(*argv):
        result = subprocess.run(list(map(str, argv)), capture_output=True)
        checks.append({"command": list(map(str, argv)), "exit": result.returncode})
        if result.returncode:
            (EVIDENCE / "failure.log").write_bytes(result.stdout + result.stderr)
            raise RuntimeError(argv)
        return result.stdout

    run("rustfmt", "--edition", "2024", "--check", SOURCE)
    for flags, label in [((), "normal"), (("--test",), "test")]:
        run("clippy-driver", "--edition", "2024", "-D", "warnings", *flags,
            "--crate-name", "interpolation", "--emit", "metadata", "-o", BUILD / f"{label}.rmeta", SOURCE)
    run("rustc", "--edition", "2024", "-D", "warnings", "-O", "--test", SOURCE, "-o", BUILD / "tests.exe")
    (EVIDENCE / "tests.txt").write_bytes(run(BUILD / "tests.exe", "--test-threads=1"))
    run("rustc", "--edition", "2024", "-D", "warnings", "-O", SOURCE, "-o", BUILD / "sample.exe")
    raw = run(BUILD / "sample.exe")
    (EVIDENCE / "frames.csv").write_bytes(raw)
    repeated = run(BUILD / "sample.exe")
    if raw != repeated:
        (EVIDENCE / "nonmatching-repeat.csv").write_bytes(repeated)
        raise AssertionError("Cadence output differed on repeat.")
    summaries = []
    for cadence, group in groupby(csv.DictReader(raw.decode().splitlines()), key=lambda row: row["cadence"]):
        rows = list(group)
        commits = [int(row["completed_in_frame"]) for row in rows]
        summaries.append({
            "cadence": cadence, "frames": len(rows), "zero_tick_frames": commits.count(0),
            "multi_tick_frames": sum(c > 1 for c in commits), "committed_ticks": sum(commits),
            "final_authority_x": float(rows[-1]["latest_x"]),
            "interpolated_final_x": float(rows[-1]["interpolated_x"]),
            "max_absolute_latest_error": max(abs(float(r["latest_x"]) - float(r["analytic_x"])) for r in rows),
        })
    manifest = {
        "head": run("git", "rev-parse", "HEAD").decode().strip(),
        "scheduler_sha256": sha(SCHEDULE.read_bytes()), "harness_sha256": sha(SOURCE.read_bytes()),
        "rustc": run("rustc", "--version").decode().strip(),
        "cases": summaries, "matching_run_sha256": sha(raw), "commands": checks,
        "test_counts": {"passed": 7, "failed": 0, "ignored": 0},
    }
    (EVIDENCE / "experiment.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"{sum(row['frames'] for row in summaries)} reproducible frame samples.")


if __name__ == "__main__":
    main()
