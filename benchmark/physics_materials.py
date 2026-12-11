"""Build and compare the pinned baseline and current engine on Windows."""

import argparse
import csv
import json
import math
from pathlib import Path
import random
import shutil
import statistics
import subprocess
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parent.parent
BASE = "56d23cb8732c2d17864967dc9050e0e9329aa175"
WORK = ROOT / "target" / "materials-baseline"
OUT = ROOT / "evidence" / "physics-materials-impulses" / "comparative"
EXAMPLE = Path("benchmark/examples/physics_materials.rs")
ADAPTER = EXAMPLE.with_name("physics_materials_support") / "inputs.rs"
RUNS = 12
TICKS = 256
WARM = 32
FIXTURES = ("free", "sparse", "stack", "dense", "bounce")
POLICIES = ("minimum", "average", "multiply")


def run(args, log=None):
    if log is None:
        return subprocess.check_output(args, cwd=ROOT)
    with log.open("wb") as stream:
        subprocess.run(args, cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT, check=True)


def build():
    WORK.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    baseline = WORK / BASE
    if not (baseline / "Cargo.lock").is_file():
        archive = WORK / f"{BASE}.zip"
        run(["git", "archive", "--format=zip", f"--output={archive}", BASE])
        with ZipFile(archive) as bundle:
            bundle.extractall(baseline)
    shutil.copyfile(ROOT / EXAMPLE, baseline / EXAMPLE)
    (baseline / ADAPTER).parent.mkdir(exist_ok=True)
    shutil.copyfile(ROOT / ADAPTER.with_name("baseline.rs"), baseline / ADAPTER)
    binaries = {}
    for variant, source, target in [
        ("baseline", baseline, WORK / "cargo"),
        ("candidate", ROOT, ROOT / "target/materials-candidate"),
    ]:
        run([
            "cargo", "build", "--offline", "--locked", "--release",
            "--example", "physics_materials", "-p", "gamorama5000-benchmark",
            "--manifest-path", str(source / "Cargo.toml"), "--target-dir", str(target),
        ], OUT / f"build-{variant}.log")
        binary = WORK / f"{variant}.exe"
        shutil.copyfile(target / "release/examples/physics_materials.exe", binary)
        binaries[variant] = binary
    return binaries


def summarize(values):
    ordered = sorted(values)
    return {
        "mean": round(statistics.mean(ordered)),
        **{f"p{n}": ordered[math.ceil(n / 100 * len(ordered)) - 1] for n in (50, 95, 99)},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--build-only", action="store_true")
    mode.add_argument("--measure-only", action="store_true")
    args = parser.parse_args()
    binaries = {variant: WORK / f"{variant}.exe" for variant in ("baseline", "candidate")}
    if not args.measure_only:
        binaries = build()
    if args.build_only:
        return
    # Check the policy entry point before labeling or writing any replay data.
    run([binaries["candidate"], "bounce", "minimum", "1", "replay"])
    replay = OUT / "replay"
    replay.mkdir(exist_ok=True)
    replay_checks = {}
    for fixture, mode in [(f, "default") for f in FIXTURES] + [
        ("free", "impulse"), ("free", "point")
    ]:
        observations = {}
        for variant, binary in binaries.items():
            data = run([binary, fixture, mode, "600", "replay"])
            (replay / f"{variant}-{fixture}-{mode}.csv").write_bytes(data)
            observations[variant] = data
        assert observations["baseline"] == observations["candidate"], (fixture, mode)
        replay_checks[f"{fixture}/{mode}"] = observations["candidate"].splitlines()[-1].decode()
    for mode in POLICIES:
        binary = binaries["candidate"]
        data = run([binary, "bounce", mode, "600", "replay"])
        assert data == run([binary, "bounce", mode, "600", "replay"]), mode
        (replay / f"candidate-bounce-{mode}.csv").write_bytes(data)
        replay_checks[f"bounce/{mode}"] = data.splitlines()[-1].decode()
    (OUT / "replay-summary.json").write_text(json.dumps(replay_checks, indent=2) + "\n")

    cases = [(v, f, "default") for v in binaries for f in FIXTURES]
    cases += [("candidate", f, p) for f in ("dense", "bounce") for p in POLICIES]
    cases += [(v, "free", p) for v in binaries for p in ("impulse", "point")]
    results = {case: [] for case in cases}
    order = random.Random(51000)
    with (OUT / "timings.csv").open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["run", "variant", "fixture", "mode", "tick", "step_ns",
                         "input_ns", "physical", "points", "prepare_ns"])
        for repetition in range(RUNS):
            order.shuffle(cases)
            for case in cases:
                variant, fixture, mode = case
                data = run([binaries[variant], fixture, mode, str(TICKS), "timing"])
                rows = list(csv.reader(data.decode().splitlines()))[1:]
                assert len(rows) == TICKS and int(rows[-1][0]) == TICKS
                writer.writerows([repetition, *case, *row] for row in rows)
                results[case].extend(tuple(map(int, row)) for row in rows[WARM:])
            stream.flush()
    summary = {}
    for case, rows in sorted(results.items()):
        _, step, inputs, physical, points, prepare = zip(*rows)
        summary["/".join(case)] = dict(
            samples=len(rows), step_ns=summarize(step), input_ns=summarize(inputs),
            prepare_ns=summarize(prepare), mean_physical=round(statistics.mean(physical), 2),
            mean_points=round(statistics.mean(points), 2))
    (OUT / "timings-summary.json").write_text(json.dumps(summary, indent=2) + "\n")


if __name__ == "__main__":
    main()
