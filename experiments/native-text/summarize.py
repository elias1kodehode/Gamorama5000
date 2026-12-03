"""Summarize the production text demo's CPU samples without external packages."""
import argparse
import csv
from itertools import groupby
from pathlib import Path
from statistics import median


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    lines = [line for line in args.log.read_text(encoding="utf8").splitlines() if line.startswith("sample,")]
    samples = list(csv.DictReader(lines))
    assert len(samples) == 692
    by_work = {mode:list(rows) for mode,rows in groupby(samples, key=lambda row: row["workload"])}
    stats = []
    timings = ["layout_ns","prepare_ns","raster_ns","upload_ns","text_geometry_ns","encode_ns"]

    def number(row, key):
        return int(row[key])

    assert all(number(r,"attempts") <= 64 and number(r,"accepted_bytes") <= 256*1024 and
               number(r,"accepted_bytes") == number(r,"queue_bytes") and number(r,"pages") <= 4 and
               number(r,"entries") <= 4096 and number(r,"requested") <= 8192 for r in samples)
    assert sum(number(r,"page_creates") for r in samples) == 4
    assert all(number(r,"rejected") and not number(r,"attempts") for r in by_work["Exhausted"][-30:])

    for mode, rows in by_work.items():
        warmup = min(15,len(rows)-1) if mode in {"Control","Resident","Changing","DenseControl","Dense"} else 0
        measured = rows[warmup:]
        stable = measured[-1]
        result = dict(workload=mode, samples=len(measured), discarded_warmup=warmup,
                      warmup_ms=(number(measured[0],"elapsed_ns")-number(rows[0],"elapsed_ns"))/1e6,
                      measured_span_ms=(number(stable,"elapsed_ns")-number(measured[0],"elapsed_ns"))/1e6)
        for name in timings:
            values = [number(row,name) / 1000 for row in measured]
            result[name.replace("_ns","_median_us")] = round(median(values),2)
            result[name.replace("_ns","_max_us")] = round(max(values),2)
        for name in ("attempts","new_residents","deferred","rejected","queue_bytes","writes","page_creates"):
            result[name+"_total"] = sum(number(row,name) for row in measured)
        for name in ("requested","pages","entries","area","hits","misses","rejected","vertices","batches"):
            result[name+"_last"] = number(stable,name)
        stats.append(result)
    args.out.mkdir(parents=True, exist_ok=True)
    for name,rows in [("samples.csv",samples),("summary.csv",stats)]:
        with (args.out / name).open("w",encoding="utf-8",newline="") as out:
            table = csv.DictWriter(out,list(rows[0]))
            table.writeheader()
            table.writerows(rows)


if __name__ == "__main__":
    main()
