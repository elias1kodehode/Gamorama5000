"""Run or audit the sealed, sequential production simulation benchmark."""
import csv
import hashlib
import json
import msvcrt
import subprocess
import sys
from collections import defaultdict
from datetime import datetime, timezone
from pathlib import Path
from statistics import mean, median

ROOT = Path("evidence/009b2b")
EXE = Path("target/release/examples/physics_step.exe")
SOURCES = [*sorted(Path("crates/engine/src/physics").rglob("*.rs")),
           Path("benchmark/examples/physics_step.rs"), Path("Cargo.lock"), Path("Cargo.toml"), Path("crates/engine/Cargo.toml"),
           Path("benchmark/Cargo.toml"), (ROOT/"run.py").resolve(), ROOT/"measure.ps1"]
CASES = [(kind, n) for n in (1000, 10000) for kind in (
    "free", "sparse", "mostly-static", "coherent", "pairs", "chain", "mixed", "moderate",
)] + [("stack", 5), ("stack", 10), ("free", 100000), ("sparse", 100000)]
STAGES = ("preflight_ns forces_ns geometry_ns maintenance_ns traversal_ns ordering_ns narrow_ns "
          "prepare_ns matching_ns warm_ns velocity_ns integration_ns position_ns refresh_ns publication_ns total_ns").split()

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def read(path):
    return json.loads(path.read_text(encoding="utf-8"))

def write(path,obj):
    pending=path.with_suffix(".pending")
    pending.write_text(json.dumps(obj,indent=2)+"\n",encoding="utf-8")
    pending.replace(path)

def utc():
    return datetime.now(timezone.utc).isoformat()

def plan():
    return [
        dict(id=f"{kind}-{n}-r{r+1}",kind=kind,count=n,rep=r+1,args=[kind,str(n)])
        for r in range(3) for kind,n in CASES[r:]+CASES[:r]
    ]

def manifest(check_only=False):
    path=ROOT/"benchmark-manifest.json"
    if not check_only and not path.exists():
        write(path,dict(command="cargo build --offline --locked --release -p gamorama5000-benchmark --example physics_step",
            exe=EXE.as_posix(), sha256=sha(EXE), sources={p.as_posix():sha(p) for p in SOURCES}, cases=plan()))
    m=read(path)
    assert m["cases"] == plan()
    if not check_only:
        assert m["sha256"] == sha(EXE)
    assert m["sources"] == {p.as_posix():sha(p) for p in SOURCES}
    archive=ROOT/"physics_step.exe"
    if not check_only and not archive.exists():
        with archive.open("xb") as file:
            file.write(EXE.read_bytes())
    assert sha(archive)==m["sha256"]
    return m

def complete(path):
    return path.exists() and path.read_bytes().splitlines()[-1:]==[b"complete"]

def run():
    m=manifest()
    (ROOT/"raw").mkdir(exist_ok=True)
    for case in m["cases"]:
        key=case["id"]
        old=sorted((ROOT/"raw").glob(f"{key}.*.json"))
        if old:
            r=read(old[-1])
            raw=ROOT/r["raw"]
            if r["status"]=="running":
                pid=r.get("pid")
                if pid and f'"{pid}"' in subprocess.check_output(["tasklist","/FI",f"PID eq {pid}","/FO","CSV","/NH"],text=True):
                    raise RuntimeError(f"Existing process for {key} is still running")
                r.update(status="complete" if complete(raw) else "interrupted", recovered=utc(),
                         raw_hash=sha(raw) if raw.exists() else None)
                write(old[-1],r)
            if r["status"]=="complete":
                assert r["raw_hash"]==sha(raw)
                continue
            if r["status"]!="interrupted":
                raise RuntimeError(f"Preserved failed observation {key}; inspect before recovery")
        stem=f"raw/{key}.{len(old)+1:03}"
        raw=ROOT/(stem+".csv")
        record=ROOT/(stem+".json")
        r=dict(case,raw=raw.relative_to(ROOT).as_posix(),status="running",started=utc())
        write(record,r)
        with raw.open("xb") as file:
            child=subprocess.Popen([EXE.resolve(),*case["args"]],stdout=file,stderr=subprocess.STDOUT)
            r["pid"]=child.pid
            write(record,r)
            try:
                code=child.wait(timeout=30)
            except subprocess.TimeoutExpired:
                child.kill()
                code=child.wait()
        r.update(status="complete" if code==0 and complete(raw) else "failed",
                 ended=utc(),exit_code=code,raw_hash=sha(raw))
        write(record,r)
        print(key,r["status"],flush=True)
        if r["status"]!="complete":
            raise RuntimeError(f"Benchmark failed: {key}")

def dump(name, rows):
    with (ROOT/name).open("w",encoding="utf-8",newline="") as file:
        w=csv.DictWriter(file,fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)

def audit_cache_counters(sample):
    assert sample["hits"] + sample["misses"] + sample["rejected"] == sample["rows"], sample

def audit(check_only=False):
    manifest_data=manifest(check_only=check_only)
    samples, launches, attempts, audits = [], [], [], []
    finish=None
    for case in manifest_data["cases"]:
        entries=sorted((ROOT/"raw").glob(f'{case["id"]}.*.json'))
        for entry in entries:
            attempt=read(entry)
            assert all(attempt[k]==v for k,v in case.items())
            if attempt.get("raw_hash"):
                assert sha(ROOT/attempt["raw"])==attempt["raw_hash"]
            attempts.append({**{k:attempt.get(k) for k in ("id","status","started","ended","raw","raw_hash","exit_code")},
                             "args":" ".join(attempt["args"])})
        run=read(entries[-1])
        assert run["status"]=="complete" and run.get("exit_code",0)==0
        start=datetime.fromisoformat(run["started"])
        assert finish is None or finish<=start
        finish=datetime.fromisoformat(run.get("ended",run.get("recovered")))
        with (ROOT/run["raw"]).open(encoding="utf-8",newline="") as file:
            data=list(csv.reader(file))
        assert data[0]==["case",*case["args"]] and data[-1]==["complete"] and len(data)==12
        assert data[1][0]=="sample_columns"
        columns=data[1][1:]
        assert all(line[0]=="sample" for line in data[2:10])
        rows=[dict(zip(columns,line[1:],strict=True)) for line in data[2:10]]
        assert [r["phase"] for r in rows]==["cold","warmup","warmup"]+["steady"]*5
        base={k:v for k,v in case.items() if k!="args"}
        for tick,row in enumerate(rows,1):
            n={k:int(v) for k,v in row.items() if k!="phase"}
            assert n["tick"]==tick and all(v>=0 for v in n.values())
            assert sum(n[k] for k in STAGES[:-1])<=n["total_ns"]
            bodies=case["count"]+int(case["kind"]=="stack")
            assert n["bodies"]==bodies and n["colliders"]==(0 if case["kind"]=="free" else bodies)
            assert n["candidates"]>=n["physical"]+n["sensor"]
            assert n["physical"]<=n["rows"]<=2*n["physical"]
            assert n["rows"]+n["sensor"]<=n["points"]<=n["rows"]+2*n["sensor"]
            assert n["velocity_work"]==8*n["rows"]
            assert n["position_checks"]==3*n["physical"] and n["cache_checks"]==n["physical"]
            audit_cache_counters(n)
            assert n["rollback_live"]==48*bodies
            assert all(n[p+"_reserved"]>=n[p+"_live"] for p in
                       ("bodies","colliders","geometry","tree","output","rollback","solver","cache"))
            assert n["scratch_grew"] in (0,1)
            samples.append(dict(base,**row))
        audit,ticks,pairs,manifolds,momentum=data[10]
        assert audit=="audit" and ticks=="8" and int(pairs)>=int(manifolds)>=0
        assert int(momentum)==int(case["kind"] not in ("mixed","mostly-static","stack"))
        audits.append(dict(base,ticks=ticks,final_candidates=pairs,final_manifolds=manifolds,momentum_checked=momentum))
        for phase, group in (("cold",rows[:1]),("warmup",rows[1:3]),("steady",rows[3:])):
            for stage in STAGES:
                values=[int(row[stage]) for row in group]
                launches.append(dict(base,phase=phase,stage=stage,samples=len(values),
                    min_ns=min(values),median_ns=median(values),mean_ns=mean(values),max_ns=max(values)))
    groups=defaultdict(list)
    for row in launches:
        groups[tuple(row[k] for k in ("kind","count","phase","stage"))].append(row)
    summaries=[]
    for key,group in groups.items():
        medians=[row["median_ns"] for row in group]
        assert len(group)==3
        summaries.append(dict(zip(("kind","count","phase","stage"),key,strict=True),
            launches=3,samples=sum(r["samples"] for r in group),median_ns=median(medians),
            min_launch_median_ns=min(medians),max_launch_median_ns=max(medians)))
    if not check_only:
        dump("benchmark-summary.csv",summaries)
        dump("launch-summary.csv",launches)
        dump("samples.csv",samples)
        dump("coverage.csv",audits)
        dump("attempt-ledger.csv",attempts)
    print(len(attempts),"attempts,",len(samples),"timed ticks,",len(audits),"final audits")

if __name__=="__main__":
    action=sys.argv[1]
    if action=="check":
        audit(check_only=True)
    else:
        with (ROOT/"benchmark.lock").open("a+b") as lock:
            msvcrt.locking(lock.fileno(),msvcrt.LK_NBLCK,1)
            {"run":run,"audit":audit}[action]()
