"""Compare immutable angular workers and independent physics predictions."""

import argparse
import csv
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "evidence/physics-parallel-execution"
BASE = ROOT / "target/physics-parallel-execution/baseline"
CANDIDATE = ROOT / "target/physics-rotational-ccd/candidate-build/release/examples"
ROTATION = "physics_rotational_ccd"
PREDICTION = "physics_sensors_snapshots"
COUNTS = (0, 1, 2, 4, 8, 12, 16, 24)
GEOMETRY_KEYS = ("digest", "outcome", "samples", "proofs", "exclusions",
                 "impacts", "candidates", "angular_tests", "advances")


def windows_metrics(proc, affinity=None, live=False):
    if os.name != "nt":
        return {}
    import ctypes as c
    from ctypes import wintypes as w

    class Memory(c.Structure):
        _fields_ = [("size", w.DWORD), ("faults", w.DWORD)] + [
            (k, c.c_size_t) for k in ("peak_working", "working", "peak_paged", "paged",
                                     "peak_nonpaged", "nonpaged", "commit", "peak_commit")
        ]

    kernel = c.WinDLL("kernel32", use_last_error=True)
    handle = w.HANDLE(int(proc._handle))
    if affinity is not None:
        if not kernel.SetProcessAffinityMask(handle, c.c_size_t(affinity)):
            raise c.WinError(c.get_last_error())
        return {}
    memory = Memory(c.sizeof(Memory))
    psapi = c.WinDLL("psapi", use_last_error=True)
    result = {}
    if psapi.GetProcessMemoryInfo(handle, c.byref(memory), memory.size):
        result.update(peak_working_bytes=memory.peak_working, peak_commit_bytes=memory.peak_commit)
        if live:
            result.update(working_bytes=memory.working, commit_bytes=memory.commit)
    kernel_time, user, created, closed = (c.c_uint64() for _ in range(4))
    if kernel.GetProcessTimes(handle, c.byref(created), c.byref(closed),
                              c.byref(kernel_time), c.byref(user)):
        result.update(cpu_ns=(kernel_time.value + user.value) * 100)
    return result


def run(binary, args, affinity=None):
    start = time.perf_counter_ns()
    with subprocess.Popen([str(binary), *map(str, args)], stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, cwd=ROOT) as proc:
        if affinity is not None:
            windows_metrics(proc, affinity)
        raw, error = proc.communicate()
        elapsed = time.perf_counter_ns() - start
        if proc.returncode:
            raise subprocess.CalledProcessError(proc.returncode, proc.args, raw, error)
        metrics = windows_metrics(proc)
    records = list(csv.DictReader(raw.decode().splitlines()))
    assert records and all(None not in row and None not in row.values() for row in records), args
    return raw, records, {"wall_ns": elapsed, **metrics}


def distributions(xs):
    xs = sorted(xs)
    return dict(count=len(xs), mean=statistics.mean(xs), median=statistics.median(xs),
                stdev=statistics.pstdev(xs), p95=xs[(len(xs)*95-1)//100],
                p99=xs[(len(xs)*99-1)//100], minimum=xs[0], maximum=xs[-1])


def write(out, label, records, raw, metrics):
    (out / f"{label}.csv").write_bytes(raw)
    summary = dict(process=metrics)
    for key in records[0]:
        values = [row[key] for row in records if row[key]]
        if values and all(v.isdecimal() for v in values):
            summary[key] = distributions([int(v) for v in values])
    (out / f"{label}.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")


def geometry(out, candidate, trials):
    rng = random.Random(70420)
    cases = ("factory", "factory-skew", "dynamic", "mixed", "linear", "factory-wide",
             "exhaustion-wide", "exhaustion-budget")
    matches = {}
    for trial in range(trials):
        shuffled = list(cases)
        rng.shuffle(shuffled)
        for case in shuffled:
            serial = None
            configs = list(COUNTS)
            if trial % 2 == 1:
                configs.reverse()
            for workers in configs:
                ticks = 24 if case in ("factory-skew", "factory-wide", "exhaustion-budget") else 80
                raw, records, proc = run(candidate / f"{ROTATION}.exe",
                                          ["parallel", case, ticks, "causal", workers])
                label = f"{case}-{workers}-{trial}"
                write(out, label, records, raw, proc)
                replay = [tuple(row[k] for k in GEOMETRY_KEYS) for row in records]
                if serial is None:
                    serial = replay
                assert serial == replay, (case, workers, trial)
                matches[label] = records[0]["outcome"]
    (out / "determinism.json").write_text(json.dumps(matches, indent=2) + "\n", encoding="utf-8")


def prediction(out, candidate, trials):
    rng = random.Random(312)
    cases = {(16, 120): [("serial", 0), *(("pool", i) for i in COUNTS[1:]), ("scoped", 8)]}
    for workload in ((1,30), (2,30), (4,30), (8,30), (16,30), (8,120),
                     (1,240), (4,240), (8,240), (16,240), (8,480)):
        cases[workload] = [("serial", 0), ("pool", 4), ("pool", 8)]
    cases[(8,120)].append(("scoped", 4))
    for trial in range(trials):
        order = list(cases)
        rng.shuffle(order)
        for jobs, horizon in order:
            configs = list(cases[jobs, horizon])
            if trial % 2:
                configs.reverse()
            digest = None
            for style, workers in configs:
                raw, records, proc = run(candidate / f"{PREDICTION}.exe",
                    ["parallel-prediction", style, workers, jobs, horizon, 6])
                write(out, f"jobs{jobs}-h{horizon}-{style}{workers}-{trial}", records, raw, proc)
                replay = [r["digest"] for r in records]
                if digest is None:
                    digest = replay
                assert replay == digest, (jobs, horizon, style, workers)


def sustained(out, candidate, trials):
    for trial in range(trials):
        for ratio in (4, 25, 50, 75, 100):
            expected = None
            for n in ((0, 8, 16) if trial % 2 == 0 else (16, 8, 0)):
                raw, records, proc = run(candidate / "physics_performance.exe",
                    ["factory", 240, 256, ratio, 360, "ordinary", "causal", n])
                write(out, f"factory-{ratio}-{n}-{trial}", records, raw, proc)
                digest = [(r["digest"], r["outcome"], r["impacts"], r["transitions"],
                           r["gaps"], r["angular_samples"]) for r in records]
                if expected is None:
                    expected = digest
                assert digest == expected, (ratio, n, trial)


def topology(out, candidate, trials):
    cpu = json.loads((OUT / "baseline/topology.json").read_text(encoding="utf-8-sig"))
    sets = cpu["cpu_sets"]
    assert sets and set(row["group"] for row in sets) == {0}
    performance = max(row["efficiency"] for row in sets)
    fast = [row for row in sets if row["efficiency"] == performance]
    one_per_core = {}
    for row in fast:
        one_per_core.setdefault(row["core"], row["logical"])
    masks = {"os": None, "fast": sum(1 << r["logical"] for r in fast),
             "fast-physical": sum(1 << idx for idx in one_per_core.values())}
    for trial in range(trials):
        for n in (8, 16):
            order = list(masks)
            if trial % 2:
                order.reverse()
            expected = None
            for label in order:
                raw, records, proc = run(candidate / f"{ROTATION}.exe",
                    ["parallel", "factory", 100, "causal", n], masks[label])
                write(out, f"{label}-{n}-{trial}", records, raw, proc)
                replay = [tuple(row[k] for k in GEOMETRY_KEYS) for row in records]
                if expected is None:
                    expected = replay
                assert replay == expected, label


def verify(out, candidate):
    import physics_ccd_scalability as old
    old.BASE = BASE
    old.EVIDENCE = OUT
    old.regressions(candidate, False)
    for mode in ("legacy", "causal"):
        a, b = [run(directory / "physics_performance.exe", ["scalability", mode])
                for directory in (BASE, candidate)]
        for x, y in zip(a[1], b[1], strict=True):
            assert {k:v for k,v in x.items() if k != "step_ns"} == {k:v for k,v in y.items() if k != "step_ns"}, (mode, x, y)
        for label, result in (("baseline", a), ("candidate", b)):
            (out / f"scalability-{mode}-{label}.csv").write_bytes(result[0])


def default_overhead(out, candidate, trials):
    import physics_performance as prior
    prior.BASE = BASE
    prior.OUT = out.parent
    prior.measure(argparse.Namespace(
        phase="compare", baseline=BASE, candidate=candidate, label=out.name,
        trials=trials, match=("default-", "translation-", "sensor-", "snapshot-",
                              "edit-", "index-"),
    ))


def serial_angular(out, candidate, trials):
    for trial in range(trials):
        for case in ("factory", "dynamic", "mixed", "exhaustion"):
            for advancement in ("causal", "global"):
                expected = None
                builds = list(zip(("baseline", "candidate"), (BASE, candidate)))
                if trial % 2:
                    builds.reverse()
                for label, directory in builds:
                    raw, records, proc = run(directory / f"{ROTATION}.exe",
                                              ["measure", case, 160, advancement])
                    write(out, f"{case}-{advancement}-{label}-{trial}", records, raw, proc)
                    replay = [{k: v for k, v in row.items() if not k.endswith("_ns")}
                              for row in records]
                    if expected is None:
                        expected = replay
                    assert replay == expected, (case, advancement, trial)


def sparse_geometry(out, candidate, trials):
    for trial in range(trials):
        for case in ("large-on", "grazing", "multiple", "advance-limit"):
            expected = None
            for n in ((0, 8) if trial % 2 == 0 else (8, 0)):
                raw, records, proc = run(candidate / f"{ROTATION}.exe",
                                          ["parallel", case, 80, "causal", n])
                write(out, f"{case}-{n}-{trial}", records, raw, proc)
                replay = [tuple(row[k] for k in GEOMETRY_KEYS) for row in records]
                if expected is None:
                    expected = replay
                assert replay == expected, (case, n, trial)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("geometry", "prediction", "sustained", "topology",
                                          "verify", "default_overhead", "serial_angular",
                                          "sparse_geometry"))
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--label")
    parser.add_argument("--candidate", type=Path, default=CANDIDATE)
    options = parser.parse_args()
    out = OUT / (options.label or options.phase)
    out.mkdir(parents=True, exist_ok=True)
    if options.phase == "verify":
        verify(out, options.candidate)
    else:
        globals()[options.phase](out, options.candidate, options.trials)


if __name__ == "__main__":
    main()

