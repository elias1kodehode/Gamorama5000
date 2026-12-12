"""Capture real release windows from the parallel physics sandbox."""

import argparse
import ctypes as c
from ctypes import wintypes as w
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "investigations/011f1"))
sys.path.insert(0, str(ROOT / "benchmark"))
from native import activate_demo, window_from_point
from capture import capture, client_rect, client_size, client_to_screen, dpi_context, find_window, post, set_pos
from physics_parallel_execution import windows_metrics


def read(path):
    result = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("parallel-lab,"):
            _, event, *fields = line.split(",")
            result.append((event, dict(s.split("=", 1) for s in fields if "=" in s)))
    return result


def await_record(proc, log, event, check, start=0, timeout=10):
    until = time.monotonic() + timeout
    while True:
        results = [row for kind, row in read(log)[start:] if kind == event and check(row)]
        if results:
            return results
        assert proc.poll() is None and time.monotonic() < until, (
            event, log.read_text(encoding="utf-8")[-4000:])
        time.sleep(.035)


def picture(hwnd, path):
    rect = w.RECT()
    assert client_rect(hwnd, c.byref(rect))
    for x, y in ((4,4), (rect.right-4,4), (4,rect.bottom-4),
                 (rect.right-4,rect.bottom-4), (rect.right//2,rect.bottom//2)):
        point = w.POINT(x, y)
        assert client_to_screen(hwnd, c.byref(point)) and window_from_point(point) == hwnd
    return dict(capture(hwnd, path), sha256=sha256(path.read_bytes()).hexdigest())


def run_case(binary, out, label, flags, needed):
    command = [str(binary), "--physics-parallel", *flags]
    log = out / f"{label}.log"
    with log.open("wb") as stdout:
        proc = subprocess.Popen(command, stdout=stdout, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(proc.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            until = time.monotonic() + 20
            while True:
                windows = [row for event, row in read(log) if event == "window"]
                if len(windows) >= needed:
                    break
                assert proc.poll() is None and time.monotonic() < until, log.read_text(encoding="utf-8")
                time.sleep(.08)
            assert int(windows[-1]["tick"]) > 0 and int(windows[-1]["rejected"]) == 0, windows
            if label == "geometry-workers":
                assert int(windows[-1]["tasks"]) > 0
            if label == "geometry-small":
                assert int(windows[-1]["tasks"]) == 0
            if label == "prediction-workers":
                assert len(windows) >= 5 and int(windows[-1]["completed"]) > 0, windows
            shot = picture(hwnd, out / f"{label}.png")
            assert post(hwnd, 0x0010, 0, 0) and proc.wait(timeout=6) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)
    return dict(command=command, screenshot=shot, windows=windows, process=windows_metrics(proc))


def controls(binary, out, cycles=0):
    log = out / ("lifecycle.log" if cycles else "controls.log")
    command = [str(binary), "--physics-parallel", "--branches", "--workers=1",
               "--jobs=16", "--horizon=960", "--auto"]
    actions = []
    samples = []
    with log.open("wb") as stdout:
        proc = subprocess.Popen(command, stdout=stdout, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(proc.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 25, 31, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            await_record(proc, log, "window",
                         lambda row: int(row["refused"]) > 0 and int(row["pending"]) > 0)
            def tap(key, scan, event, check):
                start = len(read(log))
                for _ in range(6):
                    try:
                        activate_demo(hwnd)
                    except AssertionError:
                        pass
                    flags = (scan << 16) | 1
                    assert post(hwnd, 0x100, ord(key), flags)
                    time.sleep(.08)
                    assert post(hwnd, 0x101, ord(key), flags | 0xc0000000)
                    try:
                        received = await_record(proc, log, event, check, start, .42)
                        actions.append(dict(key=key, event=event, rows=received))
                        return
                    except AssertionError:
                        assert proc.poll() is None
                raise AssertionError((key, read(log)[start:]))

            if cycles:
                for cycle in range(cycles):
                    if cycle:
                        tap("B", 0x30, "select", lambda r: r["branch"] == "true")
                    start = len(read(log))
                    [busy, *_] = await_record(proc, log, "window", lambda r:
                        r["branch"] == "true" and int(r["pending"]) > 0, start)
                    samples.append(dict(cycle=cycle, state="active", **windows_metrics(proc, live=True),
                                        pending=int(busy["pending"]), refused=int(busy["refused"])))
                    tap("X", 0x2d, "cancel", lambda r: int(r["pending"]) > 0)
                    await_record(proc, log, "cancelled", lambda r: int(r["id"]) > 0, start)
                    tap("G", 0x22, "select", lambda r: r["branch"] == "false")
                    await_record(proc, log, "window", lambda r: r["branch"] == "false", start)
                    samples.append(dict(cycle=cycle, state="joined", **windows_metrics(proc, live=True)))
            else:
                tap("T", 0x14, "revision", lambda r: r["value"] == "1")
                await_record(proc, log, "completion", lambda r: r["stale"] == "true")
                tap("X", 0x2d, "cancel", lambda r: int(r["pending"]) > 0)
                await_record(proc, log, "cancelled", lambda r: int(r["id"]) > 0)
                tap("G", 0x22, "select", lambda r: r["branch"] == "false")
                tap("W", 0x11, "select", lambda r: r["workers"] == "2")
                await_record(proc, log, "window", lambda r: r["workers"] == "2" and int(r["tasks"]) > 0)
                tap("S", 0x1f, "select", lambda r: r["serial"] == "true")
                await_record(proc, log, "window", lambda r: r["serial"] == "true" and int(r["tasks"]) == 0)
                tap("S", 0x1f, "select", lambda r: r["serial"] == "false")
            assert post(hwnd, 0x0010, 0, 0) and proc.wait(timeout=6) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)
    return dict(command=command, actions=actions, samples=samples, process=windows_metrics(proc))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--out", type=Path, default=ROOT / "evidence/physics-parallel-execution/native")
    p.add_argument("--controls", action="store_true")
    p.add_argument("--lifecycle", type=int, metavar="CYCLES", choices=range(1, 33))
    p.add_argument("--smoke", action="store_true")
    options = p.parse_args()
    options.out.mkdir(parents=True, exist_ok=True)
    dpi_context(c.c_void_p(-4))
    binary = options.binary.resolve()
    if options.controls or options.lifecycle:
        report = controls(binary, options.out, options.lifecycle or 0)
        label = "lifecycle" if options.lifecycle else "controls"
        (options.out / f"{label}.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        return
    cases = [
        ("geometry-serial", ["--serial", "--preset=rotors"], 4),
        ("geometry-workers", ["--workers=8", "--preset=rotors"], 4),
        ("geometry-mixed", ["--workers=8", "--preset=mixed"], 3),
        ("geometry-small", ["--workers=8", "--preset=small"], 3),
        ("geometry-lanes", ["--workers=8", "--preset=lanes"], 3),
        ("geometry-sensors", ["--workers=8", "--preset=sensors"], 3),
        ("prediction-serial", ["--branches", "--serial", "--auto", "--jobs=8", "--horizon=240"], 7),
        ("prediction-workers", ["--branches", "--workers=8", "--auto", "--jobs=8", "--horizon=240"], 7),
    ]
    if options.smoke:
        cases = [cases[1], cases[-1]]
    results = {label: run_case(binary, options.out, label, flags, windows)
               for label, flags, windows in cases}
    (options.out / "checks.json").write_text(json.dumps(dict(
        binary_sha256=sha256(binary.read_bytes()).hexdigest(), cases=results,
    ), indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()

