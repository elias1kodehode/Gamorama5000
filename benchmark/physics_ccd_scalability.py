"""Reproduce the original global CCD limit and compare independent budgets."""

import argparse
from collections import Counter
import csv
from hashlib import sha256
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = ROOT / "evidence/physics-ccd-scalability"
BASE = ROOT / "target/physics-ccd-scalability/baseline"
CANDIDATE = ROOT / "target/physics-rotational-ccd/candidate-build/release/examples"


def run(directory, binary, args, record_warm=False):
    env = {**os.environ, "GAMORAMA_CCD_RECORD_WARM": "1"} if record_warm else None
    return subprocess.check_output([str(directory / f"{binary}.exe"), *map(str, args)],
                                   cwd=ROOT, env=env)


def cases():
    yield "dense-rotors", "physics_rotational_ccd", ["measure", "factory", 160]
    for fixture in ("dynamic", "mixed", "large-on", "grazing", "exhaustion", "advance-limit", "linear"):
        yield f"rotation-{fixture}", "physics_rotational_ccd", ["measure", fixture, 160]
    for fixture in ("factory", "many", "one-large", "rebounds"):
        yield f"translation-{fixture}", "physics_ccd", ["timing", fixture, "ccd", 180]
    for fixture in ("free", "bounce", "sparse", "stack", "dense"):
        yield f"default-{fixture}", "physics_materials", [fixture, "default", 260, "timing"]
    for ratio in (0, 4, 8, 25, 50, 75, 100):
        yield f"factory-240-256-{ratio}", "physics_performance", ["factory", 240, 256, ratio, 1440, "ordinary"]
    yield "factory-dense", "physics_performance", ["factory", 240, 256, 100, 360, "dense"]


def read(raw):
    if not raw:
        return []
    values = list(csv.DictReader(raw.decode("utf-8").splitlines()))
    assert values and all(None not in r and None not in r.values() for r in values)
    return values


def stats(values):
    if not values:
        return {}
    values = sorted(values)
    return dict(n=len(values), mean=statistics.mean(values), median=statistics.median(values),
                p95=values[(95 * len(values) - 1) // 100],
                p99=values[(99 * len(values) - 1) // 100], max=values[-1],
                sum=sum(values))


def summarize(data, hz):
    timing = next(k for k in ("step_ns", "wall_ns", "ns") if k in data[0])
    outcomes = [row.get("outcome", "ok") if row.get("rejected", "0") == "0" else "legacy rejection" for row in data]
    times = [int(row[timing]) for row in data]
    longest = consecutive = 0
    for outcome in outcomes:
        consecutive = 0 if outcome == "ok" else consecutive + 1
        longest = max(longest, consecutive)
    numeric = {k: stats([int(row[k]) for row in data if row[k].isdecimal()])
               for k in data[0] if k not in (timing, "tick", "trial", "digest", "outcome")}
    accepted = outcomes.count("ok")
    return dict(outcomes=dict(Counter(outcomes)), attempted=len(data), committed=accepted,
                recovered=sum(row.get("extra_batches", "").isdigit() and int(row["extra_batches"]) > 0
                              for row, outcome in zip(data, outcomes) if outcome == "ok"),
                max_consecutive_rejections=longest, simulated_seconds=accepted / hz,
                simulated_seconds_per_step_wall_second=accepted / hz / (sum(times) / 1e9),
                step_ns=stats(times),
                committed_step_ns=stats([t for t, outcome in zip(times, outcomes) if outcome == "ok"]),
                metrics={k: v for k, v in numeric.items() if v})


def measure(options):
    destination = EVIDENCE / options.label
    destination.mkdir(parents=True, exist_ok=True)
    configurations = list(cases())
    results = {}
    rng = random.Random(0xA82CCA3)
    for trial in range(options.trials):
        order = configurations.copy()
        rng.shuffle(order)
        for name, binary, args in order:
            if options.match and not any(term in name for term in options.match):
                continue
            variants = [(v, d) for v, d in (("baseline", BASE), ("candidate", options.candidate))
                        if options.phase in (v, "compare")]
            if trial % 2:
                variants.reverse()
            for version, directory in variants:
                modes = binary in ("physics_performance", "physics_rotational_ccd")
                extra = ["causal32" if binary == "physics_performance" and options.depth32 else "causal"] if modes and version == "candidate" and not options.legacy else []
                start = time.perf_counter_ns()
                raw = run(directory, binary, [*args, *extra])
                process_wall = time.perf_counter_ns() - start
                (destination / f"{name}-{version}-{trial}.csv").write_bytes(raw)
                records = read(raw)
                if binary == "physics_materials":
                    records = records[40:]
                elif binary == "physics_ccd":
                    records = records[32:]
                hz = int(args[1]) if args[0] == "factory" and binary == "physics_performance" else 60
                metrics = summarize(records, hz)
                metrics["process_wall_ns"] = process_wall
                metrics["simulated_seconds_per_process_wall_second"] = metrics["simulated_seconds"] / (process_wall / 1e9)
                results.setdefault(name, {}).setdefault(version, []).append(metrics)
    (destination / "summary.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")


def regressions(candidate, baseline_only):
    destination = EVIDENCE / ("baseline/laboratories" if baseline_only else "replay")
    destination.mkdir(parents=True, exist_ok=True)
    fixtures = [
        ("translation", "physics_ccd", ["matrix"], 384),
        ("rotation", "physics_rotational_ccd", ["matrix"], 768),
        ("sensors", "physics_sensors_snapshots", ["matrix"], 768),
        ("angular-sensors", "physics_transactions_angular_queries", ["matrix"], 768),
        ("prediction", "physics_sensors_snapshots", ["prediction"], None),
        ("observations", "physics_ccd_observation_replay", [], 600),
    ]
    report = {}
    for name, binary, args, expected in fixtures:
        raw = run(BASE, binary, args)
        (destination / f"{name}-baseline.csv").write_bytes(raw)
        records = len(raw.splitlines()) - (1 if args else 0)
        if expected is not None:
            assert records == expected, name
        if not baseline_only:
            changed = run(candidate, binary, args)
            (destination / f"{name}-candidate.csv").write_bytes(changed)
            assert raw == changed, name
        report[name] = dict(rows=records, sha256=sha256(raw).hexdigest(),
                            byte_identical=not baseline_only)
        if name == "rotation":
            report[name]["safety_rejections"] = sum(r["outcome"] != "ok" for r in read(raw))
            if not baseline_only:
                causal = run(candidate, binary, ["matrix", "causal"])
                (destination / "rotation-causal.csv").write_bytes(causal)
                assert raw == causal
        if name == "angular-sensors":
            report[name]["coverage_gaps"] = sum(int(r["gaps"]) for r in read(raw))
    replay_cases = [(x, "default") for x in ("free", "bounce", "sparse", "stack", "dense")]
    replay_cases += [("bounce", x) for x in ("minimum", "average", "multiply")]
    replay_cases += [("free", x) for x in ("impulse", "point")]
    for name, mode in replay_cases:
        args = [name, mode, 600, "replay"]
        raw = run(BASE, "physics_materials", args)
        if not baseline_only:
            assert raw == run(candidate, "physics_materials", args), (name, mode)
        (destination / f"standard-{name}-{mode}.csv").write_bytes(raw)
    report["standard"] = dict(ticks=6000, byte_identical=not baseline_only)
    (destination / "summary.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


def high_reference(candidate):
    directory = EVIDENCE / "reference"
    reference = ROOT / "target/physics-ccd-scalability/reference-build/release/examples"
    fields = ("digest", "outcome", "impacts", "transitions", "gaps", "bodies")
    comparisons = {}
    for name, binary, args in cases():
        if binary != "physics_performance":
            continue
        before, after = [run(path, binary, [*args, *extra], record_warm=True)
                         for path, extra in ((reference, []), (candidate, ["causal"]))]
        (directory / f"{name}-reference.csv").write_bytes(before)
        (directory / f"{name}-causal.csv").write_bytes(after)
        left, right = read(before), read(after)
        common = 0
        divergence = None
        for a, b in zip(left, right, strict=True):
            if a["outcome"] == b["outcome"] and all(a[field] == b[field] for field in
                                                   (fields if a["outcome"] == "ok" else ("digest", "bodies"))):
                common += 1
                continue
            assert a["outcome"] != b["outcome"], (name, a, b)
            divergence = dict(tick=a["tick"], reference=a["outcome"], causal=b["outcome"])
            break
        comparisons[name] = dict(common_prefix=common, attempts=len(left),
                                 first_difference=divergence)
    (directory / "comparison.json").write_text(json.dumps(comparisons, indent=2) + "\n", encoding="utf-8")


def matrix(candidate):
    directory = EVIDENCE / "matrix"
    directory.mkdir(parents=True, exist_ok=True)
    variants = {}
    keys = ("hz", "count", "ratio", "layout")
    for mode in ("legacy", "causal"):
        raw = run(candidate, "physics_performance", ["scalability", mode])
        (directory / f"{mode}.csv").write_bytes(raw)
        grouped = {}
        for record in read(raw):
            assert record["rollback"] == "true", record
            group = tuple(record[k] for k in keys)
            same = ("outcome", "digest", "batches", "impacts", "transitions", "gaps")
            row = {k: record[k] for k in same}
            assert grouped.setdefault(group, row) == row, group
        variants[mode] = grouped
    both = rescued = refused = 0
    for key, old in variants["legacy"].items():
        new = variants["causal"][key]
        if old["outcome"] == new["outcome"] == "ok":
            assert old == new, (key, old, new)
            both += 1
        elif old["outcome"] != "ok" and new["outcome"] == "ok":
            assert old["outcome"] == "physics step exceeded CCD impact advances", (key, old, new)
            rescued += 1
        elif old["outcome"] == "ok" and new["outcome"] != "ok":
            raise AssertionError((key, old, new))
        else:
            assert old["digest"] == new["digest"], (key, old, new)
            refused += 1
    summary = dict(cases=len(variants["legacy"]), repeats=3, both=both,
                   admitted_by_causal=rescued, both_rejected=refused)
    (directory / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")


def distributed(candidate, trials):
    directory = EVIDENCE / "distributed"
    directory.mkdir(parents=True, exist_ok=True)
    cases = [[240, 256, ratio, 1440, "distributed"] for ratio in (25, 50, 75, 100)]
    summary = {}
    for trial in range(trials):
        for args in cases:
            row = summary.setdefault(str(args[2]), {})
            for mode in (("legacy", "causal") if trial % 2 == 0 else ("causal", "legacy")):
                raw = run(candidate, "physics_performance", ["factory", *args, mode])
                (directory / f"factory-{args[2]}-{mode}-{trial}.csv").write_bytes(raw)
                row.setdefault(mode, []).append(summarize(read(raw), 240))
    (directory / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")


def report(label):
    directory = EVIDENCE / label
    summary = json.loads((directory / "summary.json").read_text(encoding="utf-8"))
    lines = [
        "# CCD scalability comparative results", "",
        "Times are in microseconds. Paired cells show baseline → candidate. "
        "The step distribution includes attempted ticks. The committed column and "
        "throughput count only completed logical ticks. Process throughput includes "
        "warm-up, initialization, input handling and CSV output. The legacy engine did "
        "not publish partial CCD work on failure.", "",
        "| Workload | Committed / attempts | Recovered after warm-up | Mean | Median | P95 | P99 | Maximum | "
        "Longest rejection streak | Simulated seconds per process second |",
        "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    details = []
    for name, binary, _ in cases():
        if name not in summary:
            continue
        a, b = (summary[name][version] for version in ("baseline", "candidate"))
        fields = []
        for version in ("baseline", "candidate"):
            rows = []
            for path in sorted(directory.glob(f"{name}-{version}-*.csv")):
                data = read(path.read_bytes())
                warm = 40 if binary == "physics_materials" else 32 if binary == "physics_ccd" else 0
                rows.extend(data[warm:])
            assert sum(x["attempted"] for x in summary[name][version]) == len(rows)
            timing = next(k for k in ("step_ns", "wall_ns", "ns") if k in rows[0])
            fields.append(stats([int(row[timing]) for row in rows]))
        pair = lambda key: f"{fields[0][key] / 1000:,.2f} → {fields[1][key] / 1000:,.2f}"
        count = lambda trials: f"{sum(x['committed'] for x in trials)} / {sum(x['attempted'] for x in trials)}"
        rate = lambda trials: sum(x["simulated_seconds"] for x in trials) / (sum(x["process_wall_ns"] for x in trials) / 1e9)
        longest = lambda trials: max(x["max_consecutive_rejections"] for x in trials)
        cells = [name, f"{count(a)} → {count(b)}", str(sum(x["recovered"] for x in b)),
                 *(pair(k) for k in ("mean", "median", "p95", "p99", "max")),
                 f"{longest(a)} → {longest(b)}", f"{rate(a):.4f} → {rate(b):.4f}"]
        lines.append("| " + " | ".join(cells) + " |")
        details.append((name, a, b))
    lines.extend(["", "## Work and rejection classifications", "",
                  "Work cells use the maximum reported sample across all trials. On rejected attempts "
                  "the candidate can report work performed before rollback. Bytes are reserved vector "
                  "payload, with engine-only failure instrumentation for the candidate.", "",
                  "| Workload | Baseline outcomes | Candidate outcomes | CCD candidates | Angular samples | "
                  "Peak group | Excluded prefixes | Reported bytes |",
                  "|---|---|---|---:|---:|---:|---:|---:|"])
    for name, a, b in details:
        def count_outcomes(values):
            tally = Counter()
            for trial in values:
                tally.update(trial["outcomes"])
            return ", ".join(f"{label} ({number})" for label, number in tally.items())

        def peak(trials, names):
            available = [t["metrics"][item]["max"] for t in trials for item in names if item in t["metrics"]]
            return f"{max(available):,}" if available else "—"

        def peaks(*names):
            return f"{peak(a, names)} → {peak(b, names)}"

        cells = [name, count_outcomes(a), count_outcomes(b), peaks("candidates"),
                 peaks("angular_samples"), peaks("largest_group", "largest"),
                 peaks("prefix_exclusions"), peaks("bytes", "reserved_bytes")]
        lines.append("| " + " | ".join(cells) + " |")
    (EVIDENCE / "comparative-results.md").write_text("\n".join(lines) + "\n", encoding="utf-8")



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("baseline", "candidate", "compare", "verify", "baseline-verify",
                                          "reference", "matrix", "distributed", "report"))
    parser.add_argument("--candidate", default=CANDIDATE, type=Path)
    parser.add_argument("--label", default="timings")
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--match", action="append")
    parser.add_argument("--legacy", action="store_true", help="use the legacy budget in both builds")
    parser.add_argument("--depth32", action="store_true", help="test a diagnostic 32-depth factory bound")
    options = parser.parse_args()
    if options.phase.endswith("verify"):
        regressions(options.candidate, options.phase == "baseline-verify")
    elif options.phase == "reference":
        high_reference(options.candidate)
    elif options.phase == "matrix":
        matrix(options.candidate)
    elif options.phase == "distributed":
        distributed(options.candidate, options.trials)
    elif options.phase == "report":
        report(options.label)
    else:
        measure(options)


if __name__ == "__main__":
    main()

