"""Freeze and run the 009A.2D desktop campaign with Python's standard library."""
import hashlib
import itertools
import json
import math
import msvcrt
from pathlib import Path
import subprocess
import sys
from datetime import datetime, timezone

SOURCE = Path("investigations/physics-broadphase")
CANDIDATES = {
    "reference": ["--candidate", "reference"],
    "grid": ["--candidate", "grid", "--cell", "6", "--large", "64"],
    "sweep": ["--candidate", "sweep", "--axis", "adaptive", "--repair", "4"],
    "tree": ["--candidate", "tree", "--tree-build", "spatial", "--margin", "0.1", "--relative", "0.05"],
}
PHASES = ("primary", "supplemental", "large", "holdout")
FINAL_SEEDS = (20261130, 416993)
AUDIT_SEED = 77219
BUDGETS = {
    "live_colliders": 100000, "dense_colliders": 256, "ticks": 120,
    "trace_operations": 1000000, "raw_encounters_per_tick": 5000000,
    "final_pairs_per_tick": 262144, "retained_exact_pairs": 1048576,
    "reference_examinations": 600000000, "neighborhood_examinations": 60000000,
    "max_sampled_ids": 128, "cooperative_seconds": 20, "supervisor_seconds": 30,
    "grid_memberships": 1048576, "grid_oversized_scan_work": 8000000,
    "tree_nodes": 199999, "tree_tasks": 136, "tree_node_visits": 20000000,
    "sweep_swaps_per_proxy": 4,
}

PRIMARY = [
    ("sparse-still", 100, 8), ("sparse-still", 1000, 8),
    ("sparse-moving", 1000, 8), ("sparse-moving", 10000, 8),
    ("clusters", 1000, 8, "fixed"), ("clusters", 10000, 8, "fixed"),
    ("mixed", 1000, 8), ("mixed", 10000, 8), ("static-heavy", 10000, 8),
    ("coherent", 10000, 8), ("teleports", 10000, 8),
    ("churn-stable", 1000, 8), ("churn-stable", 10000, 8),
    ("churn-pulse", 1000, 8), ("churn-pulse", 10000, 8),
    ("horizontal", 10000, 4), ("vertical", 10000, 4),
    ("boundaries", 100, 2), ("dense", 100, 8), ("dense", 250, 8),
]
SUPPLEMENTAL = [
    ("realistic", 1000, 64), ("long-churn", 1000, 64), ("teleports", 1000, 64),
    ("axis-transition", 512, 64), ("crowded", 512, 8), ("extremes", 192, 8),
]
LARGE = [
    ("sparse-moving", 100000, 2), ("static-heavy", 100000, 2),
    ("horizontal", 100000, 2), ("realistic", 25000, 4),
]
HOLDOUT = [
    (("mixed", 1000, 8, "fixed"), 9191829, "exact"),
    (("teleports", 10000, 8), 724151, "exact"),
    (("vertical", 100000, 2), 731129, "sampled"),
]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def utc():
    return datetime.now(timezone.utc).isoformat()


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def write(path, value):
    pending = path.with_suffix(".pending")
    pending.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")
    pending.replace(path)


def case_id(phase, family, pop, ticks, density, seed):
    return f"{phase}-{family}-{pop}-{ticks}-{density}-{seed}"


def make_cases(development):
    specs = []
    if development:
        specs.extend([
            ("primary", ("boundaries", 100, 2), 12345, "exact", None),
            ("large", ("realistic", 250, 2), 77123, "sampled", None),
        ])
    else:
        for phase, recipes, coverage in [
            ("primary", PRIMARY, "exact"), ("supplemental", SUPPLEMENTAL, "exact"),
            ("large", LARGE, "sampled"),
        ]:
            for recipe, seed in itertools.product(recipes, FINAL_SEEDS):
                specs.append((phase, recipe, seed, coverage, None))
        for seed in FINAL_SEEDS:
            original = case_id("primary", "clusters", 10000, 8, "fixed", seed)
            specs.append(("supplemental", ("clusters", 10000, 4, "fixed"), seed, "exact", original))
        specs.extend(("holdout", recipe, seed, coverage, None) for recipe, seed, coverage in HOLDOUT)

    cases = []
    for index, (phase, recipe, seed, coverage, conditional) in enumerate(specs):
        family, pop, ticks, *density = recipe
        density = density[0] if density else "expanding"
        ident = case_id(phase, family, pop, ticks, density, seed)
        replica_count = 1 if development else 3
        sampled = ["--samples", "32", "--audit-seed", str(AUDIT_SEED)] if coverage == "sampled" else []
        positionals = [family, str(pop), str(ticks), str(seed), density]
        mode = "observe-sampled" if sampled else "observe"
        blocks = []
        for block in range(replica_count):
            optimized = ["grid", "sweep", "tree"]
            rotate = (index + block) % len(optimized)
            order = optimized[rotate:] + optimized[:rotate]
            order.insert((index + block) % 4, "reference")
            blocks.append([{
                "id": f"{ident}-b{block+1}-{candidate}",
                "candidate": candidate, "block": block+1,
                "args": [mode, *positionals, "3", *CANDIDATES[candidate], *sampled],
            } for candidate in order])
        checks = [{
            "id": f"{ident}-initial-{candidate}", "candidate": candidate,
            "args": ["verify", *positionals, "0", *CANDIDATES[candidate]],
        } for candidate in CANDIDATES] if coverage == "exact" else []
        cases.append({
            "id": ident, "phase": phase, "workload": family, "population": pop,
            "ticks": ticks, "density": density, "seed": seed, "coverage": coverage,
            "preflight": ["inspect" if sampled else "preflight", *positionals],
            "analytical_pairs": 0 if family in ("horizontal", "vertical") else (
                pop * (pop-1)//2 if family == "dense" else None),
            "sampling": {"count": 32, "audit_seed": AUDIT_SEED, "ticks": [1, ticks]} if sampled else None,
            "conditional_on_preflight_failure": conditional,
            "initial_checks": checks, "blocks": blocks,
        })
    return cases


def freeze(root, exe, environment, development):
    path = root / "manifest.json"
    if path.exists():
        raise RuntimeError("Manifest already frozen")
    sources = sorted(SOURCE.glob("*.rs")) + sorted(Path("investigations/physics-geometry").glob("*.rs"))
    orchestration = sorted(p for p in (SOURCE/"evaluation").iterdir() if p.is_file())
    protocol = root / "preregistered-protocol.md"
    if not development and "i9-12900KF" not in environment["cpu_model"]:
        raise RuntimeError("The final campaign requires the established i9-12900KF desktop")
    record = {
        "revision": subprocess.check_output(["git","rev-parse","HEAD"], text=True).strip(),
        "frozen_utc": utc(), "development": development,
        "sources": {p.as_posix():sha(p) for p in sources + orchestration},
        "protocol_sha256":sha(protocol), "executable":exe.as_posix(), "executable_sha256":sha(exe),
        "build_flags":["--edition","2024","-C","opt-level=3","-D","warnings"],
        "environment":environment, "candidates":CANDIDATES, "budgets":BUDGETS,
        "processor_model_topology": {"cores":16,"performance_cores":8,"efficient_cores":8,"threads":24,
            "source":"Intel i9-12900KF model specification; no mapping from logical CPU 0 to core type"},
        "warmup_passes":1, "measured_passes":3, "cases":make_cases(development),
        "aggregation": "Nearest rank p95/p99 only with 20/100 samples; launch medians and paired block ratios to fastest complete optimized candidate; no pooled cross-workload scores. Summaries exclude incomplete attempts.",
        "handling": "Retain all raw attempts; never rerun a completed attempt. Replay only interrupted attempts under same hashes. On correctness failure stop execution for review. Conditional shorter cluster companion only for preflight output or oracle retention failure.",
    }
    write(path,record)
    (root/"manifest.sha256").write_text(sha(path)+"\n",encoding="ascii")
    print(f"Frozen {len(record['cases'])} cases; SHA-256 {sha(path)}")


def validate_manifest(root, exe, environment):
    path = root / "manifest.json"
    record = read(path)
    if sha(path) != (root/"manifest.sha256").read_text().strip():
        raise RuntimeError("Manifest hash mismatch")
    if sha(root/"preregistered-protocol.md")!=record["protocol_sha256"]:
        raise RuntimeError("Protocol changed")
    if exe.as_posix()!=record["executable"] or sha(exe)!=record["executable_sha256"]:
        raise RuntimeError("Executable hash mismatch")
    for path,digest in record["sources"].items():
        if sha(Path(path))!=digest:
            raise RuntimeError(f"Frozen source mismatch: {path}")
    for key in ("cpu_model","os_build","parent_mask","verified_child_mask","power_plan","rustc","timer_frequency_hz"):
        if environment[key]!=record["environment"][key]:
            raise RuntimeError(f"Environment differs from freeze: {key}")
    return record


def classify(exit_code, lines, timed_out=False):
    msg = next((line for line in lines if line.startswith("status=incomplete")), "")
    if timed_out or "Deadline" in msg:
        return "deadline-exit", msg or "30 s supervisor elapsed"
    if exit_code==0 and any(line.startswith("complete,") for line in lines):
        return "complete", ""
    if "Faults {" in msg or "Integrity(" in msg or "state replay diverged" in msg:
        return "correctness-failure", msg
    if "final output pairs" in msg or "retained oracle pairs" in msg:
        return "output-budget-exit", msg
    if "Limit(" in msg:
        return "work-budget-exit", msg
    if "Allocation" in msg:
        return "allocation-failure", msg
    return "other-execution-failure", msg or f"exit {exit_code}"


def child_alive(pid):
    if pid is None:
        return False
    found=subprocess.check_output(["tasklist","/FI",f"PID eq {pid}","/FO","CSV","/NH"])
    return f'","{pid}","'.encode() in found


def attempt(root, exe, job, kind, case, excluded=None):
    ident = job["id"]
    records = sorted((root/"attempts").glob(f"{ident}.???.json"))
    if records:
        old = read(records[-1])
        if old["status"]!="running" and old["status"]!="interrupted":
            return old
        if old["status"]=="running":
            if child_alive(old.get("pid")):
                raise RuntimeError(f"Still running {ident} PID {old['pid']}")
            log = root/old["raw"]
            lines = log.read_text(encoding="utf-8",errors="replace").splitlines() if log.exists() else []
            old["ended_utc"] = utc()
            if any(line.startswith("complete,") for line in lines) and not any(line.startswith("status=incomplete") for line in lines):
                old["status"] = "complete"
                old["reason"] = "Recovered completion marker after interruption"
                old["exit_code"] = None
                old["raw_sha256"] = sha(log)
                write(records[-1], old)
                return old
            old["status"] = "interrupted"
            old["reason"] = "No completion marker; retained prior partial attempt"
            if log.exists():
                old["raw_sha256"] = sha(log)
            write(records[-1], old)
    number = len(records)+1
    name = f"{ident}.{number:03d}"
    path = root/"attempts"/f"{name}.json"
    data = {
        "id":ident, "attempt":number, "kind":kind, "case":case["id"],
        "phase":case["phase"], "candidate":job.get("candidate"), "block":job.get("block"),
        "coverage":case["coverage"], "argv":[exe.as_posix(),*job["args"]],
        "started_utc":utc(), "status":"running",
    }
    if excluded:
        data.update(status="preflight-ineligible",reason=excluded,ended_utc=utc())
        write(path,data)
        return data
    output = root/"raw"/f"{name}.txt"
    data["raw"] = output.relative_to(root).as_posix()
    write(path,data)
    with output.open("xb", buffering=0) as handle:
        handle.write(("invocation,"+json.dumps(data["argv"])+"\n").encode())
        proc=subprocess.Popen(data["argv"],stdout=handle,stderr=subprocess.STDOUT)
        data["pid"]=proc.pid
        write(path,data)
        timed_out=False
        try:
            code=proc.wait(timeout=BUDGETS["supervisor_seconds"])
        except subprocess.TimeoutExpired:
            proc.kill()
            code=proc.wait()
            timed_out=True
    lines=output.read_text(encoding="utf-8",errors="replace").splitlines()
    status,reason=classify(code,lines,timed_out)
    data.update(status=status,reason=reason,exit_code=code,ended_utc=utc(),raw_sha256=sha(output))
    write(path,data)
    if status=="correctness-failure":
        raise RuntimeError(f"Frozen correctness defect in {ident}; raw output retained")
    return data


def populations(root, attempt_record):
    lines=(root/attempt_record["raw"]).read_text(encoding="utf-8").splitlines()
    return [int(line.split(",")[2]) for line in lines if line.startswith("snapshot,")]


def preflight(root, exe, case):
    job={"id":case["id"]+"-preflight", "args":case["preflight"]}
    condition=case["conditional_on_preflight_failure"]
    if condition:
        original = read(root/"preflight"/f"{condition}.json")
        inactive=original["status"]!="output-budget-exit"
        reason="Parent did not reach exact pair/retained-output cap" if inactive else None
    else:
        reason=None
    record=attempt(root,exe,job,"preflight",case,reason)
    path=root/"preflight"/f'{case["id"]}.json'
    if record["status"]=="complete":
        live=populations(root,record)
        assert len(live)==case["ticks"]+1
        reference=5*sum(math.comb(n,2) for n in live[1:])
        sampled=case["coverage"]=="sampled"
        checks=4*sum(32*(live[t]-1) for t in set((1,case["ticks"]))) if sampled else 0
        if checks>BUDGETS["neighborhood_examinations"]:
            raise RuntimeError("Frozen sampled preflight limit failed")
        record.update(reference_timing_examinations=reference,
                      reference_timing_eligible=not sampled and reference<=BUDGETS["reference_examinations"],
                      neighborhood_timing_examinations=checks)
    write(path,record)
    return record


def run_phase(root, exe, manifest, phase):
    if phase not in PHASES:
        raise RuntimeError(f"Unknown phase {phase}")
    preceding=PHASES[:PHASES.index(phase)]
    if any(not (root/f"checkpoint-{p}.json").exists() for p in preceding):
        raise RuntimeError("Complete earlier phases before this phase")
    cases=[case for case in manifest["cases"] if case["phase"]==phase]
    # Plan every case in the phase before any timings. Holdout preflight
    # occurs only after all non-holdout phases have finished.
    gates={case["id"]:preflight(root,exe,case) for case in cases}
    ids=[]
    for case in cases:
        gate=gates[case["id"]]
        failed=gate["status"]!="complete"
        initial={}
        for check in case["initial_checks"]:
            reference=check["candidate"]=="reference"
            skip=(f"Case preflight: {gate['status']}" if failed else
                  "Reference timing exceeds examination budget" if reference and not gate["reference_timing_eligible"] else None)
            result=attempt(root,exe,check,"initial",case,skip)
            initial[check["candidate"]]=result["status"]
        results=[]
        for block in case["blocks"]:
            for job in block:
                candidate=job["candidate"]
                reason=None
                if failed:
                    reason=f"Case preflight: {gate['status']}"
                elif candidate=="reference" and not gate["reference_timing_eligible"]:
                    reason=("Reference sampled timing is unavailable" if case["coverage"]=="sampled" else
                            f"Reference needs {gate['reference_timing_examinations']} examinations")
                elif candidate in initial and initial[candidate]!="complete":
                    reason=f"Initial-state verification: {initial[candidate]}"
                result=attempt(root,exe,job,"measurement",case,reason)
                ids.append(job["id"])
                results.append(result["status"])
        totals={s:results.count(s) for s in sorted(set(results))}
        print(case["id"], totals, flush=True)
    write(root/f"checkpoint-{phase}.json",{"utc":utc(),"measurement_ids":ids,
                                            "manifest_sha256":sha(root/"manifest.json")})


def main():
    action, evidence, executable, env_path, *rest=sys.argv[1:]
    root=Path(evidence)
    exe=Path(executable)
    environment=read(Path(env_path))
    for directory in ("raw","attempts","preflight"):
        (root/directory).mkdir(parents=True,exist_ok=True)
    with (root/"scheduler.lock").open("a+b") as lock:
        msvcrt.locking(lock.fileno(),msvcrt.LK_NBLCK,1)
        if action in ("freeze","freeze-development"):
            freeze(root,exe,environment,action=="freeze-development")
        elif action=="run":
            run_phase(root,exe,validate_manifest(root,exe,environment),rest[0])
        else:
            raise RuntimeError(f"Unknown action: {action}")


if __name__=="__main__":
    main()
