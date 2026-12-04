"""Summarize raw authoritative replay and rotated CPU measurements."""

import csv
import json
import math
from pathlib import Path
from statistics import median

from run import ROOT, save

TIMINGS = ("step_ns", "prepare_ns", "matching_ns", "warm_ns", "velocity_ns", "refresh_ns")
MEMORY = ("rollback_reserved", "constraint_reserved", "cache_reserved", "prepared_live", "cache_live")
MODES = ("baseline", "production")


def physical(path):
    cases = {}
    pulses = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        kind, fixture, *row = line.split("|")
        if kind == "case":
            name, hz, e, seconds, ticks, digest, first, depth_samples, _, failure = row
            cases[fixture] = dict(name=name, hz=int(hz), restitution=float(e), limit_s=int(seconds),
                                  committed=int(ticks), digest=digest, first_contact_tick=int(first),
                                  prepared=int(depth_samples), failure=failure, bodies=[])
        elif kind == "body":
            index, last, escape, drift, travel, peak_ke, peak_spin, pose, velocity, _, tail, final, spin, height, rebound = row
            v2, w2, trans, rot, potential = json.loads(tail)
            cases[fixture]["bodies"].append(dict(body=int(index), last_moving=int(last), escape_tick=int(escape),
                drift_x=float(drift), travel_x=float(travel), peak_kinetic=float(peak_ke), peak_spin=float(peak_spin),
                final_xy=json.loads(pose), final_velocity=json.loads(velocity), final_spin=float(spin),
                final_energy=json.loads(final)[2:], rebound_peak_y=float(height) if math.isfinite(float(height)) else None,
                first_outgoing=json.loads(rebound),
                tail_linear_rms=math.sqrt(v2), tail_angular_rms=math.sqrt(w2),
                tail_kinetic_j=trans + rot, tail_potential_j=potential))
        elif kind == "measured":
            points, maximum, squared, suppressed = map(float, row)
            case = cases[fixture]
            assert points == case["prepared"] or case["failure"]
            case.update(penetration_max_m=maximum, penetration_rms_m=math.sqrt(squared / max(points, 1)),
                        suppressed=int(suppressed))
        elif kind == "pulse":
            tick, pose, velocity, spin, suppression_count, last = row
            pulses.setdefault(fixture, []).append(dict(tick=int(tick), xy=json.loads(pose),
                linear=json.loads(velocity), angular=float(spin), suppression_count=int(suppression_count),
                last_suppressed_closing_gravity_target=json.loads(last)))
        else:
            raise ValueError(kind)
    for fixture, row in cases.items():
        last = max(b["last_moving"] for b in row["bodies"])
        row["settled_s"] = None if row["failure"] or last + row["hz"] > row["committed"] else last / row["hz"]
        if fixture in pulses:
            row["pulse"] = pulses[fixture]
    return cases


def stats(values):
    values = sorted(values)
    return {"median": median(values), "p95": values[math.ceil(0.95 * len(values)) - 1]}


def profile(directory, labels=MODES):
    per_round = []
    aggregate = {}
    for label in labels:
        workloads = {}
        for file in sorted(directory.glob(f"{label}-*.csv")):
            trial = {}
            with file.open(encoding="utf-8", newline="") as stream:
                for row in csv.DictReader(stream):
                    trial.setdefault(row["workload"], []).append(row)
            assert len(trial) == 4
            for workload, rows in trial.items():
                assert len(rows) == 360
                workouts = workloads.setdefault(workload, [])
                workouts.extend(rows)
                for timing in TIMINGS:
                    per_round.append(dict(implementation=label, round=int(file.stem.rsplit("-", 1)[-1]),
                        workload=workload, stage=timing, **stats(int(row[timing]) for row in rows)))
        aggregate[label] = {name: {"samples": len(rows),
            "timings_ns": {key: stats(int(r[key]) for r in rows) for key in TIMINGS},
            "peak_bytes": {key: max(int(r[key]) for r in rows) for key in MEMORY},
            "median_rows_groups_pairs_hits": {key: median(int(r[key]) for r in rows)
                for key in ("points", "groups", "two_rows", "hits")}}
            for name, rows in workloads.items()}
    comparisons = {}
    for name, entries in aggregate["production"].items():
        base = aggregate["baseline"][name]
        values = {}
        for stage in TIMINGS:
            a, b = (entries["timings_ns"][stage], base["timings_ns"][stage])
            values[stage] = {key: (a[key] / b[key] - 1) * 100 for key in a}
            sample = {label: {r["round"]: r for r in per_round if r["implementation"] == label and
                              r["workload"] == name and r["stage"] == stage} for label in MODES}
            for key in a:
                delta = [100 * (row[key] / sample["baseline"][n][key] - 1) for n, row in sample["production"].items()]
                values[stage][f"round_{key}_percent"] = delta
        comparisons[name] = values
    return per_round, aggregate, comparisons


def write_csv(path, rows):
    with path.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)


def main():
    dest = ROOT / "analysis"
    dest.mkdir(exist_ok=True)
    records = {}
    for label in MODES:
        path = ROOT / "replays-final" / label
        records[label] = {name: physical(path / f"{name}.psv") for name in ("matrix", "supplement", "general")}
    save(dest / "physical.json", records)
    rows = []
    for label, suites in records.items():
        for fixture, row in suites["general"].items():
            body, = row["bodies"]
            rows.append(dict(implementation=label, fixture=fixture, settled_s=row["settled_s"],
                observed_s=row["committed"] / row["hz"], failure=row["failure"], suppressed=row["suppressed"],
                penetration_rms_m=row["penetration_rms_m"], penetration_max_m=row["penetration_max_m"],
                **{key: body[key] for key in ("drift_x", "rebound_peak_y", "tail_linear_rms", "tail_angular_rms",
                                               "tail_kinetic_j", "tail_potential_j")}))
    write_csv(dest / "generalization.csv", rows)
    for source, stem in [("performance-final", "performance"), ("performance-release", "performance-before-inline")]:
        perf = ROOT / source
        if (perf / "layout.json").exists():
            per_round, aggregate, comparisons = profile(perf)
            write_csv(dest / f"{stem}-rounds.csv", per_round)
            save(dest / f"{stem}.json", {"aggregate": aggregate, "percent_change": comparisons})
    control = ROOT / "matching-final"
    if (control / "layout.json").exists():
        labels = (*MODES, "retained-flag-original-matching")
        rounds, aggregate, _ = profile(control, labels)
        write_csv(dest / "matching-control-rounds.csv", rounds)
        save(dest / "matching-control.json", {workload: {label: aggregate[label][workload] for label in labels}
             for workload in aggregate["baseline"]})


if __name__ == "__main__":
    main()
