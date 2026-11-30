"""Run or audit the sealed, sequential production collision benchmark."""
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

ROOT = Path("evidence/009b2a")
EXE = Path("target/release/examples/physics_collision.exe")
SOURCES = [*sorted(Path("crates/engine/src/physics").rglob("*.rs")),
           Path("benchmark/examples/physics_collision.rs"), Path("Cargo.lock")]
CASES = [(kind, n) for n in (1000, 10000) for kind in (
    "sparse","mostly-static","mixed","moderate","coherent","teleports","churn","growth"
)] + [("sparse",100000),("mostly-static",100000)]
STAGES = ["geometry_ns","maintenance_ns","traversal_ns","ordering_ns","narrow_ns","total_ns"]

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

def manifest():
    path=ROOT/"benchmark-manifest.json"
    if not path.exists():
        write(path,dict(command="cargo build --offline --locked --release -p gamorama5000-benchmark --example physics_collision",
            exe=EXE.as_posix(), sha256=sha(EXE), sources={p.as_posix():sha(p) for p in SOURCES}, cases=plan()))
    m=read(path)
    assert m["cases"] == plan() and m["sha256"] == sha(EXE)
    assert m["sources"] == {p.as_posix():sha(p) for p in SOURCES}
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

def audit():
    m=manifest()
    samples, coverage, launches, attempts = [], [], [], []
    previous=None
    for case in m["cases"]:
        entries=sorted((ROOT/"raw").glob(f'{case["id"]}.*.json'))
        for entry in entries:
            attempt=read(entry)
            assert all(attempt[k]==v for k,v in case.items())
            if attempt.get("raw_hash"):
                assert sha(ROOT/attempt["raw"])==attempt["raw_hash"]
            attempts.append({**{k:attempt.get(k) for k in ("id","status","started","ended","raw","raw_hash","exit_code")},
                             "args":" ".join(attempt["args"])})
        r=read(entries[-1])
        assert r["status"]=="complete" and r.get("exit_code",0)==0
        start=datetime.fromisoformat(r["started"])
        assert previous is None or previous<=start
        previous=datetime.fromisoformat(r.get("ended",r.get("recovered")))
        with (ROOT/r["raw"]).open(encoding="utf-8",newline="") as file:
            data=list(csv.reader(file))
        assert data[0]==["case",*case["args"]] and data[-1]==["complete"]
        base={k:v for k,v in case.items() if k!="args"}
        columns=next(line[1:] for line in data if line[0]=="sample_columns")
        rows=[dict(zip(columns,line[1:],strict=True)) for line in data if line[0]=="sample"]
        growth=case["kind"]=="growth"
        want=["cold"]+["growth"]*3 if growth else ["cold","warmup","warmup"]+["steady"]*5
        assert [r["phase"] for r in rows]==want
        for tick,row in enumerate(rows):
            integers={k:int(v) for k,v in row.items() if k!="phase"}
            assert integers["tick"]==tick and all(v>=0 for v in integers.values())
            assert sum(integers[k] for k in STAGES[:-1])<=integers["total_ns"]
            n=integers["live"]
            expected=case["count"]//4*(tick+1) if growth else case["count"]
            assert n==expected and integers["live_nodes"]==2*n-1
            assert integers["initial_build"]==int(tick==0)
            assert integers["raw"]>=integers["candidates"]==integers["rejected"]+integers["physical"]+integers["sensor"]
            assert integers["physical"]+integers["sensor"]<=integers["points"]<=2*(integers["physical"]+integers["sensor"])
            assert all(integers[p+"_reserved"]>=integers[p+"_live"] for p in ("geometry","tree","output","body","collider"))
            samples.append(dict(base,**row))
        audits=[line for line in data if line[0]=="coverage"]
        assert [int(rule[1]) for rule in audits]==(list(range(4)) if growth else [0,7])
        for _,tick,mode,checks,pairs in audits:
            row=rows[int(tick)]
            n=int(row["live"])
            assert (mode,int(checks))==(("exact",n*(n-1)//2) if n<=10000 else ("sampled",32*(n-1)))
            assert pairs==row["candidates"]
            coverage.append(dict(base,tick=tick,coverage=mode,examinations=checks,candidates=pairs))
        groups=defaultdict(list)
        for row in rows:
            if row["phase"]!="warmup":
                groups[row["phase"],row["live"]].append(row)
        for (phase,live), group in groups.items():
            for stage in STAGES:
                data=[int(r[stage]) for r in group]
                launches.append(dict(base,phase=phase,live=live,stage=stage,samples=len(data),
                    min_ns=min(data),median_ns=median(data),mean_ns=mean(data),max_ns=max(data)))
    groups=defaultdict(list)
    for r in launches:
        groups[tuple(r[k] for k in ("kind","count","phase","live","stage"))].append(r)
    summary=[]
    for key,g in groups.items():
        med=[r["median_ns"] for r in g]
        assert len(g)==3
        summary.append(dict(zip(("kind","count","phase","live","stage"),key,strict=True),
                            launches=3,samples=sum(r["samples"] for r in g),median_ns=median(med),
                            min_launch_median_ns=min(med),max_launch_median_ns=max(med)))
    dump("benchmark-summary.csv",summary)
    dump("launch-summary.csv",launches)
    dump("samples.csv",samples)
    dump("coverage.csv",coverage)
    dump("attempt-ledger.csv",attempts)
    print(len(attempts),"attempts,",len(samples),"timed rows,",
          sum(r["coverage"]=="exact" for r in coverage),"exact and",
          sum(r["coverage"]=="sampled" for r in coverage),"sampled audits")

if __name__=="__main__":
    with (ROOT/"benchmark.lock").open("a+b") as lock:
        msvcrt.locking(lock.fileno(),msvcrt.LK_NBLCK,1)
        {"run":run,"audit":audit}[sys.argv[1]]()
