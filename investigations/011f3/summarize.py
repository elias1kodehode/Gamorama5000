"""Read the matched scenario records and produce review tables."""

import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median

CONTACT = ("points", "pairs", "targets", "persistent_targets", "feature_changes", "eligible", "two",
           "suppressed", "zero_target_rows", "warm_hits", "cache_misses", "cache_rejections",
           "active_sets", "fallback", "local_residual", "global_residual", "global_residual_sq",
           "complementarity_product", "min_normal", "depth_sq", "depth_max", "cache_invalidations")
ENERGY = ("gravity_force_dK", "integration_dU", "normal_dK", "friction_dK", "warm_dK", "position_dU")
TIMES = ("prepare_ns", "velocity_ns", "step_ns", "normal_kernel_ns", "tangent_kernel_ns")
MEMORY = ("rollback_reserved", "constraint_reserved", "cache_reserved", "prepared_live", "cache_live")


def finite(s):
    value = float(s)
    return value if math.isfinite(value) else None


def parse(path):
    cases = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        kind, *values = line.split("|")
        if kind == "configuration":
            continue
        key, *row = values
        if kind == "case":
            name, hz, e, sec, ticks, digest, first, points, correction, failure = row
            cases[key] = dict(name=name, hz=int(hz), restitution=float(e), seconds=int(sec),
                              committed=int(ticks), state_digest=digest, first_contact=int(first),
                              prepared=int(points), corrections=int(correction), failure=failure or None,
                              bodies=[])
        elif kind == "body":
            i, last, escaped, net, path_x, peak, angular, position, velocity, full, tail, residual, omega, rebound, first = row
            data = dict(body=int(i), last_moving=int(last), escaped_tick=int(escaped),
                        displacement_x=float(net), travel_x=float(path_x), kinetic_peak=float(peak),
                        angular_peak=float(angular), position=json.loads(position),
                        velocity=json.loads(velocity), omega=float(omega), peak_y_after_contact=finite(rebound),
                        first_contact_vx_vy_omega=json.loads(first))
            for tag, numeric in (("full", full), ("tail", tail), ("final", residual)):
                v2, w2, kt, kr, u = json.loads(numeric)
                data[tag] = dict(linear_rms=math.sqrt(v2), angular_rms=math.sqrt(w2),
                                 kinetic_trans=kt, kinetic_rot=kr, potential=u)
            cases[key]["bodies"].append(data)
        elif kind == "contacts":
            assert len(row) == len(CONTACT)
            report = dict(zip(CONTACT, map(json.loads, row)))
            assert report["min_normal"] == 0
            n = max(1, report["points"])
            report["depth_rms"] = math.sqrt(report["depth_sq"] / n)
            report["global_residual_rms"] = math.sqrt(report["global_residual_sq"] / n)
            cases[key]["contacts"] = report
        elif kind == "energy":
            totals, work, closure, normal, tangent = map(json.loads, row)
            cases[key]["energy"] = dict(zip(ENERGY, totals)) | {
                "kinematic_work_normal_friction_warm": work, "max_solve_energy_closure_j": closure,
                "max_normal_impulse": normal, "max_friction_impulse": tangent,
            }
        else:
            raise AssertionError(kind)
    for case in cases.values():
        hz = case["hz"]
        last = max(b["last_moving"] for b in case["bodies"])
        case["last_moving_s"] = last / hz
        case["settled_s"] = last / hz if not case["failure"] and last + hz <= case["committed"] else None
        assert case["prepared"] == case.get("contacts", {}).get("points", case["prepared"])
    return cases


def stats(values):
    ordered = sorted(values)
    return {"median_ns": median(ordered), "p95_ns": ordered[math.ceil(0.95 * len(ordered)) - 1]}


def performance(path, modes):
    summary = {}
    for mode in modes:
        group = {}
        for log in sorted((path / f"{mode}-plain").glob("performance-*.csv")):
            with log.open(encoding="utf-8", newline="") as stream:
                for row in csv.DictReader(stream):
                    group.setdefault(row["workload"], []).append(row)
        summary[mode] = {}
        for name, rows in group.items():
            assert len(rows) == 540 and all(row["variant"] == mode for row in rows)
            summary[mode][name] = {
                "samples": len(rows),
                "times": {field: stats([int(r[field]) for r in rows]) for field in TIMES},
                "memory": {field: max(int(r[field]) for r in rows) for field in MEMORY},
                "median_groups": median(int(r["groups"]) for r in rows),
                "median_two_points": median(int(r["two_points"]) for r in rows),
                "median_points": median(int(r["points"]) for r in rows),
            }
    if "A" in summary:
        for mode in summary:
            for name, value in summary[mode].items():
                base = summary["A"][name]
                value["delta_median_percent"] = {
                    k: 100 * (value["times"][k]["median_ns"] / base["times"][k]["median_ns"] - 1)
                    for k in TIMES
                }
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    campaign = args.input
    checks = json.loads((campaign / "matrix-verification.json").read_bytes())
    entities = {mode: parse(campaign / f"{mode}-trace/matrix.psv") for mode in checks}
    primary = set("ABCD")
    assert primary <= entities.keys()
    circle_names = [key for key, row in entities["A"].items()
                    if row["name"].startswith(("circle", "threshold"))]
    assert len(circle_names) == 8
    circle_exact = {mode: all(entities[mode][key]["state_digest"] == entities["A"][key]["state_digest"]
                              for key in circle_names) for mode in entities}
    assert all(circle_exact.values())

    def exact_case(key):
        return entities["A"][key]["bodies"][0]["first_contact_vx_vy_omega"][0]
    assert abs(exact_case("circle_wall-60-0.65-2") + 3.9) < 1e-12
    assert exact_case("threshold_below-60-0.65-1") == exact_case("threshold_exact-60-0.65-1") == 0
    assert abs(exact_case("threshold_above-60-0.65-1") + 1.01 * 0.65) < 1e-12
    for mode in entities:
        row = entities[mode]["circle_pair-60-0.65-3"]
        a, b = (body["first_contact_vx_vy_omega"][0] for body in row["bodies"])
        assert abs(a + 3 * b + 2.0) < 1e-12 and abs(b - a - 3.9) < 1e-12

    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "scenarios.json").write_text(json.dumps(entities, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    perf = performance(campaign, entities)
    (args.output / "performance.json").write_text(json.dumps(perf, indent=2) + "\n", encoding="utf-8")
    with (args.output / "comparison.csv").open("w", encoding="utf-8", newline="") as f:
        rows = []
        for mode, collection in entities.items():
            for key, case in collection.items():
                c = case["contacts"]
                body = case["bodies"]
                tail = [b["tail"] for b in body]
                rows.append(dict(mode=mode, fixture=key, commits=case["committed"], failure=case["failure"],
                    last_moving_s=case["last_moving_s"], settled_s=case["settled_s"],
                    escaped=sum(b["escaped_tick"] > 0 for b in body),
                    max_drift_m=max(abs(b["displacement_x"]) for b in body),
                    worst_tail_linear_rms=max(b["linear_rms"] for b in tail),
                    worst_tail_angular_rms=max(b["angular_rms"] for b in tail),
                    tail_kinetic_j=sum(b["kinetic_trans"] + b["kinetic_rot"] for b in tail),
                    peak_body_kinetic_j=max(b["kinetic_peak"] for b in body),
                    depth_max_m=c["depth_max"], depth_rms_m=c["depth_rms"],
                    targets=c["targets"], persistent_targets=c["persistent_targets"], suppressed=c["suppressed"],
                    warm_hits=c["warm_hits"], two=c["two"], eligible=c["eligible"],
                    fallback=sum(c["fallback"]), local_residual=c["local_residual"],
                    global_residual_rms=c["global_residual_rms"]))
        writer = csv.DictWriter(f, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    result = {"circles_exact": circle_exact,
              "case_counts": {mode: len(cases) for mode, cases in entities.items()},
              "failures": {mode: {key: value["failure"] for key, value in cases.items() if value["failure"]}
                           for mode, cases in entities.items()},
              "matrix_and_instrumentation_parity": True, "analytic_circle_response_verified": True}
    (args.output / "verification.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result), flush=True)


if __name__ == "__main__":
    main()
