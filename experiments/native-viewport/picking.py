"""Verify Windows viewport picking with messages addressed to the demo window."""

import argparse
import ctypes as c
from ctypes import wintypes as w
import json
import math
from pathlib import Path
import re
import subprocess
import time

from capture import bind, capture, client_size, client_to_screen, dpi_context, find_window, post, set_pos, u
from verify import read_png


def wait_for(log, predicate, description):
    for _ in range(120):
        source = log.read_text(encoding="utf-8", errors="replace")
        if predicate(source):
            return source
        time.sleep(0.025)
    raise RuntimeError(f"No {description} in {log}")


def click(hwnd, x, y):
    lparam = (y << 16) | x
    for message, flags in ((0x0200, 0), (0x0201, 1), (0x0202, 0)):
        assert post(hwnd, message, flags, lparam)


def verify(root):
    text = (root / "demo.log").read_text(encoding="utf-8")
    presses = [line for line in text.splitlines() if line.startswith("pointer,Left,press,")]
    assert len(presses) == 4, presses
    assert text.count("pointer,Left,release,") == 4
    before, bar, after, resized = presses
    for row, point in ((before, [720.0, 360.0]), (bar, [80.0, 360.0]),
                       (after, [720.0, 360.0]), (resized, [328.0, 301.0])):
        assert f"physical=Some({point}),logical=Some({point})" in row, row
        assert "frame=Some(" in row, row
    assert bar.endswith("pick=Bar"), bar
    displacement = (720.0 - 1281.0 / 2.0) / (1.2 * 1.35)
    expected_world = (
        [466.25, 300.0],
        [475.0 + displacement * math.cos(0.31), 275.0 + displacement * math.sin(0.31)],
        [400.0, (301.0 - 55.5) / 0.82],
    )
    for row, expected in zip((before, after, resized), expected_world, strict=True):
        match = re.search(r"pick=Inside \{ world: \[([^,]+), ([^\]]+)\] \}", row)
        assert match, row
        assert all(abs(float(value) - e) < 1e-8 for value, e in zip(match.groups(), expected, strict=True)), row
    ids = [re.search(r"generation=(\d+),frame=Some\((\d+)\)", row).groups() for row in presses]
    assert ids[0][0] == ids[1][0] == ids[2][0] != ids[3][0], ids
    assert int(ids[0][1]) < int(ids[2][1]) < int(ids[3][1]), ids

    # Confirm the overlay square anchors to the same pixel across camera
    # movement and that it can occupy an otherwise black section of the bar.
    neutral_samples = {}
    for name, x, y in (("fit", 720, 360), ("bar", 80, 360), ("camera", 720, 360), ("resized", 328, 301)):
        _, _, pixel = read_png(root / f"{name}.png")
        neutral_samples[name] = pixel(x - 7, y)
        assert min(neutral_samples[name]) > 225 and max(neutral_samples[name]) - min(neutral_samples[name]) < 12, name
        if name == "bar":
            assert pixel(x - 12, y) == (0, 0, 0)
    assert neutral_samples["fit"] == neutral_samples["camera"]
    result = {"evidence": "Windows cursor movement, posted button messages and composited client captures",
              "button_presses": presses, "ids": ids, "independent_world_points": expected_world,
              "overlay_pixels": neutral_samples}
    (root / "verification.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print("Four button pairs, three world points, a bar click and four overlay pixels verified.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = args.output
    root.mkdir(parents=True, exist_ok=False)
    dpi_context(c.c_void_p(-4))
    foreground = bind(u, "GetForegroundWindow", w.HWND)
    focus = bind(u, "SetForegroundWindow", w.BOOL, w.HWND)
    get_cursor = bind(u, "GetCursorPos", w.BOOL, c.POINTER(w.POINT))
    set_cursor = bind(u, "SetCursorPos", w.BOOL, c.c_int, c.c_int)
    original_cursor = w.POINT()
    assert get_cursor(c.byref(original_cursor))
    trace = root / "demo.log"
    command = ["target/release/gamorama5000-sandbox.exe", "--viewport-demo", "--validation-sequence"]
    with trace.open("wb") as log:
        app = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 0, 0, 0, 0, 0x13)
            focus(hwnd)
            if foreground() != hwnd:
                raise RuntimeError("Windows did not grant foreground focus to the demo")
            client_size(hwnd, 1281, 720)
            wait_for(trace, lambda log: any(",1281,720," in line for line in log.splitlines()
                                           if line.startswith("present,")), "1281 × 720 presentation")

            def sample(name, index, x, y):
                # Keep the desktop pointer inside the demo. Otherwise Windows
                # can send a real leave after the posted click releases capture.
                screen = w.POINT(x, y)
                assert client_to_screen(hwnd, c.byref(screen))
                assert set_cursor(screen.x, screen.y)
                click(hwnd, x, y)
                wait_for(trace, lambda log: log.count("pointer,Left,release,") >= index,
                         f"button pair {index}")
                time.sleep(0.08)
                assert foreground() == hwnd
                capture(hwnd, root / f"{name}.png")

            sample("fit", 1, 720, 360)
            sample("bar", 2, 80, 360)
            wait_for(trace, lambda log: "sequence,camera-motion" in log
                     and "position: [475.0, 275.0]" in log, "changed camera presentation")
            sample("camera", 3, 720, 360)
            wait_for(trace, lambda log: "sequence,fit-restored" in log, "restored fit policy")
            client_size(hwnd, 656, 603)
            wait_for(trace, lambda log: any(",656,603," in line for line in log.splitlines()
                                           if line.startswith("present,")), "656 × 603 presentation")
            sample("resized", 4, 328, 301)
            assert post(hwnd, 0x10, 0, 0) and app.wait(timeout=8) == 0
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
            set_cursor(original_cursor.x, original_cursor.y)
    verify(root)


if __name__ == "__main__":
    main()
