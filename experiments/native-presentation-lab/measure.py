"""Collect bounded release presentation laboratory CPU and resource measurements."""

import argparse
import json
import math
from pathlib import Path
from statistics import median
import subprocess

CASES = {
    "small-direct-latest-30": ["--latest", "--redraw-hz", "30"],
    "small-direct-interpolated-60": ["--redraw-hz", "60"],
    "small-direct-interpolated-120": ["--redraw-hz", "120"],
    "small-fixed-interpolated-120": ["--fixed", "--redraw-hz", "120"],
    "small-direct-interpolated-240": ["--redraw-hz", "240"],
    "medium-direct-latest-120": ["--dense", "--latest", "--redraw-hz", "120"],
    "medium-fixed-latest-120": ["--dense", "--fixed", "--latest", "--redraw-hz", "120"],
    "medium-fixed-interpolated-120": ["--dense", "--fixed", "--redraw-hz", "120"],
}

UPDATE = ("ns", "callback", "tick", "ticks", "bodies", "history_rows", "history_bytes", "binding_bytes", "physics", "capture", "runtime")
RENDER = ("ns", "presented", "draw", "world_preparation", "geometry", "text_raster", "encoding", "present_call",
          "total", "commands", "world_batches", "overlay_batches", "draw_calls", "composites", "attachment_bytes",
          "atlas_pages", "atlas_entries", "texture_uploads", "vertex_buffer_capacity", "world_resources", "coverage_queue_bytes")
START = ("rate", "bodies", "adapter", "backend", "logical", "physical", "dpi", "present_mode", "textures")
WARMUP_NS = 1_500_000_000


def stats(values):
    values = sorted(values)
    return dict(median=median(values), p95=values[math.ceil(len(values) * 0.95) - 1])


def analyze(path, name):
    startup, updates, frames, interrupts = None, [], [], 0
    for line in path.read_text(encoding="utf-8").splitlines():
        kind, *fields = line.split("|")
        if kind == "start":
            startup = dict(zip(START, fields, strict=True))
        elif kind == "interrupted":
            interrupts += 1
        elif kind in ("update", "render") and int(fields[0]) >= WARMUP_NS:
            if kind == "update":
                updates.append(dict(zip(UPDATE, map(int, fields), strict=True)))
            else:
                fields[1] = int(fields[1] == "true")
                frames.append(dict(zip(RENDER, map(int, fields), strict=True)))
    presented = [row for row in frames if row["presented"]]
    assert startup and len(updates) >= 120 and len(presented) >= 100, (name, len(updates), len(presented))
    expected = 32 if "medium" in name else 8
    assert {r["bodies"] for r in updates} == {expected}
    assert {r["history_rows"] for r in updates} == {expected + 4}
    assert {r["attachment_bytes"] for r in presented} == ({480000} if "-fixed-" in name else {0})
    assert {r["composites"] for r in presented} == ({1} if "-fixed-" in name else {0})
    assert len({r["texture_uploads"] for r in presented}) == 1
    assert len({r["history_bytes"] for r in updates}) == 1
    update_seconds = (updates[-1]["ns"] - updates[0]["ns"]) / 1e9
    render_seconds = (frames[-1]["ns"] - frames[0]["ns"]) / 1e9
    ticks = updates[-1]["tick"] - updates[0]["tick"]
    return dict(configuration=startup, native_interrupts=interrupts, updates=len(updates), attempts=len(frames),
                presents=len(presented), committed_ticks=ticks, window_seconds=render_seconds,
                presentations_per_second=len(presented[1:]) / render_seconds, simulation_ticks_per_second=ticks / update_seconds,
                update_ns={k: stats(r[k] for r in updates) for k in ("callback", "physics", "capture", "runtime")},
                ticking_update_ns={k: stats(r[k] for r in updates if r["ticks"]) for k in ("physics", "capture")},
                render_cpu_ns={k: stats(r[k] for r in presented) for k in ("draw", "world_preparation", "geometry", "text_raster",
                    "encoding", "present_call", "total", "world_resources")},
                renderer_counts={k: [min(r[k] for r in presented), max(r[k] for r in presented)] for k in ("commands",
                    "world_batches", "overlay_batches", "draw_calls", "composites", "attachment_bytes", "atlas_pages",
                    "atlas_entries", "texture_uploads", "vertex_buffer_capacity", "coverage_queue_bytes")},
                history_rows=updates[-1]["history_rows"], history_reserved_bytes=updates[-1]["history_bytes"],
                binding_reserved_bytes=updates[-1]["binding_bytes"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--verify-existing", action="store_true")
    args = parser.parse_args()
    if not args.verify_existing:
        args.folder.mkdir(parents=True, exist_ok=False)
    observations = {}
    for name, options in CASES.items():
        path = args.folder / f"{name}.log"
        command = [str(args.binary.resolve()), "--presentation-lab", "--measure", *options]
        if not args.verify_existing:
            with path.open("wb") as sink:
                rc = subprocess.run(command, stdout=sink, stderr=subprocess.STDOUT, timeout=30).returncode
            assert rc == 0, (name, rc)
        observations[name] = analyze(path, name) | {"command": command}
        (args.folder / "summary.json").write_text(json.dumps(observations, indent=2) + "\n", encoding="utf-8")
        print(name, observations[name]["presents"], observations[name]["renderer_counts"]["atlas_pages"], flush=True)


if __name__ == "__main__":
    main()
