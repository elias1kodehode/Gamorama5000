"""Exercise and capture the native physics performance lab on Windows."""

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

PRESETS = ("discrete", "translation", "rotation", "sensors", "combined", "query-edit", "prediction")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/gamorama5000-sandbox.exe")
    parser.add_argument("--out", type=Path, default=ROOT / "evidence/physics-performance/native")
    options = parser.parse_args()
    options.out.mkdir(parents=True, exist_ok=True)
    command = [str(options.binary.resolve()), "--physics-performance"]
    log = options.out / "native.log"
    captured = {}
    dpi_context(c.c_void_p(-4))
    with log.open("wb") as stream:
        process = subprocess.Popen(command, stdout=stream, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(process.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            try:
                activate_demo(hwnd)
            except AssertionError:
                pass

            def send(key, scan):
                extended = (1 << 24) if key in (0x26, 0x28) else 0
                flags = (scan << 16) | extended | 1
                assert post(hwnd, 0x100, key, flags)
                time.sleep(.17)
                assert post(hwnd, 0x101, key, flags | 0xc0000000)
                time.sleep(.1)

            def read():
                records = []
                for line in log.read_text(encoding="utf-8").splitlines():
                    if not line.startswith("performance-lab,"):
                        continue
                    parts = line.split(",")
                    if len(parts) > 2 and all("=" in field for field in parts[2:]):
                        records.append((parts[1], dict(f.split("=", 1) for f in parts[2:])))
                return records

            def find(event, predicate, start):
                for _ in range(85):
                    assert process.poll() is None, log.read_text(encoding="utf-8")
                    results = [r for name, r in read()[start:] if name == event and predicate(r)]
                    if results:
                        return results
                    time.sleep(.08)
                raise AssertionError((event, read()[start:]))

            def screenshot(name):
                rect = w.RECT()
                assert client_rect(hwnd, c.byref(rect))
                for x, y in ((4, 4), (rect.right - 4, 4), (rect.right // 2, rect.bottom // 2),
                             (4, rect.bottom - 4), (rect.right - 4, rect.bottom - 4)):
                    point = w.POINT(x, y)
                    assert client_to_screen(hwnd, c.byref(point)) and window_from_point(point) == hwnd
                path = options.out / f"{name}.png"
                return dict(capture(hwnd, path), sha256=sha256(path.read_bytes()).hexdigest())

            for i, name in enumerate(PRESETS, 1):
                at = 0 if i == 1 else len(read())
                if i != 1:
                    send(ord(str(i)), i + 1)
                find("select", lambda r: r["preset"] == str(i), at)
                find("window", lambda r: r["preset"] == str(i) and int(r["attempted"]) > 0, at)
                time.sleep(1.1)
                traces = find("window", lambda r: r["preset"] == str(i) and int(r["tick"]) > 0, at)
                if i in (6, 7):
                    assert any(float(r["aux_us"]) > 0 for r in traces), traces
                captured[name] = dict(image=screenshot(name), windows=traces)

            at = len(read())
            send(ord("P"), 0x19)
            find("pause", lambda r: r["playing"] == "false", at)
            send(ord("N"), 0x31)
            find("manual", lambda r: int(r["tick"]) > 0, at)
            for key, scan, field, expected in [
                (ord("F"), 0x21, "rate", "240"),
                (0x26, 0x48, "projectiles", "64"),
                (ord("C"), 0x2e, "ccd", "false"),
                (ord("S"), 0x1f, "sensors", "false"),
                (ord("D"), 0x20, "details", "false"),
                (ord("X"), 0x2d, "stress", "true"),
                (ord("R"), 0x13, "preset", "7"),
            ]:
                at = len(read())
                send(key, scan)
                find("select", lambda r: r[field] == expected, at)
            for key, scan, field, expected in [
                (ord("5"), 0x06, "preset", "5"),
                (ord("F"), 0x21, "rate", "240"),
                (0x26, 0x48, "projectiles", "64"),
                (0x26, 0x48, "projectiles", "128"),
                (0x26, 0x48, "projectiles", "256"),
            ]:
                at = len(read())
                send(key, scan)
                find("select", lambda r: r[field] == expected, at)
            at = len(read())
            send(ord("P"), 0x19)
            find("pause", lambda r: r["playing"] == "true", at)
            time.sleep(5.3)
            traces = find("window", lambda r: r["rate"] == "240" and int(r["attempted"]) > 0, at)
            assert len(traces) >= 4, traces
            captured["combined-240-hz"] = dict(image=screenshot("combined-240-hz"), windows=traces)
            assert post(hwnd, 0x0010, 0, 0) and process.wait(timeout=5) == 0
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=5)
    assert len({v["image"]["sha256"] for v in captured.values()}) == len(PRESETS) + 1
    (options.out / "checks.json").write_text(json.dumps(dict(
        command=command, binary_sha256=sha256(options.binary.read_bytes()).hexdigest(),
        exit=process.returncode, captures=captured, actions=read(),
    ), indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()

