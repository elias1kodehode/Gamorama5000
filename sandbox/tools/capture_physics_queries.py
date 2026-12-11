"""Capture and verify the Windows query lab on an interactive desktop."""

import argparse
import ctypes as c
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "experiments/native-viewport"))
from capture import bind, capture, client_size, client_to_screen, dpi_context, find_window, post, set_pos, u, w

focus = bind(u, "SetForegroundWindow", w.BOOL, w.HWND)
window_at = bind(u, "WindowFromPoint", w.HWND, w.POINT)
get_cursor = bind(u, "GetCursorPos", w.BOOL, c.POINTER(w.POINT))
set_cursor = bind(u, "SetCursorPos", w.BOOL, c.c_int, c.c_int)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "evidence/physics-queries-contacts/native")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/gamorama5000-sandbox.exe")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    dpi_context(c.c_void_p(-4))
    trace = args.out / "native.log"
    command = [str(args.binary.resolve()), "--physics-queries"]
    shots = {}
    observations = []
    with trace.open("wb") as log:
        app = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            activated = bool(focus(hwnd))
            time.sleep(0.7)

            def key(vk, scan, extended=False):
                flags = (scan << 16) | (0x1000000 if extended else 0) | 1
                assert post(hwnd, 0x100, vk, flags)
                time.sleep(0.06)
                assert post(hwnd, 0x101, vk, flags | 0xC0000000)
                for _ in range(80):
                    rows = [line for line in trace.read_text(encoding="utf-8").splitlines()
                            if line.startswith("query-demo,")]
                    assert app.poll() is None
                    if len(rows) > len(observations):
                        _, mode, *fields = rows[len(observations)].split(",")
                        result = dict(mode=mode, **dict(field.split("=") for field in fields))
                        observations.append(result)
                        return result
                    time.sleep(0.1)
                raise AssertionError((vk, observations))

            def snap(name):
                time.sleep(0.18)
                image = args.out / f"{name}.png"
                shots[name] = capture(hwnd, image)
                shots[name]["sha256"] = sha256(image.read_bytes()).hexdigest()

            cases = [
                ("Point pick", "point", 1), ("Circle overlap", "circle-overlap", 1),
                ("Oriented box overlap", "box-overlap", 1), ("Finite ray", "ray", 3),
                ("Circle cast", "circle-cast", 3), ("Box cast", "box-cast", 3),
                ("Detailed contacts", "contacts", 0),
            ]
            for i, (mode, filename, minimum) in enumerate(cases):
                row = key(ord("1") + i, 0x02 + i)
                assert row["mode"] == mode and int(row["hits"]) >= minimum, row
                if mode in ("Finite ray", "Circle cast", "Box cast"):
                    assert row["hits"] == row["impacts"]
                if mode == "Detailed contacts":
                    assert int(row["contacts"]) >= 2
                snap(filename)
            assert key(ord("I"), 0x17)["tick"] == "1"
            assert key(ord("N"), 0x31)["tick"] == "2"
            row = key(ord("N"), 0x31)
            assert row["tick"] == "3" and int(row["ends"]) >= 1, row
            snap("contact-end")
            key(ord("5"), 0x06)
            assert int(key(ord("B"), 0x30)["initial"]) >= 1
            snap("initial-overlap")
            assert int(key(ord("F"), 0x21)["sensors"]) == 0
            assert int(key(ord("H"), 0x23)["hits"]) == 1
            key(ord("K"), 0x25)
            snap("filtered-closest")
            moved = key(0x27, 0x4D, True)
            turned = key(ord("E"), 0x12)
            assert moved["editable"].startswith("4.08/")
            assert turned["editable"].endswith("/0.62")
            assert key(ord("R"), 0x13)["mode"] == "Point pick"
            # Move only over the sandbox's own client area and restore the cursor.
            previous, target = w.POINT(), w.POINT(160, 180)
            assert get_cursor(c.byref(previous))
            assert client_to_screen(hwnd, c.byref(target)) and window_at(target) == hwnd
            try:
                assert set_cursor(target.x, target.y)
                time.sleep(0.15)
                aimed = key(ord("H"), 0x23)
                assert aimed["mode"] == "Point pick" and aimed["hits"] == "0", aimed
                snap("pointer-aim")
            finally:
                set_cursor(previous.x, previous.y)
            assert post(hwnd, 0x0010, 0, 0)
            assert app.wait(timeout=5) == 0
            assert len({shot["sha256"] for shot in shots.values()}) == len(shots)
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
    (args.out / "checks.json").write_text(json.dumps(dict(
        command=command, binary_sha256=sha256(args.binary.read_bytes()).hexdigest(),
        exit=app.returncode, activated=activated, observations=observations, screenshots=shots,
    ), indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
