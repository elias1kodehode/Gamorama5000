"""Summarize raw Studio observations without assigning a frame rate target."""
from collections import defaultdict
import csv
import math
from pathlib import Path
from statistics import median

out=Path(__file__).resolve().parents[1]/"evidence/studio-003"
samples=defaultdict(list)
raw=(out/"workloads.log").read_bytes()
for line in raw.decode("utf-16" if raw.startswith(b"\xff\xfe") else "utf-8").splitlines():
    if line.startswith("bench,"):
        _,n,trial,label,ns=line.split(",")
        samples[int(n),label].append(int(ns))
for line in (out/"native/events.log").read_text(encoding="utf8").splitlines():
    if not line.startswith("studio-canvas,"):
        continue
    _,n,layers,ns,interval=line.split(",")
    if n in {"10","100","1000"} and layers in {"0","2"}:
        samples[int(n),f"canvas_{layers}"].append(int(ns))
        samples[int(n),f"interval_{layers}"].append(int(interval))
with (out/"performance.csv").open("w",newline="") as stream:
    w=csv.writer(stream)
    w.writerow(["objects","stage","samples","median_ns","p95_ns","max_ns"])
    for (n,label),values in sorted(samples.items()):
        values.sort()
        assert len(values)>=20,(n,label,len(values))
        w.writerow([n,label,len(values),median(values),values[math.ceil(.95*len(values))-1],values[-1]])
assert len(samples)==3*20,len(samples)
