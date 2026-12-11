"""Verify and capture the three native physics laboratories."""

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
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=ROOT / "target/release/gamorama5000-sandbox.exe")
    p.add_argument("--out", type=Path, default=ROOT / "evidence/physics-transactions-angular-queries/native")
    args = p.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve()
    cmd = [str(binary), "--physics-transactions-angular"]
    trace = args.out / "native.log"
    actions, shots = [], {}
    dpi_context(c.c_void_p(-4))
    with trace.open("wb") as stream:
        process = subprocess.Popen(cmd, stdout=stream, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(process.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            time.sleep(.7)

            def key(label, scan):
                try:
                    activate_demo(hwnd)
                except AssertionError:
                    pass
                flags = (scan << 16) | 1
                assert post(hwnd, 0x100, ord(label), flags)
                time.sleep(.12)
                assert post(hwnd, 0x101, ord(label), flags | 0xc0000000)
                time.sleep(.06)

            def event(label, scan, mode, action):
                key(label, scan)
                for i in range(95):
                    lines = [x for x in trace.read_text(encoding="utf-8").splitlines() if x.startswith("angular-lab,")]
                    assert process.poll() is None
                    if len(lines) > len(actions):
                        fields = dict(p.split("=", 1) for p in lines[len(actions)].split(",")[1:])
                        assert (fields["mode"], fields["action"]) == (mode, action), fields
                        actions.append(fields)
                        return fields
                    if i in (18, 38, 64):
                        key(label, scan)
                    time.sleep(.08)
                raise AssertionError(f"Missing {mode}/{action}")

            def snap(label):
                time.sleep(.17)
                rect = w.RECT()
                assert client_rect(hwnd, c.byref(rect))
                for x, y in ((4, 4), (rect.right - 4, 4), (rect.right // 2, rect.bottom // 2),
                             (4, rect.bottom - 4), (rect.right - 4, rect.bottom - 4)):
                    point = w.POINT(x, y)
                    assert client_to_screen(hwnd, c.byref(point)) and window_from_point(point) == hwnd
                output = args.out / f"{label}.png"
                shots[label] = capture(hwnd, output)
                shots[label]["sha256"] = sha256(output.read_bytes()).hexdigest()

            event("C", 0x2e, "edit", "capture")
            first = event("A", 0x1e, "edit", "commit")
            assert first["before"] != first["after"]
            snap("clear-transformation")
            blocked = event("X", 0x2d, "edit", "blocked")
            assert blocked["before"] == blocked["after"] == first["after"]
            snap("blocked-growth")
            event("M", 0x32, "edit", "commit")
            snap("multi-body-edit")
            assert event("T", 0x14, "edit", "restore")["after"] == first["before"]
            snap("restored-image")
            hit = event("2", 0x03, "sweep", "impact")
            assert 0 < float(hit["fraction"]) < 1 and int(hit["samples"]) > 0
            snap("full-turn-hit")
            filtered = event("F", 0x21, "sweep", "impact")
            assert filtered["excluded"] == "true" and float(filtered["fraction"]) > float(hit["fraction"])
            snap("filtered-hit")
            event("G", 0x22, "sweep", "clear")
            snap("clear-sweep")
            event("O", 0x18, "sweep", "initial")
            snap("initial-overlap")
            event("H", 0x23, "sweep", "impact")
            event("U", 0x16, "sweep", "inconclusive")
            snap("inconclusive-sweep")

            key("3", 0x04)
            first = event("N", 0x31, "sensor", "step")
            assert first["events"] == "4" and first["gaps"] == "0", first
            snap("rotating-sensor")
            for name, keydef, check in [
                ("rotating-visitor", ("O", 0x18), lambda r: r["events"] == "4"),
                ("three-turns", ("M", 0x32), lambda r: r["events"] == "12"),
                ("persistent", ("K", 0x25), lambda r: r["events"] == "1"),
                ("physical-and-sensor", ("B", 0x30), lambda r: int(r["events"]) >= 1 and r["impacts"] == "1"),
                ("coverage-loss", ("U", 0x16), lambda r: r["gaps"] == "1"),
            ]:
                event(*keydef, "sensor", "select")
                row = event("N", 0x31, "sensor", "step")
                assert check(row), row
                snap(name)
            assert post(hwnd, 0x0010, 0, 0) and process.wait(timeout=5) == 0
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=5)
    assert len({v["sha256"] for v in shots.values()}) == len(shots)
    (args.out / "checks.json").write_text(json.dumps(dict(
        command=cmd, binary_sha256=sha256(binary.read_bytes()).hexdigest(), exit=process.returncode,
        actions=actions, screenshots=shots,
    ), indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
