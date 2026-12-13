"""ABBA release controls. Preserve both process CPU and callback tails."""
import csv
import hashlib
import json
import math
import os
import statistics
import subprocess
import tempfile
import sys
import time
from pathlib import Path

from capture_physics_parallel import ROOT, windows_metrics

out = ROOT / "evidence/studio-004"
plan = out / "workloads/overhead.csv"
plan.write_text("towers-240-1-1.scene,1000,0,quiet\ntowers-240-1-1.scene,4000,0,normal\n")
executables = {
    "ordinary": ROOT / "target/release/gamorama5000-sandbox.exe",
    "probed": ROOT / "target/studio-004/probed.exe",
}

def stats(values):
    values.sort()
    return [statistics.median(values), *[values[math.ceil(len(values)*q)-1] for q in (.95,.99,1)]]

records = []
recover = "--recover" in sys.argv
previous = json.loads((out/"overhead.json").read_bytes()) if recover else []
for i, kind in enumerate(["ordinary", "probed", "probed", "ordinary"]):
    exe = executables[kind]
    raw = out / f"overhead-{i}.log"
    if recover:
        prior = previous[i] if i < len(previous) else {}
        seconds = prior.get("seconds")
        metrics = dict(cpu_ns=prior.get("cpu_ns"))
    else:
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as scratch, raw.open("wb") as stream:
            env = dict(os.environ, GAMORAMA_STUDIO_PLAN=str(plan), GAMORAMA_STUDIO_PREFS=str(Path(scratch)/"prefs.txt"))
            start = time.perf_counter()
            with subprocess.Popen([exe,"--studio","--windowed"],cwd=ROOT,env=env,stdout=stream,stderr=stream) as proc:
                assert proc.wait(timeout=30) == 0
                seconds = time.perf_counter()-start
                metrics = windows_metrics(proc)
    rows = list(csv.reader(raw.read_text(encoding="utf8").splitlines()))
    frames = [list(map(int,r[2:])) for r in rows if r[:2]==["frame","1"]]
    ends = [r for r in rows if r[0]=="exit-case"]
    cases = [r for r in rows if r[0]=="case"]
    assert len(cases)==len(ends)==2 and len(frames)==int(ends[1][2])
    assert all(a[5]==b[4] and b[5]=="0" for a,b in zip(cases,ends))
    assert all(r[9]==0 and r[11]==0 for r in frames)
    records.append(dict(kind=kind,discarded=sum(r[10] for r in frames),sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),seconds=seconds,
                        cpu_ns=metrics["cpu_ns"],frames=len(frames),ticks=sum(r[8] for r in frames),
                        interval=stats([r[0] for r in frames]),callback=stats([r[7] for r in frames])))
    if not recover or i==3:
        (out / "overhead.json").write_text(json.dumps(records,indent=2)+"\n")
    print(kind,records[-1],flush=True)
