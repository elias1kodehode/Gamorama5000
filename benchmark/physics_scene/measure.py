"""Run nine bounded Windows authored-scene construction benchmark launches."""
import argparse
import csv
import hashlib
import json
import subprocess
from datetime import datetime, timezone
from pathlib import Path
from statistics import median

EXE = Path("target/release/examples/physics_scene_load.exe")
BUILD = "cargo build --offline --locked --release -p gamorama5000-sandbox --features profiling --example physics_scene_load"
COUNTS = (18, 1000, 10000)
def parse(path, size):
    with path.open(encoding="utf-8", newline="") as file:
        case, columns, *data, end = csv.reader(file)
    assert case[:2] == ["case", str(size)] and int(case[2]) > 0
    assert columns[0] == "columns" and end == ["complete"] and len(data) == 10
    samples = []
    for trial, line in enumerate(data, 1):
        assert line[0] == "sample"
        row = dict(zip(columns[1:], line[1:], strict=True))
        phase = "cold" if trial == 1 else "warmup" if trial <= 4 else "measured"
        assert row.pop("phase") == phase
        row = {key: int(value) for key, value in row.items()}
        bodies, colliders = (17, 16) if size == 18 else (size, size)
        assert row["trial"] == trial and row["entities"] == size
        assert (row["bodies"], row["colliders"], row["associations"]) == (bodies, colliders, bodies)
        assert sum(row[k] for k in ("ecs_ns", "physics_ns", "association_ns")) <= row["staged_ns"]
        row["parse_and_stage_ns"] = row["parse_ns"] + row["staged_ns"]
        samples.append(dict(phase=phase, input_bytes=int(case[2]), **row))
    return samples


def write(path, rows):
    with path.open("w", encoding="utf-8", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)


def utc():
    return datetime.now(timezone.utc).isoformat()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--audit", action="store_true")
    args = parser.parse_args()
    root = args.output
    raw = root / "scene-raw"
    manifest = root / "scene-manifest.json"
    asset = root / EXE.name
    plan = [(size, rep + 1) for rep in range(3) for size in COUNTS[rep:] + COUNTS[:rep]]
    if not args.audit and not manifest.exists():
        raw.mkdir(exist_ok=True)
        binary = EXE.read_bytes()
        with asset.open("xb") as file:
            file.write(binary)
        with manifest.open("x", encoding="utf-8") as file:
            json.dump(dict(build=BUILD, sha256=hashlib.sha256(binary).hexdigest(), plan=plan), file, indent=2)
    recorded = json.loads(manifest.read_text(encoding="utf-8"))
    assert recorded["plan"] == [list(case) for case in plan]
    assert recorded["sha256"] == hashlib.sha256(asset.read_bytes()).hexdigest()
    samples, ledger = [], []
    for size, rep in plan:
        path = raw / f"{size}-{rep}.csv"
        record = path.with_suffix(".json")
        if not args.audit and not path.exists() and not record.exists():
            start = utc()
            with path.open("xb") as output:
                process = subprocess.run([str(asset.resolve()), str(size)], stdout=output, stderr=subprocess.STDOUT, timeout=15)
            with record.open("x", encoding="utf-8") as file:
                json.dump(dict(start=start, end=utc(), exit_code=process.returncode,
                               sha256=hashlib.sha256(path.read_bytes()).hexdigest()), file)
        attempt = json.loads(record.read_text(encoding="utf-8"))
        assert attempt["exit_code"] == 0 and attempt["sha256"] == hashlib.sha256(path.read_bytes()).hexdigest()
        run = parse(path, size)
        samples.extend(dict(population=size, rep=rep, **row) for row in run)
        ledger.append(dict(population=size, rep=rep, **attempt))
    aggregate = []
    for size in COUNTS:
        steady = [r for r in samples if r["population"] == size and r["phase"] == "measured"]
        for stage in (k for k in steady[0] if k.endswith("_ns")):
            medians = [median(r[stage] for r in steady if r["rep"] == rep) for rep in range(1, 4)]
            aggregate.append(dict(population=size, stage=stage, observations=len(steady), median_ns=median(medians),
                                  min_launch_median_ns=min(medians), max_launch_median_ns=max(medians)))
    outputs = [("scene-samples.csv", samples),
               ("scene-summary.csv", aggregate), ("scene-attempts.csv", ledger)]
    for name, rows in outputs:
        if args.audit:
            with (root / name).open(encoding="utf-8", newline="") as file:
                assert list(csv.DictReader(file)) == [{k: str(v) for k, v in row.items()} for row in rows]
        else:
            write(root / name, rows)
    print(f"{len(ledger)} launches, {len(samples)} checked fresh builds, {sum(r['phase']=='measured' for r in samples)} measured builds")


if __name__ == "__main__":
    main()
