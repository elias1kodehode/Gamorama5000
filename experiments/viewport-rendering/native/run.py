"""Measure and capture the bounded 011A native probe after building its isolated copy."""
import argparse
import csv
import math
import os
from pathlib import Path
import re
import statistics
import subprocess

EXE = Path("target/011a-native-build/release/gamorama5000-benchmark.exe").resolve()
COLUMNS = ("presented", "skipped", "failures", "commands", "sprite_vertices", "draw_calls",
           "geometry_ns", "serialization_ns", "upload_ns", "encoding_ns", "submit_ns", "present_ns",
           "acquisition_ns", "render_total_ns", "since_start_ns", "texture_binds")


def run(out, tag, mode, count, *, policy="fit", capture=False):
    env = {k: v for k, v in os.environ.items() if not k.startswith("VIEW_")}
    env.update(VIEW_MODE=mode, VIEW_SPRITES=str(count), VIEW_POLICY=policy)
    if capture:
        env["VIEW_CAPTURE"] = str(out / tag)
    completed = subprocess.run([EXE], env=env, capture_output=True, timeout=20)
    log = out / (tag + ".log")
    log.write_bytes(completed.stdout + completed.stderr)
    if completed.returncode:
        raise RuntimeError(f"{tag}: exit {completed.returncode}; see {log}")
    rows = [dict(zip(COLUMNS, line.split(",")[1:], strict=True))
            for line in completed.stdout.decode(errors="replace").splitlines() if line.startswith("frame,")]
    expected = 76 if capture else 72
    assert len(rows) == expected and all(row["presented"] == "true" and row["skipped"] == "false"
                                         and row["failures"] == "0" for row in rows), log
    if capture:
        assert all((out / f"{tag}-{frame}.ppm").exists() for frame in (9, 40, 70)), log
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--kind", choices=("capture", "measure"), required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    if args.kind == "capture":
        for tag, mode, policy in (("fit", "direct", "fit"), ("stretch", "direct", "stretch"),
                                  ("nearest", "nearest", "fit"), ("linear", "linear", "fit"),
                                  ("matched", "matched", "fit")):
            run(out, tag, mode, 100, policy=policy, capture=True)
        return

    raw, summary = [], []
    modes = ("direct", "matched", "nearest", "linear")
    for repetition in range(1, 4):
        for count in (100, 10_000):
            for index in range(len(modes)):
                mode = modes[(index + repetition - 1) % len(modes)]
                tag = f"{mode}-{count}-{repetition}"
                rows = run(out, tag, mode, count)
                log = (out / (tag + ".log")).read_text(encoding="utf-8", errors="replace")
                sizes = re.findall(r"^surface,(.*)$", log, re.M)
                measured = rows[12:]
                assert len(set(sizes)) == 1 and len(sizes) == 1, tag
                assert all(int(row["sprite_vertices"]) == (count + 1) * 6 for row in measured), tag
                for stage in ("geometry_ns", "encoding_ns", "acquisition_ns", "submit_ns", "present_ns",
                              "render_total_ns"):
                    values = sorted(int(row[stage]) for row in measured)
                    summary.append({"mode": mode, "count": count, "repeat": repetition,
                                    "stage": stage, "samples": len(values),
                                    "mean_ns": statistics.mean(values), "median_ns": statistics.median(values),
                                    "p95_ns": values[math.ceil(len(values) * .95) - 1]})
                for frame, row in enumerate(rows):
                    raw.append({"mode": mode, "count": count, "repeat": repetition,
                                "frame": frame, "measured": frame >= 12, **row})
    for name, rows in (("frames.csv", raw), ("summary.csv", summary)):
        with (out / name).open("w", newline="", encoding="utf-8") as stream:
            writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)


if __name__ == "__main__":
    main()
