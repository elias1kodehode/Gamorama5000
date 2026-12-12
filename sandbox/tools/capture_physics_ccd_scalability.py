"""Capture the release scalability lab, including both budget outcomes."""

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
from native import activate_demo, window_from_point
from capture import capture, client_rect, client_size, client_to_screen, dpi_context, find_window, post, set_pos

NAMES = ("lanes", "shared-wall", "bridge", "rebound", "spin-transfer",
         "rotors", "factory", "sensor-factory", "causal-budget")


def trace(path, prefix="scalability-lab"):
    result = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith(prefix + ","):
            _, event, *values = line.split(",")
            result.append((event, dict(v.split("=", 1) for v in values if "=" in v)))
    return result


def capture_case(binary, out, label, flags, windows):
    command = [str(binary), "--physics-ccd-scalability", *flags]
    log = out / f"{label}.log"
    with log.open("wb") as stdout:
        proc = subprocess.Popen(command, stdout=stdout, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(proc.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            deadline = time.monotonic() + windows + 8
            while True:
                lines = trace(log)
                actual = [row for kind, row in lines if kind == "window"]
                if len(actual) >= windows:
                    break
                assert proc.poll() is None and time.monotonic() < deadline, lines
                time.sleep(.12)
            rect = w.RECT()
            assert client_rect(hwnd, c.byref(rect))
            for x, y in [(4, 4), (rect.right-4, 4), (4, rect.bottom-4),
                         (rect.right-4, rect.bottom-4), (rect.right//2, rect.bottom//2)]:
                point = w.POINT(x, y)
                assert client_to_screen(hwnd, c.byref(point)) and window_from_point(point) == hwnd
            file = out / f"{label}.png"
            shot = dict(capture(hwnd, file), sha256=sha256(file.read_bytes()).hexdigest())
            assert post(hwnd, 0x0010, 0, 0) and proc.wait(timeout=5) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)
    return dict(command=command, shot=shot, trace=trace(log))


def capture_baseline(binary, out):
    command = [str(binary), "--physics-performance"]
    log = out / "baseline-stall.log"
    actions = []
    with log.open("wb") as stdout:
        proc = subprocess.Popen(command, stdout=stdout, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(proc.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            time.sleep(.7)
            for key, scan, expected in [
                (ord("5"), 0x06, {"preset": "5"}),
                (ord("F"), 0x21, {"rate": "240"}),
                (0x26, 0x48, {"projectiles": "64"}),
                (0x26, 0x48, {"projectiles": "128"}),
                (0x26, 0x48, {"projectiles": "256"}),
            ]:
                start = len(trace(log, "performance-lab"))
                for _ in range(6):
                    try:
                        activate_demo(hwnd)
                    except AssertionError:
                        pass
                    flags = (scan << 16) | ((1 << 24) if key == 0x26 else 0) | 1
                    assert post(hwnd, 0x100, key, flags)
                    time.sleep(.18)
                    assert post(hwnd, 0x101, key, flags | 0xc0000000)
                    time.sleep(.32)
                    records = trace(log, "performance-lab")[start:]
                    if any(kind == "select" and all(row[k] == v for k, v in expected.items())
                           for kind, row in records):
                        actions.append(expected)
                        break
                else:
                    raise AssertionError((expected, records))
            time.sleep(4.5)
            rows = trace(log, "performance-lab")
            stalled = [r for kind, r in rows if kind == "window" and r["preset"] == "5"
                       and r["rate"] == "240" and r["bodies"] == "300"
                       and float(r["achieved_hz"]) == 0 and int(r["rejected"]) > 0]
            assert len(stalled) >= 2, rows
            for x, y in [(4, 4), (1176, 4), (4, 671), (1176, 671), (590, 337)]:
                point = w.POINT(x, y)
                assert client_to_screen(hwnd, c.byref(point)) and window_from_point(point) == hwnd
            file = out / "baseline-stall.png"
            shot = dict(capture(hwnd, file), sha256=sha256(file.read_bytes()).hexdigest())
            assert post(hwnd, 0x0010, 0, 0) and proc.wait(timeout=5) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)
    (out / "baseline-native.json").write_text(json.dumps(dict(
        command=command, binary_sha256=sha256(binary.read_bytes()).hexdigest(),
        actions=actions, stalled=stalled, shot=shot,
    ), indent=2) + "\n", encoding="utf-8")


def verify_controls(binary, out):
    command = [str(binary), "--physics-ccd-scalability", "--preset=9", "--global"]
    log = out / "native-controls.log"
    actions = []
    with log.open("wb") as stdout:
        proc = subprocess.Popen(command, stdout=stdout, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(proc.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            time.sleep(1.25)
            assert any(event == "rejection" for event, _ in trace(log))
            for key, scan, name, expected in [
                ("C", 0x2e, "select", {"causal": "true"}),
                ("N", 0x31, "manual", {"tick": "1", "attempts": "1"}),
                ("F", 0x21, "select", {"hz": "30"}),
                ("V", 0x2f, "select", {"ccd": "0"}),
                ("D", 0x20, "select", {"details": "true"}),
                ("S", 0x1f, "select", {"sensors": "true"}),
                ("X", 0x2d, "select", {"stress": "true"}),
                (0x26, 0x48, "select", {"projectiles": "64"}),
                ("R", 0x13, "select", {"preset": "9", "hz": "30"}),
                ("P", 0x19, "play", {"playing": "true"}),
            ]:
                start = len(trace(log))
                for _ in range(6):
                    try:
                        activate_demo(hwnd)
                    except AssertionError:
                        pass
                    vk = ord(key) if isinstance(key, str) else key
                    flags = (scan << 16) | ((1 << 24) if vk == 0x26 else 0) | 1
                    assert post(hwnd, 0x100, vk, flags)
                    time.sleep(.18)
                    assert post(hwnd, 0x101, vk, flags | 0xc0000000)
                    time.sleep(.30)
                    events = trace(log)[start:]
                    if any(event == name and all(row[k] == v for k, v in expected.items())
                           for event, row in events):
                        actions.append(dict(key=key, event=name, fields=expected))
                        break
                else:
                    raise AssertionError((key, name, expected, events))
            assert post(hwnd, 0x0010, 0, 0) and proc.wait(timeout=5) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)
    (out / "controls.json").write_text(json.dumps(actions, indent=2) + "\n", encoding="utf-8")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=ROOT / "target/release/gamorama5000-sandbox.exe")
    p.add_argument("--out", type=Path, default=ROOT / "evidence/physics-ccd-scalability/native")
    p.add_argument("--smoke", action="store_true")
    p.add_argument("--baseline", action="store_true")
    p.add_argument("--controls", action="store_true")
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    dpi_context(c.c_void_p(-4))
    binary = a.binary.resolve()
    if a.baseline:
        capture_baseline(binary, a.out)
        return
    if a.controls:
        verify_controls(binary, a.out)
        return
    setups = [] if a.smoke else [
        (name, [f"--preset={i}"] + (["--ccd=25"] if i in (7, 8) else []), 2)
        for i, name in enumerate(NAMES, 1) if i != 9
    ]
    setups += [("global-budget", ["--preset=9", "--global"], 4),
               ("causal-budget", ["--preset=9", "--causal"], 4)]
    if not a.smoke:
        setups.append(("causal-256", ["--preset=9", "--causal", "--count=256"], 5))
    checks = {}
    for label, flags, windows in setups:
        checks[label] = capture_case(binary, a.out, label, flags, windows)
    global_trace = checks["global-budget"]["trace"]
    causal_trace = checks["causal-budget"]["trace"]
    assert sum(kind == "rejection" for kind, _ in global_trace) == 1, global_trace
    assert any(kind == "rejection" and "CCD impact advances" in row["cause"]
               for kind, row in global_trace), global_trace
    assert all(float(row["committed_hz"]) == 0 and int(row["attempts"]) == 1
               for kind, row in global_trace if kind == "window"), global_trace
    assert any(kind == "window" and int(row["recovered"]) > 0 and float(row["committed_hz"]) > 100
               for kind, row in causal_trace), causal_trace
    if "causal-256" in checks:
        rows = [row for kind, row in checks["causal-256"]["trace"] if kind == "window"]
        assert len(rows) >= 5 and all(int(row["rejected"]) == 0 for row in rows), rows
        assert sum(float(row["committed_hz"]) >= 220 for row in rows) >= 3, rows
    (a.out / "checks.json").write_text(json.dumps(dict(
        binary_sha256=sha256(binary.read_bytes()).hexdigest(), cases=checks,
    ), indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()

