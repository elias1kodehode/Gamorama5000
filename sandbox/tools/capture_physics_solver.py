"""Verify release-native solver scenes and exercise their keyboard controls."""

import argparse
from contextlib import contextmanager
import ctypes as c
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import time

from capture_physics_parallel import (
    ROOT, activate_demo, client_size, dpi_context, find_window, picture, post, set_pos, windows_metrics,
)


def records(path):
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("solver-lab,"):
            _, event, *values = line.split(",")
            yield event, dict(value.split("=", 1) for value in values if "=" in value)


def wait(proc, log, event, condition, start=0, count=1, timeout=10):
    deadline = time.monotonic() + timeout
    while True:
        matches = [r for kind, r in list(records(log))[start:] if kind == event and condition(r)]
        if len(matches) >= count:
            return matches
        assert proc.poll() is None and time.monotonic() < deadline, (
            event, log.read_text(encoding="utf-8")[-3000:])
        time.sleep(.05)


@contextmanager
def native(binary, out, label, flags):
    command = [str(binary), "--physics-parallel-solver", *flags]
    log = out / f"{label}.log"
    with log.open("wb") as stdout:
        proc = subprocess.Popen(command, stdout=stdout, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(proc.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            yield proc, hwnd, log, command
            assert post(hwnd, 0x0010, 0, 0) and proc.wait(timeout=6) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)


def case(binary, out, label, flags, verify):
    with native(binary, out, label, flags) as (proc, hwnd, log, command):
        frames = wait(proc, log, "window", lambda row: int(row["rejected"]) == 0
                      and int(row["tick"]) > 0 and verify(row), count=3)
        shot = picture(hwnd, out / f"{label}.png")
    return dict(command=command, screenshot=shot, windows=frames, process=windows_metrics(proc))


def controls(binary, out):
    actions = []
    memory = []
    with native(binary, out, "controls", ["--preset=stacks", "--count=256",
                                          "--workers=2"]) as (proc, hwnd, log, command):
        wait(proc, log, "window", lambda r: int(r["batches"]) >= 2)
        memory.append(dict(stage="initial", **windows_metrics(proc, live=True)))

        def tap(key, vk, scan, action, check):
            start = len(list(records(log)))
            for _ in range(4):
                try:
                    activate_demo(hwnd)
                except AssertionError:
                    pass
                flags = (scan << 16) | 1
                assert post(hwnd, 0x100, vk, flags)
                time.sleep(.08)
                assert post(hwnd, 0x101, vk, flags | 0xc0000000)
                try:
                    [row, *_] = wait(proc, log, "select", lambda r: r["action"] == action
                                     and check(r), start=start, timeout=.65)
                    actions.append(dict(key=key, **row))
                    return row
                except AssertionError:
                    assert proc.poll() is None
            raise AssertionError((key, list(records(log))[start:]))

        tap("S", 0x53, 0x1f, "mode", lambda r: r["solver"] == "false")
        wait(proc, log, "window", lambda r: r["solver"] == "false" and int(r["batches"]) == 0)
        tap("S", 0x53, 0x1f, "mode", lambda r: r["solver"] == "true")
        tap("C", 0x43, 0x2e, "count", lambda r: r["count"] == "512")
        tap("H", 0x48, 0x23, "height", lambda r: r["height"] == "12")
        tap("F", 0x46, 0x21, "frequency", lambda r: r["hz"] == "120")
        tap("W", 0x57, 0x11, "workers", lambda r: r["workers"] == "4")
        memory.append(dict(stage="four workers after join", **windows_metrics(proc, live=True)))
        tap("W", 0x57, 0x11, "workers", lambda r: r["workers"] == "8")
        memory.append(dict(stage="eight workers after join", **windows_metrics(proc, live=True)))
        tap("R", 0x52, 0x13, "reset", lambda r: r["tick"] == "0")
        pause = tap("P", 0x50, 0x19, "pause", lambda r: r["paused"] == "true")
        tap("Space", 0x20, 0x39, "single", lambda r: int(r["tick"]) == int(pause["tick"])+1)
        tap("G", 0x47, 0x22, "mode", lambda r: r["geometry"] == "true")
        tap("P", 0x50, 0x19, "pause", lambda r: r["paused"] == "false")
        wait(proc, log, "window", lambda r: r["hz"] != "0.00" and int(r["tick"]) > int(pause["tick"])+1
             and r["workers"] == "8" and r["geometry"] == "true")
    return dict(command=command, actions=actions, live_memory=memory, process=windows_metrics(proc))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--out", default=ROOT/"evidence/physics-parallel-solver/native", type=Path)
    parser.add_argument("--controls", action="store_true")
    options = parser.parse_args()
    binary, out = options.binary.resolve(), options.out
    out.mkdir(parents=True, exist_ok=True)
    dpi_context(c.c_void_p(-4))
    if options.controls:
        result = controls(binary, out)
        (out/"controls.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        return
    parallel = lambda r: int(r["batches"]) > 0
    fallback = lambda r: int(r["batches"]) == 0 and int(r["fallback"]) > 0
    scenes = [
        ("stacks-serial", ["--preset=stacks", "--count=512", "--serial"], fallback),
        ("stacks-workers", ["--preset=stacks", "--count=512"], parallel),
        ("small", ["--preset=small", "--count=32"], fallback),
        ("pile", ["--preset=pile", "--count=256"], fallback),
        ("mixed", ["--preset=mixed", "--count=256"], parallel),
        ("floor", ["--preset=floor", "--count=256"], parallel),
        ("moving", ["--preset=moving", "--count=256"], parallel),
        ("ccd", ["--preset=ccd", "--count=256"], parallel),
        ("sensors", ["--preset=sensors", "--count=256"], parallel),
        ("rotors-both", ["--preset=rotors", "--count=256", "--geometry"],
         lambda row: parallel(row) and int(row["geometry_tasks"]) > 0),
    ]
    results = {}
    for label, flags, check in scenes:
        results[label] = case(binary, out, label, flags, check)
        print(label, flush=True)
    summary = dict(binary_sha256=sha256(binary.read_bytes()).hexdigest(), cases=results)
    (out/"checks.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
