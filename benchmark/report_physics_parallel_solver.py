"""Build comparative tables from the archived solver trials."""

from collections import Counter
import csv
import json
from statistics import median

from physics_parallel_solver import COUNTS, FIXTURES, OUT


def load(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def summaries(folder, name):
    return [load(OUT/folder/f"{name}-{i}.json") for i in range(3)]


def rows(folder, name):
    with (OUT/folder/f"{name}.csv").open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


def values(series, field, stat="median"):
    return [x[field][stat] for x in series]


def ms(series, field, stat="median"):
    return f"{median(values(series, field, stat))/1e6:.3f}"


def count(series, field):
    return int(median(values(series, field)))


def process(series, key, scale):
    return f"{median(r['process'][key] for r in series)/scale:.3f}"


def table(out, headers):
    out.append("")
    row(out, *headers)
    row(out, *["---" for _ in headers])


def row(out, *items):
    out.append("| " + " | ".join(map(str, items)) + " |")


def scaling(out):
    out.extend(["", "## Worker scaling", "",
        "Each launch discarded 24 warm-up steps and captured 120 attempts. Except for maximum and trial range, the values below use the median of the three trial statistics. The CPU and working-set values include warm-up. Joint normal and friction solve timing covers complete velocity iterations. Eligible group stats appear when island work is requested."])
    for case in FIXTURES:
        name = "-".join(map(str, case))
        out.extend(["", f"### {name}"])
        table(out, ("Mode", "Mean ms", "Median ms", "P95 ms", "P99 ms", "Max ms",
                   "Trial medians ms", "Discrete solve ms", "CCD solve ms", "Graph ms",
                   "Gather ms", "Dispatch ms", "Wait ms", "Scatter ms", "CPU s", "RSS MB",
                   "Solver KiB", "Islands", "Largest", "Batches", "Points/tick",
                   "Peak batch points", "Fallbacks"))
        configs = [(0, "serial"), *((w, "solver") for w in COUNTS[1:])]
        if case[0] in ("ccd", "rotors", "sensors"):
            configs.extend(((8, "geometry"), (8, "both")))
        for n, mode in configs:
            s = summaries("scaling", f"{name}-{mode}{n}")
            observed = values(s, "step_ns")
            row(out, f"{mode} {n}", *(ms(s, "step_ns", k) for k in ("mean", "median", "p95", "p99")),
                f"{max(values(s, 'step_ns', 'maximum'))/1e6:.3f}",
                f"{min(observed)/1e6:.3f}–{max(observed)/1e6:.3f}",
                *(ms(s, key) for key in ("velocity_ns", "ccd_velocity_ns", "graph_ns",
                  "gather_ns", "dispatch_ns", "wait_ns", "scatter_ns")),
                process(s, "cpu_ns", 1e9), process(s, "peak_working_bytes", 1e6),
                f"{count(s, 'bytes') / 1024:.1f}",
                *(count(s, k) for k in ("islands", "largest", "batches", "parallel_points",
                                       "peak_batch_points", "fallbacks")))
    out.extend(["", "### Phase breakdown for 1,024 stack bodies and 16 iterations"])
    table(out, ("Mode", "Prepare ms", "Cache match ms", "Warm ms", "Velocity ms",
                "Position ms", "Cache refresh ms", "Worker elapsed total ms", "Peak batch ms"))
    for tag in ("serial0", "solver4", "solver8", "solver16", "solver24"):
        s = summaries("scaling", "stacks-1024-8-60-16-" + tag)
        row(out, tag, *(ms(s, k) for k in ("prepare_ns", "match_ns", "warm_ns", "velocity_ns",
                 "position_ns", "refresh_ns", "worker_ns", "peak_worker_ns")))


def existing(out):
    out.extend(["", "## Pinned release and retained fixtures", "",
        "The original twelve-stack scene has 72 dynamic bodies. The solver threshold applies to the prepared point count and the original eight iterations. Startup and warm-start transients remain available in raw samples."])
    table(out, ("Workload", "Pinned median ms", "Candidate serial ms", "Candidate opt-in ms",
                "Pinned P95 ms", "Candidate serial P95 ms", "Candidate opt-in P95 ms", "Opt-in median batches"))
    for name in ("free", "sparse", "stack", "dense", "bounce"):
        builds = [summaries("existing", f"default-{name}-{k}") for k in ("baseline", "candidate", "solver")]
        row(out, name, *(ms(s, "step_ns", stat) for stat in ("median", "p95") for s in builds),
            count(builds[-1], "batches"))
    table(out, ("CCD workload", "Configuration", "Step median ms", "P95 ms", "TOI ms",
                "Solve ms", "Network ms", "CCD samples", "CCD impacts", "Solver batches"))
    for name in ("factory", "dynamic", "mixed", "linear", "large-on"):
        for mode in ("baseline0", "baseline8", "serial0", "geometry8", "solver8", "both8"):
            s = summaries("existing", f"rotation-{name}-{mode}")
            row(out, name, mode, ms(s, "wall_ns"), ms(s, "wall_ns", "p95"), ms(s, "toi_ns"),
                ms(s, "solver_ns") if "solver_ns" in s[0] else "—",
                ms(s, "network_ns") if "network_ns" in s[0] else "—",
                count(s, "samples"), count(s, "impacts"),
                count(s, "solver_batches") if "solver_batches" in s[0] else "—")


def sustained(out):
    out.extend(["", "## Sustained, 256-projectile factories", "",
        "Each run includes 360 measured attempts at 240 Hz. The work rate uses measured physics-step time. The process rate divides the same committed count by the full process lifetime, which also includes warm-up, edits, printing and serial branch predictions."])
    table(out, ("CCD %", "Mode", "Committed", "Rejected", "Simulated s", "Mean ms",
                "P95 ms", "Ticks/s in steps", "Ticks/s per process", "Impacts", "Transitions",
                "Solver worker batches", "Outcome counts"))
    for ratio in (4, 25, 50, 75, 100):
        for mode in ("baseline", "serial", "geometry", "solver", "both"):
            label = f"factory-{ratio}-{mode}"
            s = summaries("sustained", label)
            raw = [rows("sustained", f"{label}-{i}") for i in range(3)]
            outcomes = Counter(r["outcome"] for r in raw[0])
            done = outcomes.get("ok", 0)
            headless = median(done*1e9/sum(int(r["step_ns"]) for r in trial) for trial in raw)
            end_to_end = median(done*1e9/x["process"]["wall_ns"] for x in s)
            row(out, ratio, mode, done, len(raw[0])-done, f"{done/240:.3f}", ms(s, "step_ns", "mean"),
                ms(s, "step_ns", "p95"), f"{headless:.1f}", f"{end_to_end:.1f}",
                sum(int(r["impacts"] or "0") for r in raw[0]),
                sum(int(r["transitions"] or "0") for r in raw[0]),
                sum(int(r.get("solver_batches", "0")) for r in raw[0]),
                ", ".join(f"{k} × {n}" for k, n in sorted(outcomes.items())))


def stability(out):
    out.extend(["", "## Stability and support observations", "",
        "For every detailed fixture, one (caller), four and sixteen workers matched the per-tick state and detail digests and physical metrics. Maximum penetration is from the detected manifold before position correction. The last-30-tick ranges expose residual motion. Displacement and center drift start at the initial pose, so prescribed moving platforms and unsettleable piles can produce genuine drift in both modes."])
    table(out, ("Fixture", "Peak penetration", "Last 30 max-linear range", "Last 30 max-angular range",
                "Final kinetic", "Center drift", "Largest body displacement", "Committed measured ticks"))
    for p in sorted((OUT/"stability").glob("*-1-0.csv")):
        raw = rows("stability", p.stem)
        clean = [r for r in raw if r["outcome"] == "ok"]
        if not clean:
            row(out, p.stem, "—", "—", "—", "—", "—", "—", 0)
            continue
        tail = clean[-30:]
        ranges = [f"{min(float(r[k]) for r in tail):.6f}–{max(float(r[k]) for r in tail):.6f}"
                  for k in ("max_speed", "max_angular")]
        row(out, p.stem.removesuffix("-1-0"), f"{max(float(r['max_contact_depth']) for r in clean):.6f}",
            *ranges, clean[-1]["kinetic"], clean[-1]["center_drift"], clean[-1]["max_displacement"], len(clean))


def topology(out):
    out.extend(["", "## CPU topology", "",
        "The mask applies to the caller and workers within the owned child process. CPU Sets indicate eligible cores. Individual placement and migration were not traced."])
    table(out, ("Configured workers", "Eligible processors", "Median ms", "P95 ms", "CPU s", "RSS MB"))
    for n in (8, 16):
        for placement in ("os", "p-logical", "p-physical"):
            s = summaries("topology", f"{n}-{placement}")
            row(out, n, placement, ms(s, "step_ns"), ms(s, "step_ns", "p95"),
                process(s, "cpu_ns", 1e9), process(s, "peak_working_bytes", 1e6))


def native(out):
    data = load(OUT/"native/checks.json")
    out.extend(["", "## Native release laboratory", "",
        "Each displayed statistic below is the median of three measured reporting windows. The lab inspects actual contact dependencies in both serial and parallel modes. The rolling timing samples retain up to 240 entries."])
    table(out, ("Case", "Step mean ms", "Step P95 ms", "Frame P95 ms", "Committed Hz",
                "Batches", "Graph ms", "Dispatch ms", "Rejected", "Peak RSS MB"))
    for label, config in data["cases"].items():
        w = config["windows"]
        values = [f"{median(float(r[k]) for r in w):.3f}" for k in
                  ("step_mean", "step_p95", "frame_p95", "hz", "batches", "graph_ms", "dispatch_ms")]
        row(out, label, *values, int(w[-1]["rejected"]),
            f"{config['process']['peak_working_bytes']/1e6:.2f}")
    controls = load(OUT/"native/controls.json")
    out.extend(["", f"Native controls verified {len(controls['actions'])} actions, including two worker replacements and exactly one manual tick while paused."])
    table(out, ("Stage", "Working set MB", "Commit MB"))
    for r in controls["live_memory"]:
        row(out, r["stage"], f"{r['working_bytes']/1e6:.2f}", f"{r['commit_bytes']/1e6:.2f}")


def main():
    report = ["# Parallel contact solver measurement tables", "",
              "Baseline c738abbd76dcd21d7be4bfd1eac7c8ca775099a3. Host Intel Core i9-12900KF. "
              "Raw records and distributions are in the adjacent evidence directories."]
    for section in (scaling, existing, sustained, stability, topology, native):
        section(report)
    (OUT/"comparative-results.md").write_text("\n".join(report) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
