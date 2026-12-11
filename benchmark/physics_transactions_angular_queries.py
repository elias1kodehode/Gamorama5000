"""Run the angular matrix, pinned compatibility checks and sustained profiles."""

import argparse
from collections import Counter
import csv
from hashlib import sha256
import json
import math
from pathlib import Path
import random
import statistics
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "evidence/physics-transactions-angular-queries"
BASE = ROOT / "target/physics-transactions-angular-queries/baseline"
BIN = ROOT / "target/physics-rotational-ccd/candidate-build/release/examples"
LAB = "physics_transactions_angular_queries"


def run(path, executable, *args):
    return subprocess.check_output([str(path / f"{executable}.exe"), *map(str, args)], cwd=ROOT)


def rows(data):
    return list(csv.DictReader(data.decode().splitlines()))


def save(path, value):
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def verify(candidate):
    directory = OUT / "replay"
    directory.mkdir(exist_ok=True)
    cases = [(f, "default") for f in ("free", "bounce", "sparse", "stack", "dense")]
    cases += [("bounce", mode) for mode in ("minimum", "average", "multiply")]
    cases += [("free", mode) for mode in ("impulse", "point")]
    for f, mode in cases:
        args = (f, mode, 600, "replay")
        expected = run(BASE, "physics_materials", *args)
        result = run(candidate, "physics_materials", *args)
        assert expected == result and len(result.splitlines()) == 600, (f, mode)
        (directory / f"{f}-{mode}.csv").write_bytes(result)
    names = [
        ("physics_ccd", "matrix", "translation", 384),
        ("physics_rotational_ccd", "matrix", "rotation", 768),
        ("physics_sensors_snapshots", "matrix", "linear-sensors", 768),
        ("physics_sensors_snapshots", "prediction", "prediction", 120),
        ("physics_ccd_observation_replay", None, "observations", 600),
    ]
    counts = {}
    for executable, command, label, count in names:
        args = (command,) if command else ()
        before = run(BASE, executable, *args)
        after = run(candidate, executable, *args)
        assert before == after, (executable, command)
        assert (len(rows(after)) if command else len(after.splitlines())) == count
        (directory / f"{label}.csv").write_bytes(after)
        counts[label] = count
        if label == "rotation":
            counts["rotation_inherited_rejections"] = sum(r["outcome"] != "ok" for r in rows(after))
    all_names = {n for n, *_ in names} | {"physics_materials"}
    save(directory / "summary.json", dict(
        default_ticks=6600, bitwise=True, cases=counts,
        hashes={label: {n: sha256((path / f"{n}.exe").read_bytes()).hexdigest() for n in sorted(items)}
                for label, path, items in (("base", BASE, all_names), ("candidate", candidate, all_names | {LAB}))}
    ))
    data = run(candidate, LAB, "matrix")
    assert data == run(candidate, LAB, "matrix")
    (OUT / "angular-matrix.csv").write_bytes(data)
    matrix = rows(data)
    assert len(matrix) == 768
    uncertain = [r for r in matrix if r["gaps"] != "0"]
    rejected = [r for r in matrix if r["rejected"]]
    errors = [r for r in matrix if r["gaps"] == "0" and
              (r["counts_missing"] != "0" or r["counts_extra"] != "0")]
    assert not errors and not rejected
    assert all(r["reference"] == "analytical_tangent" and not r["observed"] for r in uncertain)
    save(OUT / "angular-matrix-summary.json", dict(
        cases=len(matrix), fully_observed=len(matrix) - len(uncertain), rejected=len(rejected),
        mismatches=len(errors), coverage_gaps=len(uncertain), families=Counter(r["reference"] for r in matrix),
        max_fraction_error=max(float(r["timing_error"]) for r in matrix
                               if r["gaps"] == "0" and math.isfinite(float(r["timing_error"]))),
        difficult=[{k: r[k] for k in ("hz", "family", "case", "reference", "gaps", "angular_samples")}
                   for r in uncertain]))


def stats(values):
    v = sorted(values)
    return dict(mean=statistics.mean(v), median=statistics.median(v),
                p95=v[math.ceil(len(v) * .95) - 1],
                p99=v[math.ceil(len(v) * .99) - 1], maximum=v[-1])


def measure(candidate):
    directory = OUT / "timings"
    directory.mkdir(exist_ok=True)
    sets = {
        "edits": ("individual", "individual-velocity", "velocity", "material", "active", "geometry", "multi", "clearance",
                  "large-clearance", "rejected"),
        "queries": ("single", "large", "dense", "small-angle", "clear", "tangent", "budget"),
        "sensors": ("off", "clear", "single", "full", "multi-revolution", "dense", "details", "ccd", "budget"),
    }
    cases = [(mode, name) for mode, names in sets.items() for name in names]
    gathered = {f"{mode}/{name}": [] for mode, name in cases}
    rng = random.Random(1605)
    for trial in range(4):
        rng.shuffle(cases)
        for mode, name in cases:
            size = 240
            raw = run(candidate, LAB, mode, name, size)
            (directory / f"{mode}-{name}-{trial}.csv").write_bytes(raw)
            entries = rows(raw)
            assert len(entries) == size and all(None not in r for r in entries)
            gathered[f"{mode}/{name}"].extend(entries)
    summary = {}
    for label, data in sorted(gathered.items()):
        metrics = {"records": len(data)}
        for column in data[0]:
            if column == "trial":
                continue
            values = [r[column] for r in data]
            metrics[column] = stats(map(int, values)) if all(v.isdecimal() for v in values) else Counter(values)
        summary[label] = metrics
    default_cases = [(fixture, label, binary) for fixture in ("free", "bounce", "sparse", "stack", "dense")
                     for label, binary in (("baseline", BASE), ("candidate", candidate))]
    recorded = {(f, label): [] for f, label, _ in default_cases}
    for trial in range(4):
        rng.shuffle(default_cases)
        for fixture, label, binary in default_cases:
            data = run(binary, "physics_materials", fixture, "default", 260, "timing")
            (directory / f"default-{fixture}-{label}-{trial}.csv").write_bytes(data)
            recorded[fixture, label].extend(rows(data)[40:])
    for (fixture, label), data in recorded.items():
        summary[f"default/{fixture}/{label}"] = dict(records=len(data), time_ns=stats(int(r["step_ns"]) for r in data))
    save(directory / "summary.json", summary)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    group = p.add_mutually_exclusive_group()
    group.add_argument("--verify-only", action="store_true")
    group.add_argument("--measure-only", action="store_true")
    p.add_argument("--candidate", type=Path, default=BIN)
    args = p.parse_args()
    if not args.measure_only:
        verify(args.candidate)
    if not args.verify_only:
        measure(args.candidate)


if __name__ == "__main__":
    main()
