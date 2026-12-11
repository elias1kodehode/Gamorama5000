"""Run compatibility checks and summarize sensor, snapshot and branching costs."""

import argparse
from collections import Counter
from hashlib import sha256
import csv
import json
import math
from pathlib import Path
import random
import statistics
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "evidence/physics-sensors-snapshots"
BASE = ROOT / "target/physics-sensors-snapshots/baseline"
DEFAULT_BIN = ROOT / "target/physics-rotational-ccd/candidate-build/release/examples"


def run(directory, example, *args):
    return subprocess.check_output([str(directory / f"{example}.exe"), *map(str, args)], cwd=ROOT)


def stats(values):
    v = sorted(values)
    return dict(mean=statistics.mean(v), median=statistics.median(v),
                p95=v[math.ceil(len(v) * 0.95) - 1], p99=v[math.ceil(len(v) * 0.99) - 1],
                maximum=v[-1])


def rows(data):
    return list(csv.DictReader(data.decode().splitlines()))


def write(path, data):
    path.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def verify(candidate):
    target = OUT / "compatibility"
    target.mkdir(exist_ok=True)
    workload = [(name, "default") for name in ("free", "bounce", "sparse", "stack", "dense")]
    workload += [("bounce", policy) for policy in ("minimum", "average", "multiply")]
    workload += [("free", argument) for argument in ("impulse", "point")]
    records = []
    for name, mode in workload:
        args = (name, mode, 600, "replay")
        final = run(candidate, "physics_materials", *args)
        assert final == run(BASE, "physics_materials", *args), (name, mode)
        assert len(final.splitlines()) == 600
        (target / f"{name}-{mode}.csv").write_bytes(final)
        records.append([name, mode])
    final = run(candidate, "physics_ccd_observation_replay")
    assert len(final.splitlines()) == 600
    assert final == run(BASE, "physics_ccd_observation_replay")
    (target / "observations.csv").write_bytes(final)
    existing = {}
    for name, expected in [("physics_ccd", 384), ("physics_rotational_ccd", 768)]:
        result = run(candidate, name, "matrix")
        assert result == run(BASE, name, "matrix"), name
        data = rows(result)
        assert len(data) == expected
        existing[name] = {"cases": len(data), "status": Counter(r.get("outcome", r.get("status")) for r in data)}
        (target / f"{name}.csv").write_bytes(result)
    binary_names = ["physics_ccd", "physics_rotational_ccd", "physics_materials", "physics_ccd_observation_replay"]
    write(target / "summary.json", dict(default_ticks=6600, bitwise=True, cases=records, matrices=existing,
          binaries={label: {n: sha256((directory / f"{n}.exe").read_bytes()).hexdigest()
                            for n in names}
                    for label, directory, names in (("baseline", BASE, binary_names),
                                                    ("candidate", candidate, [*binary_names, "physics_sensors_snapshots"]))}))
    result = run(candidate, "physics_sensors_snapshots", "matrix")
    assert result == run(candidate, "physics_sensors_snapshots", "matrix")
    (OUT / "sensor-matrix.csv").write_bytes(result)
    data = rows(result)
    parse = lambda cell: [token.split("@") for token in cell.split("|") if token]
    misses = 0
    false = 0
    max_error = 0.0
    for row in data:
        expected = parse(row["expected"])
        observed = parse(row["actual"])
        if row["rejected"]:
            continue
        misses += sum((Counter(k for k, _ in expected) - Counter(k for k, _ in observed)).values())
        false += sum((Counter(k for k, _ in observed) - Counter(k for k, _ in expected)).values())
        assert [k for k, _ in expected] == [k for k, _ in observed], row
        for key in ("entry_error", "exit_error"):
            if row[key] != "NaN":
                max_error = max(max_error, float(row[key]))
    rejected = [row for row in data if row["rejected"]]
    assert len(data) == 768 and not (misses or false or rejected)
    write(OUT / "sensor-matrix-summary.json", dict(
        cases=len(data), missed=misses, false=false, rejected=len(rejected), timing_error=max_error,
        event_counts=dict(Counter(len(parse(row["actual"])) for row in data))))
    prediction = run(candidate, "physics_sensors_snapshots", "prediction")
    predicted = rows(prediction)
    assert len(predicted) == 120 and all(r["prediction"] == r["actual"] != r["changed"] for r in predicted)
    (OUT / "hypothetical.csv").write_bytes(prediction)


def measure(candidate):
    tasks = [
        ("snapshots", ("empty", "small", "mixed", "large", "stack", "machines"), 120),
        ("sensors", ("off", "clear", "transient", "moving", "heavy", "ccd"), 400),
        ("prediction-cost", ("single", "factory", "long", "live", "several"), 24),
    ]
    rng = random.Random(2801)
    output = OUT / "timings"
    output.mkdir(exist_ok=True)
    summary = {}
    for mode, modes, reps in tasks:
        variants = list(modes)
        recorded = {case: [] for case in variants}
        for trial in range(4):
            rng.shuffle(variants)
            for variant in variants:
                result = run(candidate, "physics_sensors_snapshots", mode, variant, reps)
                (output / f"{mode}-{variant}-{trial}.csv").write_bytes(result)
                data = rows(result)
                assert len(data) == reps and all(None not in row for row in data)
                recorded[variant].extend(data)
        for case, data in recorded.items():
            summary[f"{mode}/{case}"] = dict(samples=len(data), **{
                field: stats(int(row[field]) for row in data) for field in data[0] if field != "trial"
            })
    workload = [(fixture, name, directory) for fixture in ("free", "bounce", "sparse", "stack", "dense")
                for name, directory in (("baseline", BASE), ("candidate", candidate))]
    recorded = {(fixture, name): [] for fixture, name, _ in workload}
    for trial in range(6):
        rng.shuffle(workload)
        for fixture, name, directory in workload:
            result = run(directory, "physics_materials", fixture, "default", 320, "timing")
            (output / f"default-{fixture}-{name}-{trial}.csv").write_bytes(result)
            recorded[fixture, name].extend(rows(result)[40:])
    for (fixture, name), data in recorded.items():
        summary[f"default/{fixture}/{name}"] = dict(samples=len(data), step_ns=stats(int(r["step_ns"]) for r in data))
    write(output / "summary.json", summary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mutually_exclusive = parser.add_mutually_exclusive_group()
    mutually_exclusive.add_argument("--verify-only", action="store_true")
    mutually_exclusive.add_argument("--measure-only", action="store_true")
    parser.add_argument("--candidate", type=Path, default=DEFAULT_BIN)
    args = parser.parse_args()
    if not args.measure_only:
        verify(args.candidate)
    if not args.verify_only:
        measure(args.candidate)


if __name__ == "__main__":
    main()
