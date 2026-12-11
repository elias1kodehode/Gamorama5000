"""Exercise the CCD lab on the interactive Windows desktop."""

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
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--rotational", action="store_true")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/gamorama5000-sandbox.exe")
    args = parser.parse_args()
    assignment = "physics-rotational-ccd" if args.rotational else "physics-ccd"
    out = args.out or ROOT / "evidence" / assignment / "native"
    out.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve()
    dpi_context(c.c_void_p(-4))
    shots, observations = {}, []
    command = [str(binary), "--physics-rotational-ccd" if args.rotational else "--physics-ccd"]
    trace = out / "native.log"
    with trace.open("wb") as log:
        app = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            time.sleep(0.7)

            def try_activate():
                try:
                    return activate_demo(hwnd)
                except AssertionError:
                    return "verified window messages"

            active = try_activate()

            def key(vk, scan, extended=False):
                try_activate()
                flags = (scan << 16) | (0x1000000 if extended else 0) | 1
                assert post(hwnd, 0x100, vk, flags)
                time.sleep(0.12)
                assert post(hwnd, 0x101, vk, flags | 0xC0000000)
                time.sleep(0.05)

            def tick():
                key(ord("N"), 0x31)
                for attempt in range(100):
                    lines = [line for line in trace.read_text(encoding="utf-8").splitlines()
                             if line.startswith("ccd-demo,")]
                    assert app.poll() is None
                    if len(lines) > len(observations):
                        _, mode, *fields = lines[len(observations)].split(",")
                        row = dict(mode=mode, **dict(field.split("=") for field in fields))
                        observations.append(row)
                        return row
                    if attempt in (15, 35, 60):
                        key(ord("N"), 0x31)
                    time.sleep(0.08)
                raise AssertionError("No completed tick in native trace")

            def snap(name):
                time.sleep(0.18)
                rect = w.RECT()
                assert client_rect(hwnd, c.byref(rect))
                for x, y in ((4, 4), (rect.right - 4, 4), (rect.right // 2, rect.bottom // 2),
                             (4, rect.bottom - 4), (rect.right - 4, rect.bottom - 4)):
                    point = w.POINT(x, y)
                    assert client_to_screen(hwnd, c.byref(point)) and window_from_point(point) == hwnd
                output = out / f"{name}.png"
                shots[name] = capture(hwnd, output)
                shots[name]["sha256"] = sha256(output.read_bytes()).hexdigest()

            cases = (
                ("pivot", "thin", "clearance", "combined", "two-rotors", "machinery",
                 "spin-transfer", "multiple", "full-turn") if args.rotational else
                ("wall", "peg", "head-on", "moving-target", "rebounds", "stack", "graze", "box", "rotation")
            )
            for i, case in enumerate(cases, 1):
                key(ord("0") + i, 1 + i)
                row = tick()
                assert row["mode"] == str(i) and row["tick"] == "1", row
                count = int(row["impacts"])
                if args.rotational:
                    assert row["failed"] == "false", row
                    angular = int(row["angular_impacts"])
                    if case == "clearance":
                        assert count == 0 and angular == 0, row
                    else:
                        assert angular >= (2 if case == "multiple" else 1), row
                    if case == "spin-transfer":
                        assert count >= 2, row
                elif case == "rotation":
                    assert count > 0 and int(row["angular_impacts"]) > 0, row
                else:
                    assert count >= (3 if case == "rebounds" else 1), row
                if case == "wall":
                    left, right = map(float, row["x"].split("/"))
                    assert left > 0 > right, row
                snap(case)

            key(ord("1"), 0x02)
            key(ord("C"), 0x2E)
            row = tick()
            left, right = row["x"].split("/")
            assert row["enabled"] == "false" and left == right and row["impacts"] == "0"
            key(ord("C"), 0x2E)
            key(ord("F"), 0x21)
            key(ord("D"), 0x20)
            key(ord("Q"), 0x10)
            key(0x26, 0x48, True)
            if args.rotational:
                key(0x27, 0x4D, True)
            row = tick()
            assert (row["hz"], row["size"], row["bounce"], row["speed"], row["enabled"]) == (
                "120", "1.20", "0.90", "8" if args.rotational else "295", "true",
            ), row
            if args.rotational:
                assert row["spin"] == "100.000000", row
            snap("adjusted")
            key(ord("R"), 0x13)
            assert tick() == row
            assert post(hwnd, 0x0010, 0, 0)
            assert app.wait(timeout=5) == 0
            assert len({shot["sha256"] for shot in shots.values()}) == len(shots)
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
    (out / "checks.json").write_text(json.dumps(dict(
        command=command, binary_sha256=sha256(binary.read_bytes()).hexdigest(),
        exit=app.returncode, activated=active, observations=observations, screenshots=shots,
    ), indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
