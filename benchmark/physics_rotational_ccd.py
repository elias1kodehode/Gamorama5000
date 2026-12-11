"""Verify replays and summarize reproducible rotational CCD measurements."""

import argparse
from collections import Counter
import csv
import json
import math
from pathlib import Path
import random
import statistics
import subprocess

from physics_queries_contacts import digest, stats

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target/physics-rotational-ccd"
OUT = ROOT / "evidence/physics-rotational-ccd"
WORKLOADS = ("off", "linear", "large-off", "large-on", "factory", "factory-detail",
             "dynamic", "small-angle", "high-rate", "grazing", "multiple", "mixed", "exhaustion")


def run(*args):
    return subprocess.check_output([str(a) for a in args], cwd=ROOT)


def rows(data):
    return list(csv.DictReader(data.decode("utf-8").splitlines()))


def write(path, value):
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def verify(candidate):
    result = OUT / "candidate"
    result.mkdir(exist_ok=True)
    checks = {}
    matrix = run(candidate / "physics_rotational_ccd.exe", "matrix")
    assert matrix == run(candidate / "physics_rotational_ccd.exe", "matrix")
    (result / "matrix.csv").write_bytes(matrix)
    data = rows(matrix)
    assert len(data) == 768 and all(row["deterministic"] == "true" for row in data)
    assert all(row["miss"] == row["false_positive"] == "false" for row in data)
    rejected = [row for row in data if row["outcome"] != "ok"]
    assert all("velocity outside the admitted domain" in row["outcome"] for row in rejected), rejected
    assert all(row["rollback"] == "true" for row in rejected)
    fields = ("fraction_error", "normal_error", "reference_gap_at_hit", "momentum_error",
              "angular_momentum_error", "energy_error", "angular_samples")
    report = dict(
        cases=len(data), reference=Counter(row["ref_status"] for row in data),
        outcomes=Counter(row["outcome"] for row in data),
        first_impacts=sum(row["observed"] == "true" for row in data),
        atomic_rejections=len(rejected),
        bitwise_repeated_matrix=True,
        max_absolute={key: max(abs(float(r[key])) for r in data if math.isfinite(float(r[key])))
                      for key in fields},
        max_witnessed_geometry={key: max(abs(float(r[key])) for r in data
                                         if r["ref_status"] == "witnessed" and math.isfinite(float(r[key])))
                                for key in ("normal_error", "reference_gap_at_hit")},
        difficult_cases=[{k: r[k] for k in ("hz", "category", "case", "ref_status", "outcome")}
                         for r in data if r["outcome"] != "ok" or r["ref_status"] == "reference_unresolved"],
    )
    write(result / "matrix-summary.json", report)
    cases = [(x, "default") for x in ("free", "bounce", "sparse", "stack", "dense")] + [
        ("bounce", x) for x in ("minimum", "average", "multiply")
    ] + [("free", x) for x in ("impulse", "point")]
    for fixture, mode in cases:
        binary = "physics_materials.exe"
        args = (fixture, mode, "600", "replay")
        base = run(WORK / f"baseline-{binary}", *args)
        final = run(candidate / binary, *args)
        assert base == final and len(final.splitlines()) == 600, (fixture, mode)
        (result / f"{fixture}-{mode}-replay.csv").write_bytes(final)
        checks[f"{fixture}/{mode}"] = final.decode().splitlines()[-1]
    binary = "physics_ccd_observation_replay.exe"
    final = run(candidate / binary)
    assert run(WORK / f"baseline-{binary}") == final and len(final.splitlines()) == 600
    (result / "observations-replay.csv").write_bytes(final)
    checks["observations"] = final.decode().splitlines()[-1]
    binary = "physics_ccd.exe"
    linear = run(candidate / binary, "matrix")
    assert run(WORK / f"baseline-{binary}", "matrix") == linear
    assert len(rows(linear)) == 384
    (result / "translational-matrix.csv").write_bytes(linear)
    write(result / "compatibility.json",
          dict(default_ticks=6600, translational_cases=384, bitwise=True, final_replay_rows=checks))
    write(result / "binaries.json", dict(
        candidate={name: digest(candidate / f"{name}.exe") for name in (
            "physics_ccd", "physics_materials", "physics_rotational_ccd", "physics_ccd_observation_replay")},
        baseline={name: digest(WORK / f"baseline-{name}.exe") for name in (
            "physics_ccd", "physics_materials", "physics_ccd_observation_replay")},
        rustc=run("rustc", "-Vv").decode().splitlines()))


def measure(candidate, preopt, repeats, ticks):
    rng = random.Random(97144)
    cases = [(label, binary, workload) for label, binary in (
        ("preopt", preopt), ("candidate", candidate)
    ) for workload in WORKLOADS]
    cases.append(("candidate", candidate, "advance-limit"))
    gathered = {(label, case): [] for label, _, case in cases}
    columns = rows(run(candidate / "physics_rotational_ccd.exe", "measure", "off", 1))[0]
    with (OUT / "sustained.csv").open("w", newline="", encoding="utf-8") as stream:
        writer = csv.DictWriter(stream, ["trial", "variant", "workload", *columns])
        writer.writeheader()
        for trial in range(repeats):
            rng.shuffle(cases)
            for label, binary, case in cases:
                data = rows(run(binary / "physics_rotational_ccd.exe", "measure", case, ticks))
                assert len(data) == ticks and all(None not in row for row in data)
                writer.writerows(dict(trial=trial, variant=label, workload=case, **row) for row in data)
                gathered[label, case].extend(data)
            stream.flush()
    summaries = {}
    for (label, case), data in sorted(gathered.items()):
        summary = dict(ticks=len(data), outcomes=Counter(row["outcome"] for row in data))
        for field in data[0]:
            if field in ("tick", "outcome"):
                continue
            values = [int(row[field]) for row in data if row[field]]
            if values:
                summary[field] = dict(stats(values), maximum=max(values),
                                      median=statistics.median(values))
        summaries[f"{label}/{case}"] = summary
    write(OUT / "sustained-summary.json", summaries)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    group = p.add_mutually_exclusive_group()
    group.add_argument("--verify-only", action="store_true")
    group.add_argument("--measure-only", action="store_true")
    p.add_argument("--repeats", type=int, default=4)
    p.add_argument("--ticks", type=int, default=300)
    p.add_argument("--candidate", type=Path, default=WORK / "candidate-build/release/examples")
    p.add_argument("--preopt", type=Path, default=WORK / "preopt/release/examples")
    args = p.parse_args()
    if not args.measure_only:
        verify(args.candidate)
    if not args.verify_only:
        measure(args.candidate, args.preopt, args.repeats, args.ticks)


if __name__ == "__main__":
    main()
