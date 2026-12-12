"""Summarize the recorded parallel physics trials without changing the raw evidence."""

from collections import Counter
import csv
import json
import re
from statistics import median

from physics_parallel_execution import COUNTS, GEOMETRY_KEYS, OUT, distributions


def load(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def rows(path):
    with path.open(newline="", encoding="utf-8-sig") as stream:
        return list(csv.DictReader(stream))


def summaries(directory, name):
    return [load(OUT / directory / f"{name}-{trial}.json") for trial in range(3)]


def raw(directory, name):
    return [rows(OUT / directory / f"{name}-{trial}.csv") for trial in range(3)]


def same_replay(configurations, fields):
    replays = (
        [tuple(row[field] for field in fields) for row in trial]
        for configuration in configurations for trial in configuration
    )
    expected = next(replays)
    assert all(replay == expected for replay in replays), fields


def metric(values, field, statistic="median", scale=1_000_000):
    return median(trial[field][statistic] for trial in values) / scale


def process(values, field, scale=1_000_000):
    return median(trial["process"][field] for trial in values) / scale


def table(lines, headers):
    lines.extend(["", "| " + " | ".join(headers) + " |",
                  "| " + " | ".join("---" for _ in headers) + " |"])


def record(lines, *values):
    lines.append("| " + " | ".join(str(x) for x in values) + " |")


def geometry(lines):
    lines.extend(["", "## Geometry scaling", "",
                  "Time statistics are medians of three trial statistics. The maximum is the largest observed step across all three trials. Per-process CPU and peak working set include warm-up. Per-tick physical counters exclude warm-up. All three launches in each configuration match the corresponding serial outputs and logical counters exactly."])
    cases = ("factory", "dynamic", "mixed", "linear", "factory-wide", "factory-skew",
             "exhaustion-wide", "exhaustion-budget")
    for case in cases:
        same_replay([raw("geometry-final", f"{case}-{n}") for n in COUNTS], GEOMETRY_KEYS)
        outcome = Counter(row["outcome"] for row in raw("geometry-final", f"{case}-0")[0])
        lines.extend(["", f"### {case}", "", ", ".join(f"`{k}` × {v}" for k, v in outcome.items())])
        table(lines, ("Workers", "Mean ms", "Median ms", "P95 ms", "P99 ms", "Max ms",
                      "TOI ms", "Dispatch ms", "Wait ms", "Reduce ms", "CPU s", "Peak WS MB",
                      "Authoritative samples", "Worker samples", "Applied samples", "Replayed pairs",
                      "Scratch KiB", "Peak / mean chunk time"))
        for n in COUNTS:
            v = summaries("geometry-final", f"{case}-{n}")
            counts = [int(metric(v, k, scale=1)) for k in ("samples", "worker_samples",
                      "applied_samples", "repeated")]
            chunk_mean = metric(v, "worker_sum_ns") / max(metric(v, "worker_batches", scale=1), 1)
            peak = metric(v, "worker_peak_ns")
            record(lines, n, *(f"{metric(v, 'wall_ns', s):.3f}" for s in ("mean", "median", "p95", "p99")),
                   f"{max(x['wall_ns']['maximum'] for x in v) / 1e6:.3f}",
                   *(f"{metric(v, k):.3f}" for k in ("toi_ns", "dispatch_ns", "wait_ns", "reduction_ns")),
                   f"{process(v, 'cpu_ns', 1e9):.3f}", f"{process(v, 'peak_working_bytes'):.2f}",
                   *counts, f"{metric(v, 'executor_bytes', scale=1024):.1f}",
                   f"{peak / chunk_mean:.2f}" if chunk_mean else "—")
    lines.extend(["", "The chunk ratio compares median slowest-chunk elapsed time with median total chunk time divided by the median assigned chunk count. It includes geometry cost, scheduling and timer effects. The raw telemetry also records proof and exclusion counts, impact count, advances, work vector sizes and requested stacks."])
    lines.extend(["", "### Sparse and boundary cases"])
    table(lines, ("Case", "Serial median ms", "8-worker median ms", "Worker tasks/tick", "Outcome"))
    for case in ("large-on", "grazing", "multiple", "advance-limit"):
        a, b = (raw("sparse_geometry", f"{case}-{n}") for n in (0, 8))
        same_replay((a, b), GEOMETRY_KEYS)
        s, p = (summaries("sparse_geometry", f"{case}-{n}") for n in (0, 8))
        record(lines, case, f"{metric(s, 'wall_ns'):.4f}", f"{metric(p, 'wall_ns'):.4f}",
               int(metric(p, "tasks", scale=1)), a[0][0]["outcome"])


def prediction(lines):
    lines.extend(["", "## Independent prediction scaling", "",
                  "Batch latency measures capture through collection and branch destruction. Phase timings sum per-job intervals where applicable. Collection includes any blocking wait in the benchmark caller. Process CPU includes warm-up. Each independent run and topology matched the same normalized job digest for its workload."])
    table(lines, ("Jobs", "Ticks", "Execution", "Median ms", "P95 ms", "Predictions/s", "Capture ms",
                  "Submit ms", "Queue ms", "Fork ms", "Simulation ms", "Collection ms",
                  "Destruction ms", "CPU s", "Peak WS MB", "Peak commit MB"))
    matches = {}
    for path in (OUT / "prediction").glob("*-0.json"):
        m = re.fullmatch(r"jobs(\d+)-h(\d+)-(\w+?)(\d+)-0", path.stem)
        assert m, path
        jobs, horizon, style, workers = m.groups()
        matches.setdefault((int(jobs), int(horizon)), []).append((style, int(workers)))
    for (jobs, horizon), modes in sorted(matches.items()):
        ordered = sorted(modes, key=lambda m: (("serial", "pool", "scoped").index(m[0]), m[1]))
        tags = [f"jobs{jobs}-h{horizon}-{style}{n}" for style, n in ordered]
        same_replay([raw("prediction", tag) for tag in tags], ("digest",))
        for (style, n), tag in zip(ordered, tags, strict=True):
            v = summaries("prediction", tag)
            ms = metric(v, "elapsed_ns")
            record(lines, jobs, horizon, f"{style} {n}", f"{ms:.3f}",
                   f"{metric(v, 'elapsed_ns', 'p95'):.3f}", f"{jobs * 1000 / ms:.1f}",
                   *(f"{metric(v, k):.3f}" for k in ("capture_ns", "submit_ns", "queue_ns", "fork_ns",
                     "simulation_ns", "collect_ns", "destruction_ns")),
                   f"{process(v, 'cpu_ns', 1e9):.3f}", f"{process(v, 'peak_working_bytes'):.2f}",
                   f"{process(v, 'peak_commit_bytes'):.2f}")


def topology(lines):
    lines.extend(["", "## Windows affinity research", "",
                  "An affinity mask controls eligible processors for the entire launched benchmark process, including the caller. It does not attribute individual task placement."]
                 )
    table(lines, ("Workers", "Eligible", "Median ms", "P95 ms", "P99 ms", "CPU s"))
    for n in (8, 16):
        masks = ("os", "fast", "fast-physical")
        same_replay([raw("topology", f"{k}-{n}") for k in masks], GEOMETRY_KEYS)
        for k in masks:
            v = summaries("topology", f"{k}-{n}")
            record(lines, n, k, *(f"{metric(v, 'wall_ns', s):.3f}" for s in ("median", "p95", "p99")),
                   f"{process(v, 'cpu_ns', 1e9):.3f}")


def sustained(lines):
    lines.extend(["", "## Sustained interconnected factory", "",
                  "The committed rate divides the number of successful steps by the sum of attempt times. Zero committed ticks indicate an inherited scene limit. Raw rows retain the exact failure and state digest."])
    table(lines, ("CCD %", "Workers", "Committed / trial", "Rejected / trial",
                  "Step P95 ms", "Committed ticks/s", "Physical impacts / trial", "Outcomes"))
    for ratio in (4, 25, 50, 75, 100):
        same_replay([raw("sustained", f"factory-{ratio}-{n}") for n in (0, 8, 16)],
                    ("digest", "outcome", "impacts", "transitions", "gaps", "angular_samples"))
        for n in (0, 8, 16):
            label = f"factory-{ratio}-{n}"
            v = summaries("sustained", label)
            trials = raw("sustained", label)
            counts = Counter(row["outcome"] for row in trials[0])
            committed = counts.get("ok", 0)
            rates = [committed * 1e9 / sum(int(r["step_ns"]) for r in t) for t in trials]
            record(lines, ratio, n, committed, sum(counts.values()) - committed,
                   f"{metric(v, 'step_ns', 'p95'):.3f}", f"{median(rates):.2f}",
                   sum(int(row["impacts"]) for row in trials[0]),
                   ", ".join(f"`{k}` {q}" for k, q in sorted(counts.items())))


def default_overhead(lines):
    report = load(OUT / "default_overhead/summary.json")
    lines.extend(["", "## Disabled-path comparison", "",
                  "A separate release executable built from the pinned baseline is alternated with the candidate. Medians and P95 are medians of per-launch statistics. The paired range reports the smallest and largest of the three paired median changes."])
    table(lines, ("Fixture", "Baseline µs", "Candidate µs", "Baseline P95 µs",
                  "Candidate P95 µs", "Paired median change"))
    for key in report:
        if not key.endswith("/baseline"):
            continue
        name = key.removesuffix("/baseline")
        a, b = (report[f"{name}/{label}"]["trials"] for label in ("baseline", "candidate"))
        delta = [(y["median"] / x["median"] - 1) * 100 for x, y in zip(a, b, strict=True)]
        record(lines, name, *(f"{median(x[s] for x in trials) / 1000:.2f}"
                 for s in ("median", "p95") for trials in (a, b)),
               f"{min(delta):+.1f}% to {max(delta):+.1f}%")
    lines.extend(["", "### Serial angular CCD"])
    table(lines, ("Case", "Advancement", "Baseline median ms", "Candidate median ms",
                  "Baseline P95 ms", "Candidate P95 ms"))
    for case in ("factory", "dynamic", "mixed", "exhaustion"):
        for mode in ("causal", "global"):
            builds = [summaries("serial_angular", f"{case}-{mode}-{x}")
                      for x in ("baseline", "candidate")]
            record(lines, case, mode, *(f"{metric(v, 'wall_ns', s):.3f}"
                   for s in ("median", "p95") for v in builds))


def native(lines):
    n = load(OUT / "native/checks.json")
    lines.extend(["", "## Native release lab", "",
                  "The table takes medians of one-second window statistics. The source records retain each window, screenshot hashes and process totals. Completed predictions per second uses the full recorded window duration."])
    table(lines, ("Case", "Physics P95 ms", "Frame P95 ms", "Committed Hz", "Main ms",
                  "Completed/s", "Prediction P95 ms", "Submit ms", "Poll ms", "Max observed queue",
                  "Process CPU s", "Peak WS MB"))
    for label, case in n["cases"].items():
        w = case["windows"]
        metrics = ("step_p95_ms", "frame_p95_ms", "committed_hz", "main_ms")
        pred = [float(r["prediction_p95_ms"]) for r in w if float(r["prediction_p95_ms"]) > 0]
        elapsed = sum(float(r["window_seconds"]) for r in w)
        total = int(w[-1]["completed"])
        record(lines, label, *(f"{median(float(r[k]) for r in w):.3f}" for k in metrics),
               f"{total / elapsed:.2f}", f"{median(pred):.3f}" if pred else "—",
               *(f"{median(float(r[k]) for r in w):.3f}" for k in ("submit_ms", "poll_ms")),
               max(int(r["queued"]) for r in w), f"{case['process']['cpu_ns'] / 1e9:.2f}",
               f"{case['process']['peak_working_bytes'] / 1e6:.1f}")
    controls = (OUT / "native/controls.log").read_text().splitlines()
    refused = max(map(int, re.findall(r",refused=(\d+)", "\n".join(controls))))
    stale = sum(",completion," in line and ",stale=true," in line for line in controls)
    cancelled = sum(",cancelled," in line for line in controls)
    replacements = sum(",replace," in line for line in controls)
    lines.append(f"\nThe control trace recorded {refused} refused submissions in its branch "
                 f"reporting window, {stale} stale completions, {cancelled} cancellation results "
                 f"and {replacements} executor replacements.")
    lifecycle = load(OUT / "native/lifecycle.json")
    lines.extend(["", "### Executor replacement and process memory", "",
                  "One sandbox alternated between a saturated one-worker branch pool and the geometry view, cancelling pending jobs before each replacement. Memory here describes the entire live native process."])
    table(lines, ("Cycle", "State", "Pending", "Working set MB", "Commit MB"))
    for row in lifecycle["samples"]:
        record(lines, row["cycle"] + 1, row["state"], row.get("pending", "—"),
               f"{row['working_bytes'] / 1e6:.2f}", f"{row['commit_bytes'] / 1e6:.2f}")


def main():
    lines = ["# Comparative performance and replay evidence",
             "", "Pinned baseline `70420e12906e556c8adfa90acce30b1dc895ef47`. "
                 "Machine topology, commands, release hashes and raw CSVs accompany this report."]
    for section in (geometry, prediction, topology, sustained, default_overhead, native):
        section(lines)
    (OUT / "comparative-results.md").write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
