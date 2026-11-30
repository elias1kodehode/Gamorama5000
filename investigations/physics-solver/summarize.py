"""Independently audit a sealed solver archive and summarize its raw records."""
import csv
import json
import math
import sys
from collections import Counter, defaultdict
from datetime import datetime
from pathlib import Path
from statistics import mean, median

from run_evaluation import PHASES, load, sha, success


def tagged(lines, tag):
    header = next((line.split(",")[1:] for line in lines if line.startswith(tag+"_columns,")), None)
    if header is None:
        return []
    assert len(header) == len(set(header))
    return [dict(zip(header, line.split(",")[1:], strict=True))
            for line in lines if line.startswith(tag+",")]


def dump(root, name, rows):
    with (root/name).open("w", newline="", encoding="utf-8") as file:
        if rows:
            columns = list(dict.fromkeys(k for row in rows for k in row))
            writer = csv.DictWriter(file, fieldnames=columns)
            writer.writeheader()
            writer.writerows(rows)


def stats(values):
    ordered = sorted(values)
    n = len(ordered)
    return dict(samples=n, min_ns=ordered[0], max_ns=ordered[-1],
                mean_ns=mean(ordered), median_ns=median(ordered),
                p95_ns=ordered[math.ceil(.95*n)-1] if n >= 20 else None,
                p99_ns=ordered[math.ceil(.99*n)-1] if n >= 100 else None)


def sim_summary(case, raw, complete):
    _, fixture, variant, hz, seconds, seed = case["args"]
    hz, seconds, seed = map(int, (hz,seconds,seed))
    steps = tagged(raw,"step")
    if not steps:
        assert not complete
        return None, [], [], [], []
    meta = next(s.split(",") for s in raw if s.startswith("meta,"))
    _, recorded_fixture, recorded_variant, rate, duration, recorded_seed, velocity, position, warm, _, scale = meta
    assert (recorded_fixture, recorded_variant, int(rate), int(duration), int(recorded_seed)) == (fixture,variant,hz,seconds,seed)
    velocity, position, warm = map(int, (velocity,position,warm))
    base = dict(id=case["id"],phase=case["phase"],fixture=fixture,variant=variant,hz=hz,seconds=seconds,
                seed=seed,velocity_sweeps=velocity,position_sweeps=position,warm=warm,shape_scale_m=float(scale))
    assert len(steps) <= hz*seconds
    assert [int(r["tick"]) for r in steps] == list(range(1,len(steps)+1))
    for r in steps:
        assert all(math.isfinite(float(v)) for k,v in r.items() if k != "state_digest")
        assert int(r["dynamic"]) <= int(r["bodies"]) <= 96
        assert int(r["points"]) <= 2*int(r["manifolds"]) <= 2*int(r["candidates"])
        assert int(r["hit"])+int(r["miss"])+int(r["rejected"]) == warm*int(r["points"])
        assert float(r["negative_impulse"]) == 0 and 0 <= float(r["cone_impulse"]) < 1e-10
        assert float(r["max_beyond_m"]) <= float(r["post_max_m"])
    stable = 0
    settled = None
    for r in steps:
        if float(r["max_v_mps"]) <= 0.05 and float(r["max_omega_radps"]) <= 0.08:
            stable += 1
            if stable == hz and settled is None:
                settled = int(r["tick"])+1-hz
        else:
            stable = 0
    if complete:
        assert len(steps) == hz*seconds
        assert raw[-1] == f"complete,{len(steps)},{settled if settled is not None else 'unsettled'}"
    after = steps[-1]
    count = sum(int(r["post_points"]) for r in steps)
    result = dict(base,complete=complete,observed_ticks=len(steps),
                  first_settled_seconds=settled/hz if settled is not None else None,
                  pre_peak_m=max(float(r["pre_max_m"]) for r in steps),
                  post_peak_m=max(float(r["post_max_m"]) for r in steps),
                  post_final_m=float(after["post_max_m"]),
                  post_rms_m=math.sqrt(sum(float(r["post_depth_sq_m2"]) for r in steps)/count) if count else 0,
                  beyond_peak_m=max(float(r["max_beyond_m"]) for r in steps),
                  beyond_sum_peak_m=max(float(r["sum_beyond_m"]) for r in steps),
                  peak_points=max(int(r["points"]) for r in steps),
                  peak_manifolds=max(int(r["manifolds"]) for r in steps),
                  drift_m=float(after["max_drift_m"]), drift_peak_m=max(float(r["max_drift_m"]) for r in steps),
                  angle_peak_rad=max(float(r["max_angle_rad"]) for r in steps),
                  lost_peak=max(int(r["lost_layers"]) for r in steps),
                  final_kinetic_j=float(after["kinetic_j"]), final_potential_j=float(after["potential_j"]),
                  final_focus_y_m=float(after["focus_y_m"]), final_focus_x_m=float(after["focus_x_m"]),
                  final_focus_v_x=float(after["focus_vx_mps"]),
                  final_focus_v_y=float(after["focus_vy_mps"]), final_digest=after["state_digest"])
    for key in ("hit","miss","rejected","invalidated","force_work_j","prescribed_work_j","correction_pe_j"):
        result[key] = sum(float(r[key]) for r in steps) if key.endswith("_j") else sum(int(r[key]) for r in steps)
    for key in ("closing_mps","complementarity","stick_mps","correction_m","correction_rad"):
        result[key+"_peak"] = max(float(r[key]) for r in steps)
    if seconds >= 10 and complete:
        window = steps[-5*hz:]
        n = sum(int(r["dynamic"]) for r in window)
        result.update(window_ticks=len(window),window_body_samples=n,
                      resting_v_rms_mps=math.sqrt(sum(float(r["lin_sq"]) for r in window)/n),
                      resting_omega_rms_radps=math.sqrt(sum(float(r["ang_sq"]) for r in window)/n),
                      resting_max_v_mps=max(float(r["max_v_mps"]) for r in window),
                      resting_max_omega_radps=max(float(r["max_omega_radps"]) for r in window),
                      resting_post_m=max(float(r["post_max_m"]) for r in window),
                      resting_angle_rad=max(float(r["max_angle_rad"]) for r in window),
                      resting_lost_layers=max(int(r["lost_layers"]) for r in window))
        if fixture in ("circle-floor","flat-box","stack2","stack5","stack10"):
            v, w, p = (.10,.15,.04) if fixture == "stack10" else (.05,.08,.025)
            result["preregistered_rest_target"] = (
                "pass" if result["resting_v_rms_mps"] <= v and result["resting_omega_rms_radps"] <= w
                and result["resting_post_m"] <= p and result["resting_lost_layers"] == 0 else "fail"
            )
    convergence = tagged(raw,"residual")
    groups = defaultdict(list)
    for row in convergence:
        t, s = int(row["tick"]), int(row["sweep"])
        assert 1 <= t <= len(steps) and 0 <= s <= velocity
        assert float(row["negative_impulse"]) == 0 and 0 <= float(row["cone_impulse"]) < 1e-10
        if s == velocity:
            assert all(float(row[key]) == float(steps[t-1][key])
                       for key in ("closing_mps","complementarity","cone_impulse","negative_impulse","stick_mps"))
        groups[s].append(row)
    sweep_summary = []
    for s, group in groups.items():
        assert len(group) == len(groups[0])
        summary = dict(base,sweep=s,samples=len(group))
        for key in ("closing_mps","complementarity","stick_mps"):
            values = [float(r[key]) for r in group]
            summary[key+"_median"] = median(values)
            summary[key+"_max"] = max(values)
        sweep_summary.append(summary)
    memory = [dict(base,**r) for r in tagged(raw,"memory")]
    bounces = []
    if fixture == "bounce":
        for r in steps:
            if float(r["target_mps"]) > 0:
                tick = int(r["tick"])
                old = steps[tick-2]
                incoming = float(old["focus_vy_mps"])-9.81/hz
                target = -0.8*incoming
                assert math.isclose(target,float(r["target_mps"]), rel_tol=2e-10,abs_tol=2e-10)
                actual = float(r["focus_vy_mps"])
                assert math.isclose(actual,target,rel_tol=2e-10,abs_tol=2e-10)
                bounces.append(dict(base,tick=tick,pre_pose_time_s=(tick-1)/hz,
                                    decision_y_m=float(old["focus_y_m"]),incoming_mps=incoming,
                                    target_mps=target,actual_mps=actual,impulse_error_mps=actual-target))
    return result, sweep_summary, memory, bounces, [r["state_digest"] for r in steps]


def perf_summary(case, raw):
    _, layout, target, variant = case["args"]
    meta = next(s.split(",") for s in raw if s.startswith("performance_meta,"))
    _, l, t, v, sweeps, warmup, measured = meta
    assert (l,t,v,warmup,measured) == (layout,target,variant,"8","24")
    assert raw[-1] == "performance_complete,8,24"
    rows = tagged(raw,"performance")
    mem = tagged(raw,"performance_memory")
    assert [r["trial"] for r in rows] == [r["trial"] for r in mem]
    assert [int(r["trial"]) for r in rows] == list(range(1 if layout == "step" else 0,33))
    warm = [r for r in rows if r["phase"] == "warmup"]
    taken = [r for r in rows if r["phase"] == "measured"]
    assert len(warm) == 8 and len(taken) == 24
    assert all(int(r["points"]) > 0 for r in taken)
    if layout != "step":
        expected = int(target)//2 if variant == "warm8-one" else int(target)
        assert all(int(r["points"]) == expected for r in taken)
    for r, m in zip(rows,mem,strict=True):
        assert r["phase"] == m["phase"]
        times = ("forces","broad","geometry","order","resolve","prepare","matching","warm",
                 "velocity","integrate","position","update","total","audit")
        assert all(0 <= int(r[k]) <= int(r["total"]) for k in times)
        assert int(r["audit"]) == 0
        assert all(0 <= int(m[name+"_live"]) <= int(m[name+"_reserved"]) for name in ("body","row","cache","temp"))
    base = dict(id=case["id"],layout=layout,target=int(target),variant=variant,velocity_sweeps=int(sweeps))
    normalized = [int(r["velocity"])/(int(r["points"])*int(sweeps)) for r in taken]
    med_points = median(int(r["points"]) for r in taken)
    med_manifolds = median(int(r["manifolds"]) for r in taken)
    summary = [dict(base,stage=k,actual_points=med_points,manifolds=med_manifolds,
                    **stats([int(r[k]) for r in taken])) for k in times]
    summary.append(dict(base,stage="velocity_per_point_per_sweep",actual_points=med_points,
                        manifolds=med_manifolds,**stats(normalized)))
    return summary, [dict(base,**r) for r in rows], [dict(base,**r) for r in mem]


def audit(root):
    manifest_file = root/"manifest.json"
    manifest = load(manifest_file)
    seal = sha(manifest_file)
    assert seal == (root/"manifest.sha256").read_text(encoding="ascii").strip()
    assert sha(root/"contract-a.md") == manifest["contract_sha256"]
    assert sha(root/"protected-sha256.txt") == manifest["protected_hashes_sha256"]
    for name, digest in manifest["source"].items():
        assert sha(Path(name)) == digest, name
    case_by_id = {c["id"]:c for c in manifest["cases"]}
    attempts = [load(p) for p in (root/"attempts").glob("*.json")]
    attempts.sort(key=lambda r: r["started_utc"])
    latest = {r["id"]:r for r in attempts}
    assert set(latest) == set(case_by_id)
    assert all(r["status"] not in ("running","interrupted") for r in latest.values())
    assert sum(p.stat().st_size for p in (root/"raw").glob("*.txt")) <= manifest["max_raw_bytes"]
    assert len({(r["id"],r["attempt"]) for r in attempts}) == len(attempts)
    assert {r["raw"] for r in attempts if r["raw_sha256"]} == {
        p.relative_to(root).as_posix() for p in (root/"raw").glob("*.txt")
    }
    original_order = {c["id"]:i for i,c in enumerate(manifest["cases"])}
    observed_order = [original_order[r["id"]] for r in attempts if r["status"] != "interrupted"]
    assert observed_order == sorted(observed_order)
    for a,b in zip(attempts,attempts[1:]):
        if "ended_utc" in a:
            assert datetime.fromisoformat(a["ended_utc"]) <= datetime.fromisoformat(b["started_utc"])
    for phase in PHASES:
        checkpoint = load(root/f"checkpoint-{phase}.json")
        assert checkpoint["manifest_sha256"] == seal
        wanted = [c["id"] for c in manifest["cases"] if c["phase"] == phase]
        assert checkpoint["ids"] == wanted
        assert checkpoint["counts"] == Counter(latest[i]["status"] for i in wanted)

    tables = defaultdict(list)
    digests = {}
    for attempt in attempts:
        case = case_by_id[attempt["id"]]
        assert all(attempt[k] == v for k,v in case.items())
        assert attempt["invocation"] == [manifest["executable"],*case["args"]]
        tables["attempt-ledger.csv"].append(dict(attempt, invocation=json.dumps(attempt["invocation"])))
        if not attempt["raw_sha256"]:
            continue
        path = root/attempt["raw"]
        assert sha(path) == attempt["raw_sha256"]
        if latest[case["id"]] is not attempt:
            continue
        body = path.read_bytes()
        raw = body.decode("utf-8").splitlines()
        status = attempt["status"]
        if status == "complete":
            assert success(body) and attempt.get("exit_code",0) == 0
        else:
            assert status != "expected-rejection" or (
                attempt["expected"] == "invalid" and "status=incomplete" in raw[-1])
            tables["failures.csv"].append(dict(id=case["id"],phase=case["phase"],status=status,
                                               raw=attempt["raw"],detail=" | ".join(raw[-2:])))
        if case["args"][0] == "analytical":
            analytical = tagged(raw,"analytical")
            for r in analytical:
                observed,expected,tol = (float(r[k]) for k in ("observed","expected","tolerance"))
                assert math.isclose(tol,2e-10*max(1,abs(expected)),rel_tol=1e-14)
                assert r["pass"] == "1" and abs(observed-expected) <= tol
            assert len(analytical) == 55
            tables["analytical.csv"].extend(analytical)
        elif case["args"][0] == "simulate":
            result,convergence,memory,bounces,states = sim_summary(case,raw,status=="complete")
            if result:
                tables["stability.csv"].append(result)
                tables["convergence.csv"].extend(convergence)
                tables["stability-memory.csv"].extend(memory)
                tables["bounce-impacts.csv"].extend(bounces)
                digests[case["id"]] = states
        elif status == "complete":
            summary, samples, memory = perf_summary(case,raw)
            tables["performance-summary.csv"].extend(summary)
            tables["performance-samples.csv"].extend(samples)
            tables["performance-memory.csv"].extend(memory)
    canonical, permuted, reverse = (digests.get(f"stack5-{v}-60hz",[]) for v in ("warm8","permuted8","reverse8"))
    assert canonical and canonical == permuted and canonical != reverse
    tables["determinism.csv"].append(dict(case="stack5", matched_ticks=len(canonical),
        first_reverse_difference=next(i for i,(a,b) in enumerate(zip(canonical,reverse),1) if a != b)))
    for name, rows in tables.items():
        dump(root,name,rows)
    print(f"Audited {len(attempts)} records; {sum(int(r['observed_ticks']) for r in tables['stability.csv'])} step rows.")
    print(Counter(r["status"] for r in latest.values()))
    print("Analytical rows",len(tables["analytical.csv"]),
          "measured performance samples",sum(r["phase"] == "measured" for r in tables["performance-samples.csv"]))
    print("Deterministic canonical replay",len(canonical),"ticks; reverse order diverges on tick",
          tables["determinism.csv"][0]["first_reverse_difference"])


if __name__ == "__main__":
    audit(Path(sys.argv[1]))
