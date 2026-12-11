"""Reproduce CCD analytical, baseline replay and sustained timing evidence."""

import argparse
import csv
import json
from pathlib import Path
import random
import shutil
import statistics
from zipfile import ZipFile

from physics_queries_contacts import FIXTURES, digest, run, stats

ROOT = Path(__file__).resolve().parents[1]
BASE = "64b6ab3913017c90e4c7df9aa31b4802e74a9d99"
WORK = ROOT / "target/physics-ccd"
OUT = ROOT / "evidence/physics-ccd"
REPLAY = "physics_ccd_observation_replay"
TICKS = 256
WARM = 32


def build(source, target, variant, examples):
    command = ["cargo", "build", "--offline", "--locked", "--release",
               "-p", "gamorama5000-benchmark", "--manifest-path", str(source / "Cargo.toml"),
               "--target-dir", str(target)]
    for example in examples:
        command += ["--example", example]
    run(command, OUT / f"{variant}-bench-build.log")


def prepare(reuse_baseline):
    WORK.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    base = WORK / BASE
    if not (base / "Cargo.lock").is_file():
        bundle = WORK / f"{BASE}.zip"
        run(["git", "archive", "--format=zip", f"--output={bundle}", BASE])
        with ZipFile(bundle) as archive:
            archive.extractall(base)
    common = Path(f"benchmark/examples/{REPLAY}.rs")
    shutil.copyfile(ROOT / common, base / common)
    base_target = WORK / "baseline-build"
    candidate_target = WORK / "candidate-build"
    if reuse_baseline:
        expected = (OUT / "baseline/binary-sha256.txt").read_text(encoding="ascii").strip().lower()
        assert digest(WORK / "baseline.exe") == expected
    baseline_examples = (REPLAY,) if reuse_baseline else (REPLAY, "physics_materials")
    build(base, base_target, "baseline", baseline_examples)
    build(ROOT, candidate_target, "candidate", (REPLAY, "physics_materials", "physics_ccd"))
    if not reuse_baseline:
        shutil.copyfile(base_target / "release/examples/physics_materials.exe", WORK / "baseline.exe")
    for variant, target in (("baseline", base_target), ("candidate", candidate_target)):
        shutil.copyfile(target / f"release/examples/{REPLAY}.exe", WORK / f"{variant}-observations.exe")
    shutil.copyfile(candidate_target / "release/examples/physics_materials.exe", WORK / "candidate.exe")
    shutil.copyfile(candidate_target / "release/examples/physics_ccd.exe", WORK / "ccd.exe")


def verify_replay():
    target = OUT / "replay"
    target.mkdir(exist_ok=True)
    cases = [(f, "default") for f in FIXTURES] + [
        ("bounce", rule) for rule in ("minimum", "average", "multiply")
    ] + [("free", impulse) for impulse in ("impulse", "point")]
    checks = {}
    for fixture, mode in [*cases, ("observations", "default")]:
        results = {}
        for variant in ("baseline", "candidate"):
            if fixture == "observations":
                results[variant] = run([WORK / f"{variant}-observations.exe"])
            else:
                results[variant] = run([WORK / f"{variant}.exe", fixture, mode, "600", "replay"])
            (target / f"{variant}-{fixture}-{mode}.csv").write_bytes(results[variant])
        assert results["baseline"] == results["candidate"], (fixture, mode)
        name = fixture if mode == "default" else mode
        before = OUT / "baseline" / f"{name}-replay.csv"
        if before.is_file():
            assert before.read_bytes().splitlines() == results["candidate"].splitlines(), name
        ticks = results["candidate"].splitlines()
        assert len(ticks) == 600
        checks[f"{fixture}/{mode}"] = ticks[-1].decode()
    (target / "summary.json").write_text(json.dumps(checks, indent=2) + "\n", encoding="utf-8")


def verify_matrix(binary):
    raw = run([binary, "matrix"])
    (OUT / "tunneling-matrix.csv").write_bytes(raw)
    rows = list(csv.DictReader(raw.decode().splitlines()))
    errors = [row for row in rows if
              row["status"] != "ok" or row["expected"] != row["detected"]
              or float(row["position_error"]) > 1e-5 or float(row["velocity_error"]) > 1e-5]
    summary = dict(
        cases=len(rows), expected=sum(int(row["expected"]) for row in rows),
        detected=sum(int(row["detected"]) for row in rows),
        discrete_tunnels=sum(int(row["tunnel_discrete"]) for row in rows),
        false_hits=sum(int(row["false_hit"]) for row in rows), failures=errors,
        max_fraction_error=max(float(row["fraction_error"]) for row in rows),
        max_position_error=max(float(row["position_error"]) for row in rows),
        max_velocity_error=max(float(row["velocity_error"]) for row in rows),
    )
    (OUT / "tunneling-summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    assert len(rows) == 384 and not errors, summary


def measure(name, cases, repeats, time_column, rng):
    order = list(cases)
    samples = {case: [] for case in cases}
    with (OUT / f"{name}.csv").open("w", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream)
        columns = None
        for trial in range(repeats):
            rng.shuffle(order)
            for case in order:
                args = cases[case]
                reader = csv.DictReader(run(args).decode().splitlines())
                if columns is None:
                    columns = reader.fieldnames
                    writer.writerow(["trial", "case", *columns])
                assert columns == reader.fieldnames
                rows = list(reader)
                assert len(rows) == TICKS and all(None not in row for row in rows), case
                writer.writerows([trial, case, *row.values()] for row in rows)
                samples[case].extend(rows[WARM:])
            stream.flush()
    summary = {}
    for case, rows in sorted(samples.items()):
        measured = [int(row[time_column]) for row in rows]
        entry = dict(samples=len(rows), ns=stats(measured), max_ns=max(measured))
        for field in rows[0]:
            if field in ("rejected", "sample", "tick", "phase", time_column):
                continue
            if field.endswith("_ns") or field in (
                "visits", "candidates", "toi_tests", "island_checks", "sweeps", "advances",
                "impacts", "rotation", "reserved_bytes",
            ):
                values = [int(row[field]) for row in rows if row[field]]
                if values:
                    entry[field] = dict(mean=round(statistics.mean(values), 2), max=max(values))
        if "rejected" in rows[0]:
            entry["rejections"] = sum(int(row["rejected"]) for row in rows)
        summary[case] = entry
    (OUT / f"{name}-summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--build-only", action="store_true")
    mode.add_argument("--measure-only", action="store_true")
    parser.add_argument("--reuse-baseline", action="store_true")
    args = parser.parse_args()
    if not args.measure_only:
        prepare(args.reuse_baseline)
    if args.build_only:
        return
    info = dict(revision=BASE, binaries={name: digest(WORK / f"{name}.exe") for name in
        ("baseline", "baseline-observations", "candidate", "candidate-observations", "ccd")},
        toolchain=run(["rustc", "-Vv"]).decode().splitlines())
    (OUT / "benchmark-metadata.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")
    verify_replay()
    verify_matrix(WORK / "ccd.exe")
    rng = random.Random(1327847)
    measure("default-steps", {
        f"{v}/{f}": [WORK / f"{v}.exe", f, "default", str(TICKS), "timing"]
        for v in ("baseline", "candidate") for f in FIXTURES
    }, 12, "step_ns", rng)
    measure("ccd-steps", {
        f"{f}/{v}": [WORK / "ccd.exe", "timing", f, v, str(TICKS)]
        for f in ("idle-large", "one-large", "many", "factory", "factory-detail", "rebounds", "reject")
        for v in ("off", "ccd") if f != "reject" or v == "ccd"
    }, 8, "ns", rng)


if __name__ == "__main__":
    main()
