"""Reproduce query costs, contact costs and the pre-edit step/replay comparison."""

import argparse
import csv
from hashlib import sha256
import json
import math
from pathlib import Path
import random
import shutil
import statistics
import subprocess
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
BASE = "5e8b08e3bb8d5b5a86bb1473ed5d8cbc6638b835"
WORK = ROOT / "target/physics-queries-contacts"
OUT = ROOT / "evidence/physics-queries-contacts"
FIXTURES = ("free", "sparse", "stack", "dense", "bounce")
EXAMPLES = "gamorama5000-benchmark"
WARM = 32
STEPS = 256
QUERY_WARM = 128
QUERY_COUNT = 1152


def run(command, log=None):
    if log is None:
        return subprocess.check_output(command, cwd=ROOT)
    with log.open("wb") as stream:
        subprocess.run(command, cwd=ROOT, check=True, stdout=stream, stderr=subprocess.STDOUT)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def build_variant(source, target, variant, examples):
    command = ["cargo", "build", "--offline", "--locked", "--release", "-p", EXAMPLES,
               "--manifest-path", str(source / "Cargo.toml"), "--target-dir", str(target)]
    for example in examples:
        command += ["--example", example]
    run(command, OUT / f"build-{variant}-benchmark.log")
    return [target / "release/examples" / f"{example}.exe" for example in examples]


def build(reuse_baseline):
    WORK.mkdir(exist_ok=True, parents=True)
    OUT.mkdir(exist_ok=True, parents=True)
    prior = WORK / "baseline.exe"
    if reuse_baseline:
        expected = (OUT / "baseline/binary-sha256.txt").read_text(encoding="ascii").strip()
        assert digest(prior) == expected.lower()
    else:
        source = WORK / BASE
        if not (source / "Cargo.lock").exists():
            bundle = WORK / f"{BASE}.zip"
            run(["git", "archive", "--format=zip", f"--output={bundle}", BASE])
            with ZipFile(bundle) as archive:
                archive.extractall(source)
        (built,) = build_variant(source, WORK / "baseline-build", "baseline", ("physics_materials",))
        shutil.copyfile(built, prior)
    candidate, query = build_variant(ROOT, WORK / "candidate-build", "candidate",
                                     ("physics_materials", "physics_queries_contacts"))
    shutil.copyfile(candidate, WORK / "candidate.exe")
    shutil.copyfile(query, WORK / "queries.exe")


def replay(binaries):
    directory = OUT / "replay"
    directory.mkdir(exist_ok=True)
    cases = [(f, "default") for f in FIXTURES]
    cases += [("bounce", rule) for rule in ("minimum", "average", "multiply")]
    cases += [("free", impulse) for impulse in ("impulse", "point")]
    report = {}
    for fixture, mode in cases:
        actual = {}
        for variant, binary in binaries.items():
            data = run([binary, fixture, mode, "600", "replay"])
            assert len(data.splitlines()) == 600
            (directory / f"{variant}-{fixture}-{mode}.csv").write_bytes(data)
            actual[variant] = data
        assert actual["baseline"] == actual["candidate"], (fixture, mode)
        name = fixture if mode == "default" else mode
        prior = OUT / "baseline" / f"{name}-replay.csv"
        if prior.is_file():
            assert prior.read_bytes().splitlines() == actual["candidate"].splitlines(), name
        report[f"{fixture}/{mode}"] = actual["candidate"].splitlines()[-1].decode()
    (directory / "summary.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


def stats(values):
    values = sorted(values)
    return dict(mean=round(statistics.mean(values)), **{
        f"p{n}": values[math.ceil(len(values) * n / 100) - 1] for n in (50, 95, 99)
    })


def measure(name, cases, rng, repetitions, warm, expected):
    values = {label: [] for label in cases}
    order = list(cases)
    file = OUT / f"{name}.csv"
    with file.open("w", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream)
        columns = None
        for repeat in range(repetitions):
            rng.shuffle(order)
            for label in order:
                data = run(cases[label])
                reader = csv.DictReader(data.decode().splitlines())
                if columns is None:
                    columns = reader.fieldnames
                    writer.writerow(["run", "case", *columns])
                assert columns == reader.fieldnames
                rows = list(reader)
                assert len(rows) == expected, (name, label, len(rows))
                writer.writerows([repeat, label, *row.values()] for row in rows)
                values[label].extend(rows[warm:])
            stream.flush()
    summary = {}
    for label, rows in sorted(values.items()):
        series = lambda col: [int(row[col]) for row in rows]
        time_col = "step_ns" if name == "default-steps" else "ns"
        summary[label] = dict(samples=len(rows), ns=stats(series(time_col)))
        for col in ("manifolds", "points", "physical", "leaves", "node_visits",
                    "narrow_tests", "geometry_updates", "hits"):
            if col in rows[0]:
                summary[label][f"mean_{col}"] = round(statistics.mean(series(col)), 2)
        for col in ("capacity", "bytes", "reserved_bytes"):
            if col in rows[0]:
                summary[label][f"peak_{col}"] = max(series(col))
        if "sync_ns" in rows[0]:
            summary[label]["sync_ns"] = stats(series("sync_ns"))
    (OUT / f"{name}-summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    tasks = parser.add_mutually_exclusive_group()
    tasks.add_argument("--build-only", action="store_true")
    tasks.add_argument("--measure-only", action="store_true")
    parser.add_argument("--reuse-baseline", action="store_true", help="reuse the verified pre-edit executable")
    args = parser.parse_args()
    if not args.measure_only:
        build(args.reuse_baseline)
    if args.build_only:
        return
    binaries = {variant: WORK / f"{variant}.exe" for variant in ("baseline", "candidate")}
    query = WORK / "queries.exe"
    assert digest(binaries["baseline"]) != digest(binaries["candidate"])
    metadata = dict(baseline=BASE, binaries={k: digest(v) for k, v in binaries.items()},
                    queries=digest(query), rust=run(["rustc", "-Vv"]).decode().splitlines())
    (OUT / "measurement-metadata.json").write_text(json.dumps(metadata, indent=2) + "\n", encoding="utf-8")
    replay(binaries)
    rng = random.Random(78519)
    measure("default-steps", {
        f"{variant}/{fixture}": [binary, fixture, "default", str(STEPS), "timing"]
        for fixture in FIXTURES for variant, binary in binaries.items()
    }, rng, 12, WARM, STEPS)
    measure("detail-steps", {
        mode: [query, "step", mode, str(STEPS)] for mode in ("off", "events", "details")
    }, rng, 12, WARM, STEPS)
    measure("queries", {
        f"{size}/{mode}": [query, "query", size, mode, str(QUERY_COUNT)]
        for size in ("small", "mixed", "sparse", "dense")
        for mode in ("point", "circle", "box", "ray", "all-ray", "circle-cast", "box-cast", "edit-point")
    }, rng, 8, QUERY_WARM, QUERY_COUNT)


if __name__ == "__main__":
    main()
