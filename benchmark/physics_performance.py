"""Reproduce scoped physics profiles and compare deterministic baseline outputs."""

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
OUT = ROOT / "evidence/physics-performance"
BASE = ROOT / "target/physics-performance/baseline"
CANDIDATE = ROOT / "target/physics-rotational-ccd/candidate-build/release/examples"
LAB = "physics_transactions_angular_queries"
NEW = "physics_performance"


def run(directory, executable, *args):
    if directory != BASE and executable == NEW + "_extended":
        executable = NEW
    return subprocess.check_output([str(directory / f"{executable}.exe"), *[str(x) for x in args]], cwd=ROOT)


def rows(data):
    return list(csv.DictReader(data.decode().splitlines()))


def save(path, value):
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def distributions(values):
    v = sorted(values)
    return dict(count=len(v), mean=statistics.mean(v), median=statistics.median(v), stdev=statistics.pstdev(v),
                **{f"p{p}": v[math.ceil(p / 100 * len(v))-1] for p in (90, 95, 99)}, maximum=v[-1])


def workloads():
    cases = {}

    def add(label, program, args, timing, warm=0):
        cases[label] = (program, args, timing, warm)

    for f in ("factory", "factory-detail", "dynamic", "mixed", "large-on", "high-rate", "grazing", "exhaustion", "advance-limit", "linear"):
        add(f"rotation-{f}", "physics_rotational_ccd", ["measure", f, 160], "wall_ns")
    for f in ("factory", "many", "one-large", "rebounds"):
        add(f"translation-{f}", "physics_ccd", ["timing", f, "ccd", 180], "ns", 32)
    for f in ("clear", "single", "full", "multi-revolution", "dense", "details", "ccd", "budget"):
        add(f"sensor-{f}", LAB, ["sensors", f, 200], "time_ns")
    for f in ("single", "large", "dense", "small-angle", "clear", "tangent", "budget"):
        add(f"sweep-{f}", LAB, ["queries", f, 200], "time_ns")
    for f in ("geometry", "material", "multi", "rejected", "large-clearance"):
        add(f"edit-{f}", LAB, ["edits", f, 220], "time_ns")
    for f in ("point", "edit-point", "ray", "box-cast"):
        add(f"index-{f}", "physics_queries_contacts", ["query", "sparse", f, 280], "ns", 50)
    for f in ("large", "mixed", "stack"):
        add(f"snapshot-{f}", "physics_sensors_snapshots", ["snapshots", f, 100], "capture_ns")
    for f in ("single", "factory", "long", "live", "several"):
        add(f"prediction-{f}", "physics_sensors_snapshots", ["prediction-cost", f, 12], "simulation_ns")
    for horizon, branches in [(30, 1), (120, 1), (240, 1), (30, 4)]:
        add(f"prediction-complete-{horizon}-{branches}", NEW + "_extended",
            ["prediction", horizon, branches, 12], "ns")
    for f in ("free", "bounce", "sparse", "stack", "dense"):
        add(f"default-{f}", "physics_materials", [f, "default", 260, "timing"], "step_ns", 40)
    add("indexed-clearance", NEW, ["clearance", 10_000, 200], "ns")
    add("indexed-snapshot", NEW, ["snapshot", 10_000, 100], "ns")
    for hz, count, ratio, mode in [
        (60, 32, 0, "ordinary"), (60, 64, 50, "ordinary"), (120, 128, 50, "ordinary"),
        (120, 128, 15, "ordinary"), (240, 128, 75, "ordinary"),
        (240, 256, 8, "ordinary"), (240, 256, 75, "ordinary"), (240, 256, 100, "dense"),
    ]:
        add(f"factory-{hz}-{count}-{ratio}-{mode}", NEW, ["factory", hz, count, ratio, 180, mode], "step_ns")
    for ratio in (4, 8):
        add(f"factory-240-256-{ratio}-longrun", NEW,
            ["factory", 240, 256, ratio, 1440, "ordinary"], "step_ns")
    return cases


def check_factory(expected, actual):
    fields = ["tick", "digest", "outcome", "impacts", "transitions", "gaps", "bodies"]
    assert len(expected) == len(actual)
    for a, b in zip(expected, actual):
        assert [a[k] for k in fields] == [b[k] for k in fields], (a, b)


def measure(args):
    cases = {n: d for n, d in workloads().items() if not args.match or any(x in n for x in args.match)}
    variants = {"baseline": args.baseline, "candidate": args.candidate} if args.phase == "compare" else {args.phase: args.baseline if args.phase == "baseline" else args.candidate}
    directory = OUT / args.label
    directory.mkdir(parents=True, exist_ok=True)
    gathered = {}
    trials = {}
    rng = random.Random(0x315B241)
    for trial in range(args.trials):
        names = list(cases)
        rng.shuffle(names)
        for name in names:
            program, inputs, _, warm = cases[name]
            order = list(variants)
            if trial % 2:
                order.reverse()
            replay = {}
            for version in order:
                blob = run(variants[version], program, *inputs)
                (directory / f"{name}-{version}-{trial}.csv").write_bytes(blob)
                parsed = rows(blob)
                assert parsed and all(None not in x for x in parsed), (name, version)
                data = parsed[warm:]
                gathered.setdefault((name, version), []).extend(data)
                primary = cases[name][2]
                measured = [int(r[primary]) for r in data if r[primary].isdecimal()]
                trials.setdefault((name, version), []).append(distributions(measured))
                replay[version] = data
            if name.startswith("factory-") and len(replay) == 2:
                check_factory(replay["baseline"], replay["candidate"])
            if name.startswith("prediction-complete-") and len(replay) == 2:
                fields = ("trial", "horizon", "branches", "completed", "digest")
                for a, b in zip(replay["baseline"], replay["candidate"], strict=True):
                    assert [a[k] for k in fields] == [b[k] for k in fields], (a, b)
            if len(replay) == 2:
                fields = ("status", "outcome", "rejected", "changed", "impacts", "transitions", "gaps")
                for a, b in zip(replay["baseline"], replay["candidate"], strict=True):
                    assert [a.get(k) for k in fields] == [b.get(k) for k in fields], (name, a, b)
    summary = {}
    for (name, version), data in sorted(gathered.items()):
        fields = {}
        for key in data[0]:
            if key in ("tick", "trial", "digest"):
                continue
            values = [r[key] for r in data if r[key] != ""]
            if values:
                fields[key] = distributions(list(map(int, values))) if all(x.isdecimal() for x in values) else dict(Counter(values))
        summary[f"{name}/{version}"] = dict(
            records=len(data), primary=cases[name][2], trials=trials[name, version], fields=fields,
        )
    save(directory / "summary.json", summary)


def report(label, supplemental):
    directory = OUT / label
    summary = json.loads((directory / "summary.json").read_text(encoding="utf-8"))
    sources = {key: directory for key in summary}
    for extra in supplemental:
        extra_dir = OUT / extra
        extra_summary = json.loads((extra_dir / "summary.json").read_text(encoding="utf-8"))
        summary.update(extra_summary)
        sources.update({key: extra_dir for key in extra_summary})
    lines = [
        "# Paired physics performance measurements", "",
        "All times are in µs. Each cell lists baseline → candidate. Memory and work cells use medians. "
        "Outcome fields present in the timing CSVs match per row. Factory and extended prediction rows "
        "also match by digest. The reference replay and matrix comparisons are recorded separately.", "",
        "| Workload | Samples each | Mean | Median | P95 | P99 | Max | Median speedup | "
        "Memory bytes | Work per sample | Trial medians |",
        "|---|---:|---:|---:|---:|---:|---:|---:|---|---|---|",
    ]
    for key, old in summary.items():
        if not key.endswith("/baseline"):
            continue
        case = key.removesuffix("/baseline")
        new = summary[case + "/candidate"]
        a, b = (s["fields"][s["primary"]] for s in (old, new))
        pair = lambda x, y: f"{x / 1000:,.2f} → {y / 1000:,.2f}"
        memory = ("bytes", "reserved_bytes", "scratch_bytes", "geometry_bytes", "clone_payload_bytes")
        work = ("impacts", "transitions", "gaps", "angular_samples", "samples", "candidates",
                "checks", "completed", "physical", "bodies")

        def metrics(fields):
            return "; ".join(
                f"{field} {old['fields'][field]['median']:g} → {new['fields'][field]['median']:g}"
                for field in fields if "median" in old["fields"].get(field, {})
                and "median" in new["fields"].get(field, {})
            ) or "—"

        trials = ", ".join(pair(x["median"], y["median"]) for x, y in zip(old["trials"], new["trials"]))
        cells = [
            case, str(old["records"]),
            *(pair(a[n], b[n]) for n in ("mean", "median", "p95", "p99", "maximum")),
            f"{a['median'] / b['median']:.2f}×", metrics(memory), metrics(work), trials,
        ]
        lines.append("| " + " | ".join(cells) + " |")
    lines.extend(["", "## Snapshot and prediction phase medians", "",
                  "| Workload | Phase | Baseline µs | Candidate µs |",
                  "|---|---|---:|---:|"])
    for key, old in summary.items():
        if not key.endswith("/baseline") or not any(x in key for x in ("snapshot", "prediction-complete")):
            continue
        case = key.removesuffix("/baseline")
        new = summary[case + "/candidate"]
        for field, values in old["fields"].items():
            if field.endswith("_ns") and field != old["primary"]:
                lines.append(f"| {case} | {field.removesuffix('_ns')} | "
                             f"{values['median'] / 1000:,.2f} | {new['fields'][field]['median'] / 1000:,.2f} |")
    lines.extend(["", "## Factory completion and 240 Hz budget", "",
                  "The 4.167 ms budget is a common reference across all configurations. "
                  "Utilization below uses all attempted ticks. The committed-only P95 excludes "
                  "attempts the engine rolled back.", "",
                  "| Workload | Committed / attempted | Rejections | Mean budget | P95 budget | "
                  "P99 budget | Max budget | Committed-only P95 µs |",
                  "|---|---:|---:|---:|---:|---:|---:|---:|"])
    for key, new in sorted(summary.items()):
        if not key.startswith("factory-") or not key.endswith("/candidate"):
            continue
        case = key.removesuffix("/candidate")
        done = new["fields"]["outcome"].get("ok", 0)
        attempts = new["records"]
        ns = new["fields"]["step_ns"]
        committed = [int(record["step_ns"])
                     for path in sources[key].glob(f"{case}-candidate-*.csv")
                     for record in rows(path.read_bytes()) if record["outcome"] == "ok"]
        assert done == len(committed)
        percent = [f"{ns[field] * 240 / 10**7:.1f}%" for field in ("mean", "p95", "p99", "maximum")]
        successful_p95 = f"{distributions(committed)['p95'] / 1000:,.2f}" if committed else "—"
        lines.append("| " + " | ".join([case, f"{done} / {attempts}", str(attempts - done),
                                         *percent, successful_p95]) + " |")
    (OUT / "comparative-results.md").write_text("\n".join(lines) + "\n", encoding="utf-8")


def verify(candidate):
    directory = OUT / "replay"
    directory.mkdir(exist_ok=True)
    cases = [(f, "default") for f in ("free", "bounce", "sparse", "stack", "dense")]
    cases += [("bounce", mode) for mode in ("minimum", "average", "multiply")]
    cases += [("free", mode) for mode in ("impulse", "point")]
    for f, mode in cases:
        args = (f, mode, 600, "replay")
        before, after = [run(p, "physics_materials", *args) for p in (BASE, candidate)]
        assert before == after, (f, mode)
        (directory / f"{f}-{mode}.csv").write_bytes(after)
    labs = [
        ("physics_ccd", "matrix", "translation", set()),
        ("physics_rotational_ccd", "matrix", "rotation", {"candidates", "angular_samples"}),
        ("physics_sensors_snapshots", "matrix", "linear-sensors", {"candidates"}),
        (LAB, "matrix", "angular-sensors", {"angular_samples", "candidates"}),
        ("physics_sensors_snapshots", "prediction", "prediction", set()),
        ("physics_ccd_observation_replay", None, "observations", set()),
    ]
    verified = {}
    for name, mode, label, diagnostics in labs:
        args = (mode,) if mode else ()
        before, after = [run(p, name, *args) for p in (BASE, candidate)]
        (directory / f"{label}-baseline.csv").write_bytes(before)
        (directory / f"{label}-candidate.csv").write_bytes(after)
        if after != before:
            assert diagnostics, label
            left, right = rows(before), rows(after)
            assert len(left) == len(right)
            for a, b in zip(left, right):
                assert {k:v for k,v in a.items() if k not in diagnostics} == {k:v for k,v in b.items() if k not in diagnostics}, (label, a, b)
        verified[label] = {"rows": len(rows(after)) if mode else len(after.splitlines()),
                           "bytes_equal": before == after}
        if label == "rotation":
            verified[label]["inherited_rejections"] = sum(x["outcome"] != "ok" for x in rows(after))
        if label == "angular-sensors":
            verified[label]["inherited_gaps"] = sum(int(x["gaps"]) for x in rows(after))
    save(directory / "summary.json", dict(
        default_ticks=6600, laboratories=verified,
        binary_hashes={name: {p.stem: sha256(p.read_bytes()).hexdigest() for p in directory.glob("*.exe")}
                       for name, directory in (("baseline", BASE), ("candidate", candidate))},
    ))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("phase", choices=("baseline", "candidate", "compare", "verify", "report"))
    p.add_argument("--candidate", type=Path, default=CANDIDATE)
    p.add_argument("--baseline", type=Path, default=BASE)
    p.add_argument("--label", default="timings")
    p.add_argument("--match", action="append")
    p.add_argument("--supplement", action="append", default=[])
    p.add_argument("--trials", type=int, default=3)
    args = p.parse_args()
    if args.phase == "verify":
        verify(args.candidate)
    elif args.phase == "report":
        report(args.label, args.supplement)
    else:
        measure(args)


if __name__ == "__main__":
    main()
