"""Run nine bounded Windows headless integration benchmark launches."""
import argparse
import csv
import hashlib
import json
import subprocess
from datetime import datetime, timezone
from pathlib import Path
from statistics import median

EXE = Path("target/release/examples/physics_runtime.exe")
BUILD = "cargo build --offline --locked --release -p gamorama5000-benchmark --example physics_runtime"
COUNTS = (8, 1000, 10000)
SETUP = ("bodies bind_ns lookup_ns lookups schedule_ns schedules bindings live_bytes reserved_bytes "
         "rows_capacity entities_capacity bodies_capacity grew initial_bytes").split()


def parse(path, count):
    with path.open(encoding="utf-8", newline="") as file:
        setup, columns, *data, end = csv.reader(file)
    assert setup[0] == "setup" and columns[0] == "columns" and end == ["complete"]
    meta = dict(zip(SETUP, map(int, setup[1:]), strict=True))
    assert meta["bodies"] == meta["bindings"] == count and meta["reserved_bytes"] >= meta["live_bytes"]
    assert meta["lookups"] == 40 * count and meta["schedules"] == 100_000
    assert meta["initial_bytes"] == 0 and meta["grew"] == 1
    assert len(data) == 17
    samples = []
    for tick, line in enumerate(data, 1):
        assert line[0] == "sample"
        row = dict(zip(columns[1:], line[1:], strict=True))
        phase = "cold" if tick == 1 else "warmup" if tick <= 7 else "measured"
        assert row.pop("phase") == phase
        row = {key: int(value) for key, value in row.items()}
        assert row["tick"] == tick and row["poses"] == count and row["capacity_grew"] == 0
        assert row["physical"] <= row["rows"] <= 2 * row["physical"] and row["sensor"] == 0
        assert sum(row[k] for k in ("reconcile_ns", "physics_ns", "dispatch_ns", "publish_ns")) <= row["total_ns"]
        row["integration_ns"] = row["total_ns"] - row["physics_ns"]
        samples.append(dict(phase=phase, **row))
    return meta, samples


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
    raw = root / "runtime-raw"
    manifest = root / "runtime-manifest.json"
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
    samples, setup, ledger = [], [], []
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
        meta, run = parse(path, size)
        setup.append(dict(rep=rep, **meta))
        samples.extend(dict(bodies=size, rep=rep, **row) for row in run)
        ledger.append(dict(bodies=size, rep=rep, **attempt))
    aggregate = []
    for size in COUNTS:
        steady = [r for r in samples if r["bodies"] == size and r["phase"] == "measured"]
        for stage in (k for k in steady[0] if k.endswith("_ns")):
            medians = [median(r[stage] for r in steady if r["rep"] == rep) for rep in range(1, 4)]
            aggregate.append(dict(bodies=size, stage=stage, observations=len(steady), median_ns=median(medians),
                                  min_launch_median_ns=min(medians), max_launch_median_ns=max(medians)))
    outputs = [("runtime-samples.csv", samples), ("runtime-setup.csv", setup),
               ("runtime-summary.csv", aggregate), ("runtime-attempts.csv", ledger)]
    for name, rows in outputs:
        if args.audit:
            with (root / name).open(encoding="utf-8", newline="") as file:
                assert list(csv.DictReader(file)) == [{k: str(v) for k, v in row.items()} for row in rows]
        else:
            write(root / name, rows)
    print(f"{len(ledger)} launches, {len(samples)} checked ticks, {sum(r['phase']=='measured' for r in samples)} measured ticks")


if __name__ == "__main__":
    main()
