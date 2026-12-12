"""Record independent-island scaling, legacy replays and connected graph research."""

import argparse
from collections import Counter
import json
from pathlib import Path
import random

from physics_parallel_execution import CANDIDATE, COUNTS, ROOT, run, write

OUT = ROOT / "evidence/physics-parallel-solver"
BASE = ROOT / "target/physics-parallel-solver/baseline"
FIXTURES = (
    ("stacks", 32, 4, 60, 8), ("stacks", 128, 8, 60, 8), ("stacks", 384, 8, 60, 8),
    ("stacks", 512, 8, 60, 8), ("stacks", 1024, 8, 60, 8), ("stacks", 1024, 8, 60, 16),
    ("floor", 256, 4, 120, 8), ("small", 512, 1, 60, 16),
    ("moving", 512, 4, 60, 16), ("pile", 256, 1, 60, 16),
    ("mixed", 256, 8, 60, 16), ("ccd", 256, 1, 60, 16),
    ("ccd", 1024, 1, 120, 16), ("sensors", 256, 1, 60, 16),
    ("rotors", 512, 1, 60, 16),
)
FIELDS = ("commit", "physical", "points", "velocity_work", "cache_hits", "corrections",
          "impacts", "advances", "angular_samples", "ccd_work", "sensor_transitions",
          "sensor_gaps", "digest", "max_speed", "max_angular", "kinetic", "max_contact_depth",
          "center_drift", "max_displacement", "outcome")
ROTATION = ("digest", "outcome", "samples", "impacts", "candidates",
            "angular_tests", "advances", "proofs", "exclusions")
FACTORY = ("digest", "outcome", "impacts", "transitions", "gaps", "angular_samples",
           "sensor_samples", "bodies", "batches", "groups", "largest_group", "peak_group_batches")


def save(out, filename, value):
    (out / filename).write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def sample(out, binary_dir, example, args, tag, fields, known):
    raw, data, metrics = run(binary_dir / f"{example}.exe", args)
    write(out, tag, data, raw, metrics)
    replay = [tuple(row[k] for k in fields) for row in data]
    if known is not None:
        assert replay == known, (tag, next((pair for pair in zip(replay, known)
                                            if pair[0] != pair[1]), None))
    return replay


def scaling(out, candidate, trials):
    rng = random.Random(134)
    known = {}
    for trial in range(trials):
        order = list(FIXTURES)
        rng.shuffle(order)
        for scene, count, height, hz, iters in order:
            case = f"{scene}-{count}-{height}-{hz}-{iters}"
            configs = [(0, "serial"), *( (n, "solver") for n in COUNTS[1:] )]
            if scene in ("ccd", "rotors", "sensors"):
                configs += [(8, "geometry"), (8, "both")]
            if trial % 2:
                configs.reverse()
            for n, mode in configs:
                known[case] = sample(out, candidate, "physics_parallel_solver",
                    [scene, count, height, hz, iters, 120, n, mode],
                    f"{case}-{mode}{n}-{trial}", FIELDS, known.get(case))
            print(case, trial, flush=True)


def existing(out, candidate, trials):
    for trial in range(trials):
        for case in ("factory", "dynamic", "mixed", "linear", "large-on"):
            baseline_configs = [(BASE, 0, None), (BASE, 8, None)]
            configs = baseline_configs + [(candidate, 0, "serial"), (candidate, 8, "geometry"),
                                          (candidate, 8, "solver"), (candidate, 8, "both")]
            known = None
            for directory, n, mode in (configs if trial % 2 == 0 else reversed(configs)):
                args = ["parallel", case, 100, "causal", n]
                if mode is not None:
                    args.append(mode)
                label = mode or "baseline"
                known = sample(out, directory, "physics_rotational_ccd", args,
                               f"rotation-{case}-{label}{n}-{trial}", ROTATION, known)
        for case in ("free", "sparse", "stack", "dense", "bounce"):
            fields = ("tick", "physical", "points")
            known = None
            builds = [("baseline", BASE), ("candidate", candidate)]
            if trial % 2:
                builds.reverse()
            for label, directory in builds:
                known = sample(out, directory, "physics_materials", [case, "default", 280, "timing"],
                               f"default-{case}-{label}-{trial}", fields, known)
            sample(out, candidate, "physics_materials", [case, "default", 280, "timing", 8],
                   f"default-{case}-solver-{trial}", fields, known)


def sustained(out, candidate, trials):
    for trial in range(trials):
        for ratio in (4, 25, 50, 75, 100):
            settings = [(candidate, 0, "serial"), (BASE, 0, "baseline"), (candidate, 8, "geometry"),
                        (candidate, 8, "solver"), (candidate, 8, "both")]
            known = None
            for directory, n, mode in (settings if trial % 2 == 0 else reversed(settings)):
                args = ["factory", 240, 256, ratio, 360, "ordinary", "causal", n]
                if directory != BASE:
                    args.append(mode)
                known = sample(out, directory, "physics_performance", args,
                               f"factory-{ratio}-{mode}-{trial}", FACTORY, known)


def stability(out, candidate, trials):
    cases = (("stacks", 128, 8, 30, 16), ("stacks", 96, 12, 60, 16),
             ("stacks", 1, 1, 60, 8), ("floor", 256, 4, 120, 8),
             ("moving", 256, 4, 240, 16), ("pile", 128, 1, 60, 16),
             ("sensors", 256, 1, 60, 16))
    for case in cases:
        label = "-".join(map(str, case))
        known = None
        for n in (1, 4, 16):
            known = sample(out, candidate, "physics_parallel_solver",
                           [*case, 240, n, "observe"], f"{label}-{n}-0", FIELDS, known)


def verify(out, candidate, trials):
    import physics_ccd_scalability as old

    old.BASE = BASE
    old.EVIDENCE = OUT
    old.regressions(candidate, False)
    for mode in ("legacy", "causal"):
        known = None
        for label, directory in (("baseline", BASE), ("candidate", candidate)):
            raw, data, metrics = run(directory / "physics_performance.exe", ["scalability", mode])
            write(out, f"scalability-{mode}-{label}", data, raw, metrics)
            replay = [{k: v for k, v in row.items() if k != "step_ns"} for row in data]
            if known is None:
                known = replay
            conditions = {(r["hz"], r["count"], r["ratio"], r["layout"]) for r in replay}
            assert len(conditions) == 182 and len(replay) == 546 and replay == known, mode


def connected(out, candidate, trials):
    for scene, count, height in (("pile", 256, 1), ("mixed", 256, 8),
                                 ("stacks", 512, 8), ("rotors", 512, 1)):
        for tick in (1, 40):
            label = f"{scene}-{count}-{tick}"
            raw, data, metrics = run(candidate / "physics_parallel_solver.exe",
                                     [scene, count, height, 60, 16, tick, 1, "graph"])
            write(out, label, data, raw, metrics)
            groups = {}
            for r in data:
                groups.setdefault(int(r["island"]), []).append(
                    ({int(r["a"]), int(r["b"])} - {-1}, int(r["points"]))
                )
            summary = [{"island": i, **graph(group)} for i, group in groups.items()]
            save(out, f"{label}-scheduling.json", summary)
    save(out, "alternative-1d.json", alternative())


def topology(out, candidate, trials):
    cpu = json.loads((OUT / "baseline/topology.json").read_text(encoding="utf-8-sig"))
    sets = cpu["cpu_sets"]
    assert sets and {row["group"] for row in sets} == {0}
    performance = max(row["efficiency"] for row in sets)
    fast = [row for row in sets if row["efficiency"] == performance]
    one = {}
    for row in fast:
        one.setdefault(row["core"], row["logical"])
    masks = {"os": None, "p-logical": sum(1 << row["logical"] for row in fast),
             "p-physical": sum(1 << cpu for cpu in one.values())}
    known = None
    for trial in range(trials):
        for n in (8, 16):
            for label in (masks if trial % 2 == 0 else reversed(masks)):
                raw, data, metrics = run(candidate / "physics_parallel_solver.exe",
                    ["stacks", 1024, 8, 60, 16, 120, n, "solver"], masks[label])
                write(out, f"{n}-{label}-{trial}", data, raw, metrics)
                replay = [tuple(r[k] for k in FIELDS) for r in data]
                if known is None:
                    known = replay
                assert replay == known


def graph(groups):
    """First-fit colors can reorder dependent rows. DAG depth preserves their order."""
    colors = []
    waves = Counter()
    last = {}
    reordered = 0
    for endpoints, points in groups:
        dependencies = [last[body] for body in endpoints if body in last]
        wave = 1 + max((depth for depth, _ in dependencies), default=0)
        color = next((i for i, used in enumerate(colors) if endpoints.isdisjoint(used)), len(colors))
        if color == len(colors):
            colors.append(set())
        colors[color].update(endpoints)
        reordered += sum(color < prior for _, prior in dependencies)
        waves[wave] += points
        for body in endpoints:
            last[body] = (wave, color)
    return dict(groups=len(groups), dynamic_bodies=len(last), greedy_colors=len(colors),
                reordered_dependencies=reordered, ordered_waves=len(waves),
                width_by_wave=list(waves.values()), peak_width=max(waves.values()))


def alternative():
    # Unit masses, frictionless and inelastic. First-fit colors are 0, 1, 0.
    pairs = [(0, 1), (1, 2), (2, 3)]
    initial = [3.0, 1.0, 0.5, -1.0]
    result = {}
    for steps in (1, 2, 4, 8, 16):
        for name, order in (("serial", [0, 1, 2]), ("colored", [0, 2, 1]), ("jacobi", [0, 1, 2])):
            velocities = initial.copy()
            impulses = [0.0] * 3
            for _ in range(steps):
                read = velocities.copy() if name == "jacobi" else velocities
                for i in order:
                    a, b = pairs[i]
                    impulse = max(0., impulses[i] + (read[a] - read[b]) / 2)
                    change = impulse - impulses[i]
                    velocities[a] -= change
                    velocities[b] += change
                    impulses[i] = impulse
            result[f"{name}-{steps}"] = dict(velocities=velocities, impulses=impulses,
                momentum=sum(velocities), kinetic=sum(v*v/2 for v in velocities),
                maximum_closing=max([0., *(velocities[a]-velocities[b] for a,b in pairs)]))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    phases = (scaling, existing, sustained, stability, verify, connected, topology)
    parser.add_argument("phase", choices=[fn.__name__ for fn in phases])
    parser.add_argument("--candidate", type=Path, default=CANDIDATE)
    parser.add_argument("--trials", type=int, default=3)
    options = parser.parse_args()
    out = OUT / options.phase
    out.mkdir(parents=True, exist_ok=True)
    globals()[options.phase](out, options.candidate, options.trials)


if __name__ == "__main__":
    main()
