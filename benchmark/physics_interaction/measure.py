"""Run or audit the bounded Windows event and query benchmark campaign."""
import argparse
import csv
import hashlib
import json
import subprocess
from datetime import datetime, timezone
from pathlib import Path
from statistics import median

EXE = Path("target/release/examples/physics_interaction.exe")
BUILD = "cargo build --offline --locked --release -p gamorama5000-benchmark --example physics_interaction"
CASES = [("interactive", 8)] + [(name,size) for name in ("sparse","persistent","churn") for size in (1000,10000)] + [("queries",size) for size in (8,1000,10000)]
STAGES = ("dirty-point", "point-hit", "point-miss", "region-all", "ray-closest", "ray-all", "ray-miss")


def parse(path, kind, size):
    with path.open(encoding="utf-8", newline="") as file:
        case, columns, *data, end = csv.reader(file)
    stages = STAGES if kind == "queries" else ("events",)
    assert case == ["case", kind, str(size)]
    assert columns[0] == "columns" and end == ["complete"] and len(data) == 10*len(stages)
    samples = []
    for i, line in enumerate(data):
        trial = i//len(stages)+1
        assert line[0] == "sample"
        row = dict(zip(columns[1:], line[1:], strict=True))
        phase = "cold" if trial == 1 else "warmup" if trial <= 4 else "measured"
        assert row.pop("phase") == phase
        stage = row.pop("stage")
        assert stage == stages[i%len(stages)]
        row = {key:int(value) for key,value in row.items()}
        assert row["trial"] == trial and all(v >= 0 for v in row.values())
        assert row["reserved"] >= row["live"] and row["grew"] in (0,1)
        if kind == "queries":
            assert row["batches"] == row["events"] == row["pairs"] == 0
            if stage != "dirty-point":
                assert row["synchronization_ns"] == 0
            assert row["total_ns"] >= sum(row[k] for k in ("synchronization_ns","traversal_ns","ordering_ns"))
            assert 0 <= row["hits"] <= row["leaves"] <= row["visits"] <= 2*size-1
        else:
            assert row["batches"] == 3
            assert row["visits"] == row["leaves"] == row["hits"] == 0
            assert row["total_ns"] >= row["preparation_ns"] + row["publication_ns"]
        samples.append(dict(phase=phase,stage=stage,**row))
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
    raw = root / "interaction-raw"
    manifest = root / "interaction-manifest.json"
    asset = root / EXE.name
    plan = [(kind, size, rep + 1) for rep in range(3) for kind,size in CASES[rep:] + CASES[:rep]]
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
    for kind, size, rep in plan:
        path = raw / f"{kind}-{size}-{rep}.csv"
        record = path.with_suffix(".json")
        if not args.audit and not path.exists() and not record.exists():
            start = utc()
            with path.open("xb") as output:
                process = subprocess.run([str(asset.resolve()), kind, str(size)], stdout=output, stderr=subprocess.STDOUT, timeout=15)
            with record.open("x", encoding="utf-8") as file:
                json.dump(dict(start=start, end=utc(), exit_code=process.returncode,
                               sha256=hashlib.sha256(path.read_bytes()).hexdigest()), file)
        attempt = json.loads(record.read_text(encoding="utf-8"))
        assert attempt["exit_code"] == 0 and attempt["sha256"] == hashlib.sha256(path.read_bytes()).hexdigest()
        run = parse(path, kind, size)
        samples.extend(dict(kind=kind,population=size, rep=rep, **row) for row in run)
        ledger.append(dict(kind=kind,population=size, rep=rep, **attempt))
    aggregate = []
    for kind,size in CASES:
        groups = STAGES if kind == "queries" else ("events",)
        for stage in groups:
            for phase in ("cold","measured"):
                group = [r for r in samples if (r["kind"],r["population"],r["stage"],r["phase"]) == (kind,size,stage,phase)]
                for metric in (k for k in group[0] if k.endswith("_ns")):
                    medians = [median(r[metric] for r in group if r["rep"] == rep) for rep in range(1,4)]
                    aggregate.append(dict(kind=kind,population=size,stage=stage,phase=phase,metric=metric,observations=len(group),
                                          median_ns=median(medians),min_launch_median_ns=min(medians),max_launch_median_ns=max(medians)))
    outputs = [("interaction-samples.csv", samples),
               ("interaction-summary.csv", aggregate), ("interaction-attempts.csv", ledger)]
    for name, rows in outputs:
        if args.audit:
            with (root / name).open(encoding="utf-8", newline="") as file:
                assert list(csv.DictReader(file)) == [{k: str(v) for k, v in row.items()} for row in rows]
        else:
            write(root / name, rows)
    print(f"{len(ledger)} launches, {len(samples)} audited rows, {sum(r['phase']=='measured' for r in samples)} measured rows")


if __name__ == "__main__":
    main()
