"""Capture native 0.65 settling and authoritative rectangle state on Windows."""

import argparse
from collections import defaultdict
import csv
import ctypes as c
import hashlib
import json
import math
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
from zipfile import ZipFile

from run import BASE, PRODUCTION, WORK, cargo_env, change, checked, save

REPO = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(REPO / p) for p in ("experiments/native-interpolation", "experiments/native-viewport",
                                     "investigations/011f1")]
from validate import read_trace
from validate_lifecycle import activate_demo, capture, client_size, dpi_context, find_window, post, set_pos


def build(out, tag):
    cargo_env()
    export = WORK / f"native-{tag}"
    assert not export.exists() and export.is_relative_to(WORK)
    archive = WORK / "base.zip"
    if not archive.exists():
        subprocess.run(["git", "archive", "--format=zip", f"--output={archive}", BASE], check=True)
    with ZipFile(archive) as bundle:
        bundle.extractall(export)
    for p in PRODUCTION:
        (export / p).parent.mkdir(exist_ok=True)
        shutil.copyfile(p, export / p)
    change(export / "sandbox/src/interpolation_demo/validation.rs", '            println!(\n                "update,',
           '''            if demo.ticks_this_update > 0 {
                for (index, shape) in demo.scene.rectangles.iter().enumerate() {
                    if let Some(shape) = shape {
                        let state = runtime.physics().body(shape.body).unwrap();
                        println!("boxstate,{updates},{},{index},{},{},{},{},{},{}",
                            runtime.physics().completed_ticks(), state.pose.position[0], state.pose.position[1],
                            state.pose.angle, state.velocity.linear[0], state.velocity.linear[1], state.velocity.angular);
                    }
                }
            }
            println!(
                "update,''')
    cmd = ["cargo", "build", "--manifest-path", str(export / "Cargo.toml"), "--locked", "--offline", "--release",
           "-p", "gamorama5000-sandbox", "--features", "text,profiling"]
    checked(cmd, out / "instrumented-build.log")
    binary = WORK / f"native-{tag}.exe"
    shutil.copyfile(Path("target/011d2a2/build/release/gamorama5000-sandbox.exe"), binary)
    return binary


def verify(out):
    trace = out / "native.log"
    updates, frames, start = read_trace(trace)
    ticks = defaultdict(dict)
    with trace.open(encoding="utf-8", newline="") as stream:
        for fields in csv.reader(stream):
            if fields and fields[0] == "boxstate":
                _, uid, tick, index, x, y, angle, vx, vy, omega = fields
                assert updates[int(uid)]["tick"] == int(tick)
                ticks[int(tick)][int(index)] = list(map(float, (x, y, angle, vx, vy, omega)))
    assert start["solver_hz"] == "30" and all(set(boxes) == {0, 1} for boxes in ticks.values())
    last = max(t for t, boxes in ticks.items() if any(math.hypot(vx, vy) > 1e-4 or abs(w) > 1e-4
                                                     for _, _, _, vx, vy, w in boxes.values()))
    assert max(ticks) >= 300 and max(ticks) - last >= 30
    assert 218 <= last <= 222
    tail_ticks = [t for t in ticks if t >= max(ticks) - 30]
    maximum = max(max(math.hypot(vx, vy), abs(w)) for t in tail_ticks for _, _, _, vx, vy, w in ticks[t].values())
    assert maximum <= 1e-4
    observed = {mode: sum(f["presented"] and f["mode"] == mode for f in frames)
                for mode in ("Interpolated", "Latest")}
    assert min(observed.values()) > 60
    assert {f["raster"] for f in frames if f["presented"]} == {"Fixed", "Direct"}
    assert all(f["composites"] == (f["raster"] == "Fixed") for f in frames if f["presented"])
    for frame in frames:
        x, y, angle = frame["curr"]
        if frame["mode"] == "Latest":
            assert frame["alpha"] == -1.0
            expected = [40 * x, -40 * y, -angle]
        else:
            a = frame["alpha"]
            assert a == updates[frame["uid"]]["remainder"] / 1e9
            px, py, pa = frame["previous"]
            turn = (angle - pa + math.pi) % math.tau - math.pi
            expected = [40 * (px + a * (x - px)), -40 * (py + a * (y - py)), -(pa + a * turn)]
        assert math.dist(frame["shown"][:2], expected[:2]) <= 1e-8
        assert abs(math.remainder(frame["shown"][2] - expected[2], math.tau)) <= 1e-9
    snapshots = 0
    held = 0
    for a, b in zip(frames, frames[1:]):
        if a["size"] == b["size"] and a["snapshot"] > 0:
            assert b["snapshot"] == a["snapshot"] + int(a["presented"])
            expected_camera = a["camera"] if a["presented"] else a["published_camera"]
            assert abs(b["published_camera"] - expected_camera) <= 1e-9
            snapshots += 1
        if a["uid"] == b["uid"] and a["mode"] == b["mode"] == "Interpolated":
            assert a["alpha"] == b["alpha"] and a["shown"] == b["shown"]
            held += 1
    assert snapshots > 60 and held > 60
    execution = json.loads((out / "execution.json").read_bytes())
    assert execution["exit"] == 0
    for name in execution["screenshots"]:
        assert (out / f"{name}.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    result = dict(last_above_cutoff_tick=last, last_above_cutoff_seconds=last / 30, final_tick=max(ticks),
                  tick_records=len(ticks), maximum_tail_linear_speed=max(math.hypot(vx, vy) for t in tail_ticks
                      for _, _, _, vx, vy, _ in ticks[t].values()),
                  maximum_tail_angular_speed=max(abs(w) for t in tail_ticks for _, _, _, _, _, w in ticks[t].values()),
                  final_rectangles=ticks[max(ticks)], mode_presentations=observed, adapter=start,
                  snapshot_pairs_verified=snapshots, same_admission_draw_pairs_held=held)
    save(out / "summary.json", result)
    return result


def capture_run(binary, out):
    dpi_context(c.c_void_p(-4))
    trace = out / "native.log"
    screenshots = {}
    command = [str(binary.resolve()), "--interpolation-demo", "--validate"]
    with trace.open("wb") as stream:
        app = subprocess.Popen(command, stdout=stream, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1050, 675, 24, 30)
            activate_demo(hwnd)

            def wait(mode, raster, tick):
                deadline = time.monotonic() + 20
                while time.monotonic() < deadline:
                    updates, frames, _ = read_trace(trace)
                    if frames:
                        row = frames[-1]
                        if row["presented"] and (row["mode"], row["raster"]) == (mode, raster) and updates[row["uid"]]["tick"] >= tick:
                            return dict(draw=row, update=updates[row["uid"]])
                    assert app.poll() is None
                    time.sleep(0.10)
                raise AssertionError((mode, raster, tick))

            def hit(vkey, scan):
                assert post(hwnd, 0x100, vkey, (scan << 16) | 1)
                time.sleep(0.06)
                assert post(hwnd, 0x101, vkey, 0xC0000000 | (scan << 16) | 1)

            def snap(name, mode, raster, tick):
                row = wait(mode, raster, tick)
                screenshots[name] = row | {"image": capture(hwnd, out / f"{name}.png")}

            snap("moving-interpolated", "Interpolated", "Direct", 75)
            hit(ord("I"), 0x17)
            hit(ord("2"), 0x03)
            snap("settled-latest", "Latest", "Fixed", 270)
            hit(ord("I"), 0x17)
            hit(ord("1"), 0x02)
            snap("settled-interpolated", "Interpolated", "Direct", 300)
            hit(27, 0x01)
            assert app.wait(timeout=5) == 0
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
            save(out / "execution.json", dict(command=command, exit=app.returncode, screenshots=screenshots,
                 diagnostic_binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("--build", action="store_true")
    parser.add_argument("--verify-existing", action="store_true")
    parser.add_argument("--tag", default="authoritative")
    args = parser.parse_args()
    assert re.fullmatch(r"[a-z0-9_-]+", args.tag)
    out = args.evidence
    if args.build:
        out.mkdir(exist_ok=True, parents=True)
        build(out, args.tag)
    elif not args.verify_existing:
        out.mkdir(parents=True, exist_ok=False)
        capture_run(WORK / f"native-{args.tag}.exe", out)
        print(verify(out), flush=True)
    else:
        print(verify(out), flush=True)


if __name__ == "__main__":
    main()
