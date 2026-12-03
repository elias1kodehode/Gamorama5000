"""Summarize CPU timing rows from the two native comparison workloads."""
import argparse
import csv
from itertools import groupby
from pathlib import Path
from statistics import median

MODES = ["direct","800x600-nearest","400x300-nearest","400x300-linear","200x150-nearest"]
BYTES = [0,1_920_000,480_000,480_000,120_000]
STAGES = ["world_ns","prepare_ns","resources_ns","encode_ns","submit_ns","total_ns"]

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    lines = [line for line in args.log.read_text(encoding="utf8").splitlines() if line.startswith("sample,")]
    rows = list(csv.DictReader(lines))
    by_tick = {int(row["tick"]):row for row in rows}
    assert len(rows) == len(by_tick) == 640 and set(by_tick) == set(range(640))
    phases = []

    for phase,group in groupby(rows, key=lambda row:int(row["phase"])):
        group = list(group)
        steady = [r for r in group if int(r["tick"]) % 64 >= 16]
        assert len(steady) == 48
        mode = phase % len(MODES)
        workload = "small" if phase < 5 else "shared-sprites"
        assert all(int(row["rasters"]) == int(row["coverage_bytes"]) == 0 for row in steady)
        assert all(int(row["target_bytes"])==BYTES[mode] and int(row["passes"])==1+bool(mode) and
                   int(row["composites"])==bool(mode) for row in steady)
        last = steady[-1]
        assert all(row["allocations"] == last["allocations"] for row in steady)
        result = dict(workload=workload,mode=MODES[mode],samples=len(steady),warmup=len(group)-len(steady),
                      warmup_ms=round(float(steady[0]["ms"])-float(group[0]["ms"]),3),
                      span_ms=round(float(last["ms"])-float(steady[0]["ms"]),3),
                      warm_resources_max_us=max(int(r["resources_ns"]) for r in group[:16])/1000,
                      warm_raster_attempts=sum(int(r["rasters"]) for r in group[:16]),
                      warm_coverage_bytes=sum(int(r["coverage_bytes"]) for r in group[:16]))
        for field in ["extra","world_vertices","overlay_vertices","world_batches","overlay_batches",
                      "passes","composites","target_bytes","allocations","requested","hits","rasters","coverage_bytes"]:
            result[field] = int(last[field])
        for stage in STAGES:
            result[stage.removesuffix("_ns")+"_median_us"] = median(int(row[stage]) for row in steady)/1000
        phases.append(result)
    for name, records in [("samples.csv",rows),("summary.csv",phases)]:
        with (args.out/name).open("w",encoding="utf8",newline="") as stream:
            writer=csv.DictWriter(stream,list(records[0]))
            writer.writeheader()
            writer.writerows(records)
    print("640 presentations, 480 steady samples, matched geometry and zero steady glyph uploads.")

if __name__ == "__main__":
    main()
