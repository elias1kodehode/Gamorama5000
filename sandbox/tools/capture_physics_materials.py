"""Exercise the Windows materials sandbox and capture its own client area."""

import argparse
import ctypes as c
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "experiments/native-viewport"))
from capture import bind, capture, client_size, dpi_context, find_window, post, set_pos, u, w

focus = bind(u, "SetForegroundWindow", w.BOOL, w.HWND)


def verify(actual, expected):
    assert len(actual) == len(expected)
    for got, want in zip(actual, expected):
        assert math.isclose(float(got), want, abs_tol=1e-12), (actual, expected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "evidence/physics-materials-impulses/native")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/gamorama5000-sandbox.exe")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    dpi_context(c.c_void_p(-4))
    screenshots = {}
    observed = {}
    path = args.out / "native.log"
    command = [str(args.binary.resolve()), "--physics-materials"]
    with path.open("wb") as log:
        app = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 675, 24, 30)
            activation = bool(focus(hwnd))

            def hit(vkey, scan, extended=False):
                flags = (scan << 16) | (0x01000000 if extended else 0) | 1
                assert post(hwnd, 0x100, vkey, flags)
                time.sleep(0.06)
                assert post(hwnd, 0x101, vkey, 0xC0000000 | flags)

            def wait(pattern):
                for _ in range(100):
                    match = re.search(pattern, path.read_text(encoding="utf-8"))
                    if match:
                        return match
                    assert app.poll() is None, app.returncode
                    time.sleep(0.1)
                raise AssertionError(pattern)

            def snap(name):
                time.sleep(0.18)
                dest = args.out / f"{name}.png"
                screenshots[name] = capture(hwnd, dest)
                screenshots[name]["sha256"] = hashlib.sha256(dest.read_bytes()).hexdigest()

            def bounce(marble, peg, name):
                hit(0x20, 0x39)
                match = wait(rf"materials bounce {re.escape(f'{marble:.2f} {peg:.2f}')} (\[[^\n]+\])")
                speeds = json.loads(match[1])
                verify(speeds, [4 * max(marble, peg), 4 * min(marble, peg),
                                2 * (marble + peg), 4 * marble * peg])
                observed[name] = speeds
                snap(name)

            time.sleep(0.8)
            for i, peg in enumerate((0.0, 0.4, 0.86, 1.0)):
                hit(ord("1") + i, 0x02 + i)
                bounce(0.86, peg, f"peg-{peg:.2f}")
            hit(0x28, 0x50, True)
            hit(0x25, 0x4B, True)
            bounce(0.81, 0.95, "adjusted-coefficients")
            inertia = (0.43**2 + 0.33**2) / 3
            for key, scan, name, expected in [
                ("C", 0x2E, "Center", [2, 0, 2 / 3, 0]),
                ("O", 0x18, "Offset", [2, 0.6 / inertia, 2 / 3, 0.6 / (3 * inertia)]),
                ("T", 0x14, "Angular", [0, 0.6 / inertia, 0, 0.6 / (3 * inertia)]),
            ]:
                hit(ord(key), scan)
                match = wait(rf"materials shot {name} ([^\n]+)")
                observed[name] = list(map(float, match[1].split()))
                verify(observed[name], expected)
                snap(name.lower())
            hit(ord("R"), 0x13)
            wait(r"materials reset")
            assert post(hwnd, 0x0010, 0, 0)  # WM_CLOSE
            assert app.wait(timeout=5) == 0
            assert len({data["sha256"] for data in screenshots.values()}) == len(screenshots)
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
    (args.out / "checks.json").write_text(json.dumps({
        "command": command, "exit": app.returncode, "activation": activation,
        "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "observed": observed, "screenshots": screenshots,
    }, indent=2) + "\n")


if __name__ == "__main__":
    main()
