"""Exercise both physics labs through the production Windows sandbox window."""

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


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--binary", type=Path, default=ROOT / "target/release/gamorama5000-sandbox.exe")
    args.add_argument("--out", type=Path, default=ROOT / "evidence/physics-sensors-snapshots/native")
    args = args.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve()
    command = [str(binary), "--physics-sensors-snapshots"]
    trace = args.out / "native.log"
    shots, observations = {}, []
    dpi_context(c.c_void_p(-4))
    with trace.open("wb") as stream:
        process = subprocess.Popen(command, stdout=stream, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(process.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            time.sleep(0.7)

            def key(label, scan):
                try:
                    activate_demo(hwnd)
                except AssertionError:
                    pass
                flags = (scan << 16) | 1
                assert post(hwnd, 0x100, ord(label), flags)
                time.sleep(0.12)
                assert post(hwnd, 0x101, ord(label), flags | 0xC0000000)
                time.sleep(0.07)

            def event(action, label, scan):
                key(label, scan)
                for attempt in range(90):
                    lines = [line for line in trace.read_text(encoding="utf-8").splitlines()
                             if line.startswith("sensor-lab,")]
                    assert process.poll() is None
                    if len(lines) > len(observations):
                        fields = dict(part.split("=", 1) for part in lines[len(observations)].split(",")[1:])
                        assert fields["action"] == action and fields["failed"] == "false", fields
                        observations.append(fields)
                        return fields
                    if attempt in (15, 35, 60):
                        key(label, scan)
                    time.sleep(0.08)
                raise AssertionError(f"Missing native action {action}")

            def snap(name):
                time.sleep(0.16)
                rect = w.RECT()
                assert client_rect(hwnd, c.byref(rect))
                for x, y in ((4, 4), (rect.right - 4, 4), (rect.right // 2, rect.bottom // 2),
                             (4, rect.bottom - 4), (rect.right - 4, rect.bottom - 4)):
                    point = w.POINT(x, y)
                    assert client_to_screen(hwnd, c.byref(point)) and window_from_point(point) == hwnd
                output = args.out / f"{name}.png"
                shots[name] = capture(hwnd, output)
                shots[name]["sha256"] = sha256(output.read_bytes()).hexdigest()

            for i, (name, expected) in enumerate([
                ("pass-through", 2), ("initial-overlap", 1), ("moving-sensor", 2),
                ("multiple-sensors", 4), ("rebound", 4),
            ], 1):
                key(str(i), i + 1)
                row = event("step", "N", 0x31)
                assert (row["mode"], row["tick"], int(row["events"])) == (str(i), "1", expected), row
                assert row["live"] == row["branch"], row
                snap(name)
                if i == 2:
                    row = event("step", "N", 0x31)
                    assert (row["events"], row["active"]) == ("0", "1"), row
                    snap("persistent")

            key("6", 7)
            saved = event("capture", "C", 0x2E)
            assert saved["tick"] == "0", saved
            slam = event("step", "N", 0x31)
            snap("captured-world-advanced")
            restored = event("restore", "T", 0x14)
            assert restored["live"] == saved["live"] == restored["branch"], restored
            assert event("step", "N", 0x31) == slam
            snap("restored-and-replayed")
            branched = event("fork", "B", 0x30)
            assert branched["live"] == branched["branch"], branched
            divergent = event("impulse", "I", 0x17)
            assert divergent["live"] == branched["live"] != divergent["branch"], divergent
            event("step", "N", 0x31)
            snap("branch-impulse")
            launch = event("launch", "H", 0x23)
            assert launch["live"] != launch["branch"], launch
            event("step", "N", 0x31)
            snap("hypothetical-projectile")
            assert post(hwnd, 0x0010, 0, 0) and process.wait(timeout=5) == 0
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=5)
    (args.out / "checks.json").write_text(json.dumps(dict(
        command=command, binary_sha256=sha256(binary.read_bytes()).hexdigest(),
        observations=observations, screenshots=shots, exit=process.returncode,
    ), indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
