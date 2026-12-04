"""Analyze committed bodies and contact rows from the isolated trace matrix."""

import argparse
from collections import Counter, defaultdict
import csv
import gzip
import json
import math
from pathlib import Path

WINDOWS = [(0, 5), (5, 30), (30, 60), (60, 120), (120, 240), (240, 480), (480, 900), (900, 1800)]
EXTENTS = {2: (.55, .45), 3: (.65, .40)}
FLOOR = (10.0 - 9.6, 10.0 + 9.6)
ENERGY_TOLERANCE = 1e-10
STILL_SPEED = 1e-4


def kinetic(state):
    return state[6] + state[7]


def total(state):
    return kinetic(state) + state[8]


def window_summary(samples):
    first, last = samples[0][1], samples[-1][1]
    speeds = [math.hypot(*s[3:5]) for _, s in samples]
    angular = [abs(s[5]) for _, s in samples]
    translational = [s[6] for _, s in samples]
    rotational = [s[7] for _, s in samples]
    potential = [s[8] for _, s in samples]
    totals = [total(s) for _, s in samples]
    rms = lambda values: math.sqrt(math.fsum(v * v for v in values) / len(values))
    average = lambda values: math.fsum(values) / len(values)
    return {
        "first_tick": samples[0][0], "last_tick": samples[-1][0], "samples": len(samples),
        "x_first_m": first[0], "x_last_m": last[0], "x_displacement_m": last[0] - first[0],
        "x_travel_m": math.fsum(abs(b[1][0] - a[1][0]) for a, b in zip(samples, samples[1:])),
        "linear_rms_mps": rms(speeds), "max_linear_mps": max(speeds),
        "angular_rms_radps": rms(angular), "max_angular_radps": max(angular),
        "translational_kinetic_mean_j": average(translational),
        "rotational_kinetic_mean_j": average(rotational),
        "potential_mean_j": average(potential),
        "total_energy_first_j": totals[0], "total_energy_last_j": totals[-1],
        "total_energy_min_j": min(totals), "total_energy_max_j": max(totals),
    }


def inspect(case, root):
    hz = case["hz"]
    dynamics = defaultdict(list)
    contacts = Counter()
    per_body = defaultdict(Counter)
    last_floor = {}
    floor_end = {}
    maximal = {}
    invalid = Counter()
    prior_points = prior_pairs = set()
    sample_rows = []
    pending = defaultdict(list)
    first_rollback = first_bad_pose = None
    attempted_ticks = Counter()
    admitted = Counter()
    previous = {}
    wait = False

    def complete(tick):
        nonlocal prior_points, prior_pairs
        post = {int(row[0]): tuple(map(float, row[1:])) for row in pending["commit"]}
        # An attempt may fail without any committed state or contacts.
        if not post:
            return
        forces = {int(row[0]): tuple(map(float, row[1:])) for row in pending["forces"]}
        solved = {int(row[0]): tuple(map(float, row[1:])) for row in pending["solved_velocity"]}
        points, pairs = set(), set()
        impulse = {tuple(row[:3]): list(map(float, row[3:])) for row in pending["solved_impulse"]}
        warm = {tuple(row[:3]): (row[3] == "true", *map(float, row[4:])) for row in pending["warm"]}
        for numbers in pending["prepared"]:
            key = tuple(numbers[:3])
            pair = key[:2]
            points.add(key)
            pairs.add(pair)
            a, b = map(int, pair)
            ax, ay, bx, by, depth, nx, ny, closing, target, normal_k, tangent_k = map(float, numbers[3:])
            matched, cached_normal, cached_tangent = warm[key]
            normal, tangent = impulse[key]
            positive = target > 0
            suffix = "after_5s" if tick > hz * 5 else "first_5s"
            contacts["points"] += 1
            for slot in [i + 1 for i in (a, b) if i != 0]:
                group = per_body[slot]
                group["points_" + suffix] += 1
                group["warm_matches_" + suffix] += int(matched)
                group["positive_targets_" + suffix] += int(positive)
                group["target_on_persistent_pair_" + suffix] += int(positive and pair in prior_pairs)
                group["target_on_persistent_feature_" + suffix] += int(positive and key in prior_points)
                group["target_on_reintroduced_pair_" + suffix] += int(positive and pair not in prior_pairs)
                group["active_target_on_persistent_pair_" + suffix] += int(
                    positive and pair in prior_pairs and normal > 0.0)
                group["max_depth_m"] = max(depth, group["max_depth_m"])
                group["max_normal_impulse_ns"] = max(normal, group["max_normal_impulse_ns"])
                group["max_friction_impulse_ns"] = max(abs(tangent), group["max_friction_impulse_ns"])
                if a == 0:
                    last_floor[slot] = tick
            if positive:
                contacts["targets"] += 1
                contacts["persistent_pair_targets"] += int(pair in prior_pairs)
                contacts["persistent_feature_targets"] += int(key in prior_points)
                contacts["targets_matched_warm"] += int(matched)
                if key in prior_points and "persistent" not in maximal:
                    maximal["persistent"] = {
                        "tick": tick, "collider_pair": [a, b], "features": key[2], "closing_mps": closing,
                        "target_mps": target, "penetration_m": depth, "normal": [nx, ny],
                        "witness_a": [ax, ay], "witness_b": [bx, by],
                        "normal_effective_inverse_mass": normal_k, "tangent_effective_inverse_mass": tangent_k,
                        "warm_normal_ns": cached_normal, "warm_friction_ns": cached_tangent,
                        "final_normal_ns": normal, "final_friction_ns": tangent,
                    }
                if "max_target" not in maximal or target > maximal["max_target"]["target_mps"]:
                    maximal["max_target"] = {"tick": tick, "collider_pair": [a, b],
                                             "features": key[2], "closing_mps": closing, "target_mps": target}
            if (positive and tick > hz * 5 and pair in prior_pairs and normal > 0.0
                    and "persistent_pair_after_5s" not in maximal):
                maximal["persistent_pair_after_5s"] = {
                    "tick": tick, "collider_pair": [a, b], "features": key[2],
                    "closing_mps": closing, "target_mps": target, "penetration_m": depth,
                    "warm_match": matched, "warm_normal_ns": cached_normal, "warm_friction_ns": cached_tangent,
                    "final_normal_ns": normal, "final_friction_ns": tangent,
                }
            if b != 0 and a != 0 and (a, b) not in prior_pairs:
                sample_rows.append((tick, a, b, closing, target, normal, tangent))

        for row in pending["cache_report"]:
            for name, value in zip(["prepared", "hits", "misses", "rejected", "invalidated",
                                    "position_geometry_checks", "correction_points"], map(int, row)):
                contacts[name] += value
        for slot, state in post.items():
            dynamics[slot].append((tick, state))
            x, y, angle, vx, vy, omega, *_ = state
            hx, hy = EXTENTS[slot]
            extent_x = hx * abs(math.cos(angle)) + hy * abs(math.sin(angle))
            group = per_body[slot]
            if (x - extent_x > FLOOR[1] or x + extent_x < FLOOR[0]) and slot not in floor_end:
                floor_end[slot] = {"tick": tick, "pose": [x, y, angle], "velocity": [vx, vy, omega],
                                   "horizontal_aabb": [x - extent_x, x + extent_x]}
            if slot not in previous:
                continue
            if tick > hz * 5:
                dke = kinetic(solved[slot]) - kinetic(forces[slot])
                position_work = 9.81 * (y - (previous[slot][1] + solved[slot][4] / hz))
                group["solve_kinetic_gain_sum_j"] += max(dke, 0.0)
                group["solve_kinetic_loss_sum_j"] += min(dke, 0.0)
                group["position_potential_gain_sum_j"] += max(position_work, 0.0)
                group["position_potential_loss_sum_j"] += min(position_work, 0.0)
                group["solve_kinetic_gain_ticks"] += int(dke > ENERGY_TOLERANCE)
                group["net_energy_gain_ticks"] += int(total(state) - total(previous[slot]) > ENERGY_TOLERANCE)
                group["max_solve_kinetic_gain_j"] = max(group["max_solve_kinetic_gain_j"], dke)
        previous.update(post)
        prior_points, prior_pairs = points, pairs

    with gzip.open(root / case["trace"], "rt", encoding="utf-8") as stream:
        for line in stream:
            number, kind, *values = line.rstrip("\n").split("|")
            tick = int(number)
            if kind == "attempt":
                attempted_ticks[tick] += 1
                pending.clear()
                wait = True
            elif kind == "cache_report":
                pending[kind].append(values)
                assert wait
                complete(tick)
                wait = False
            elif kind == "rollback":
                invalid["|".join(values)] += 1
                if first_rollback is None:
                    first_rollback = {"tick": tick, "typed_error": values[0]}
            elif kind == "invalid_integrated_pose" and first_bad_pose is None:
                first_bad_pose = {"tick": tick, "pose": values[0], "velocity": values[1]}
            elif kind == "admit":
                _, _, ns, _, planned, completed, failed, unexecuted, discarded = map(int, values)
                admitted["calls"] += 1
                admitted["elapsed_ns"] += ns
                admitted["multi_tick_calls"] += int(planned > 1)
                admitted["committed_ticks"] += completed
                admitted["failed"] += failed
                admitted["unexecuted"] += unexecuted
                admitted["discarded"] += discarded
            else:
                pending[kind].append(values)

    body_summary = {}
    windows = []
    for slot, samples in sorted(dynamics.items()):
        first_moving = [tick for tick, s in samples
                        if math.hypot(*s[3:5]) > STILL_SPEED or abs(s[5]) > STILL_SPEED]
        final_tick, final = samples[-1]
        by_tick = dict(samples)
        row = {
            "committed_ticks": final_tick, "last_above_motion_cutoff_tick": first_moving[-1] if first_moving else None,
            "last_above_motion_cutoff_s": first_moving[-1] / hz if first_moving else None,
            "last_floor_contact_tick": last_floor.get(slot), "horizontal_floor_exit": floor_end.get(slot),
            "final_state": final, "contact_and_energy_counts": dict(per_body[slot]),
        }
        last = last_floor.get(slot)
        if last:
            row["last_floor_contact_post_step"] = by_tick[last]
        body_summary[str(slot)] = row
        for low, high in WINDOWS:
            selecting = [(tick, s) for tick, s in samples if low * hz < tick <= high * hz]
            if selecting:
                windows.append({"body_slot": slot, "from_s": low, "through_s": high,
                                **window_summary(selecting)})
    assert all(body["committed_ticks"] == admitted["committed_ticks"] for body in body_summary.values())
    assert contacts["targets_matched_warm"] == 0
    assert admitted["failed"] == sum(invalid.values())
    return {"case": case, "admissions": dict(admitted), "rollbacks": dict(invalid),
            "first_rollback": first_rollback, "first_bad_pose": first_bad_pose,
            "attempts_at_first_failed_tick": attempted_ticks[first_rollback["tick"]] if first_rollback else 0,
            "contacts_total": dict(contacts), "contact_examples": maximal,
            "box_box_episodes_first_20": sample_rows[:20], "bodies": body_summary, "windows": windows}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("headless", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--extra", type=Path)
    args = parser.parse_args()
    roots = [args.headless] + ([args.extra] if args.extra else [])
    entries = [inspect(case, root) for root in roots
               for case in json.loads((root / "runs.json").read_bytes())["cases"] if "trace" in case]
    args.output.mkdir(parents=True, exist_ok=True)
    summary = args.output / "diagnostic-summary.json"
    assert not summary.exists()
    summary.write_text(json.dumps(entries, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    out = args.output / "energy-windows.csv"
    with out.open("x", encoding="utf-8", newline="") as file:
        rows = [dict(trace=e["case"]["trace"], hz=e["case"]["hz"],
                     restitution=e["case"]["restitution"], **window)
                for e in entries for window in e["windows"]]
        writer = csv.DictWriter(file, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    print(f"{len(entries)} full traces, {len(rows)} energy windows, motion cutoff {STILL_SPEED}.")


if __name__ == "__main__":
    main()
