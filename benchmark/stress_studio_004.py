"""Separate process samples for the opt-in lifecycle and filesystem tests."""
import subprocess,json,time
from physics_parallel_execution import ROOT,windows_metrics
out=ROOT/'evidence/studio-004'
build=subprocess.check_output("cargo test --locked --offline --release -p gamorama5000-sandbox --features text --no-run --message-format=json".split(),cwd=ROOT)
test=next(row["executable"] for row in map(json.loads,build.splitlines()) if row.get("executable") and row["profile"]["test"] and row["target"]["name"]=="gamorama5000-sandbox")
for case in ("lifecycle","large_directory"):
    with (out/(case+".log")).open("wb") as raw, (out/(case+"-process.log")).open("w") as info:
        start=time.perf_counter()
        with subprocess.Popen([test,case+"_004","--ignored","--nocapture"],stdout=raw,stderr=raw,cwd=ROOT) as proc:
            while proc.poll() is None:
                print(json.dumps(dict(seconds=time.perf_counter()-start,**windows_metrics(proc,live=True))),file=info)
                try: proc.wait(timeout=.1)
                except subprocess.TimeoutExpired:pass
        print(case,proc.returncode,time.perf_counter()-start)
        assert proc.returncode==0
    assert b"1 passed" in (out/(case+".log")).read_bytes()
