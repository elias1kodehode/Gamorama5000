"""Release verification of the owned sandbox client using Windows test input."""

import argparse
from contextlib import contextmanager
import ctypes as c
from ctypes import wintypes as w
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import time

from capture_physics_parallel import (
    ROOT, activate_demo, client_size, client_to_screen, dpi_context,
    find_window, picture, post, set_pos, window_from_point, windows_metrics,
)

user = c.WinDLL("user32", use_last_error=True)
foreground = user.GetForegroundWindow
foreground.restype = w.HWND
cursor = user.GetCursorPos
cursor.argtypes = [c.POINTER(w.POINT)]
set_cursor = user.SetCursorPos
set_cursor.argtypes = [c.c_int, c.c_int]


class GuiThreadInfo(c.Structure):
    _fields_ = [("size", w.DWORD), ("flags", w.DWORD),
                *((name, w.HWND) for name in
                  ("active", "focus", "capture", "menu", "move_size", "caret")),
                ("caret_rect", w.RECT)]


get_gui = user.GetGUIThreadInfo
get_gui.argtypes = [w.DWORD, c.POINTER(GuiThreadInfo)]
window_thread = user.GetWindowThreadProcessId
window_thread.argtypes = [w.HWND, c.POINTER(w.DWORD)]
window_thread.restype = w.DWORD


def owns_capture(hwnd):
    info = GuiThreadInfo(size=c.sizeof(GuiThreadInfo))
    assert get_gui(window_thread(hwnd, None), c.byref(info))
    return info.capture == hwnd


class Keyboard(c.Structure):
    _fields_ = [("key", w.WORD), ("scan", w.WORD), ("flags", w.DWORD),
                ("time", w.DWORD), ("extra", c.c_size_t)]


class Mouse(c.Structure):
    _fields_ = [("x", w.LONG), ("y", w.LONG), ("data", w.DWORD),
                ("flags", w.DWORD), ("time", w.DWORD), ("extra", c.c_size_t)]


class InputData(c.Union):
    _fields_ = [("key", Keyboard), ("mouse", Mouse)]


class Input(c.Structure):
    _fields_ = [("kind", w.DWORD), ("data", InputData)]


send_input = user.SendInput
send_input.argtypes = [w.UINT, c.POINTER(Input), c.c_int]
send_input.restype = w.UINT


@contextmanager
def native(binary, path, options):
    command = [str(binary), *options]
    with path.open("wb") as log:
        proc = subprocess.Popen(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(proc.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1180, 700, 24, 30)
            activate_demo(hwnd)
            yield hwnd, proc, command
        finally:
            if proc.poll() is None:
                assert post(hwnd, 0x0010, 0, 0)
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    proc.terminate()
                    proc.wait(timeout=5)


def wait(path, ready, proc, start=0, timeout=8):
    deadline = time.monotonic() + timeout
    while True:
        lines = path.read_text(encoding="utf-8").splitlines()
        data = lines[start:]
        if ready(data):
            return data
        assert proc.poll() is None and time.monotonic() < deadline, data[-20:]
        time.sleep(.038)


def snapshot(path):
    return len(path.read_text(encoding="utf-8").splitlines())


def require(path, proc, *pieces, start=0, timeout=8):
    return wait(path, lambda data: any(all(p in line for p in pieces) for line in data),
                proc, start=start, timeout=timeout)


def keyboard(hwnd, sequence):
    assert foreground() == hwnd, "the owned sandbox must have the keyboard focus"
    inputs = (Input * len(sequence))(*[
        Input(1, InputData(key=Keyboard(vk, scan, flags, 0, 0)))
        for vk, scan, flags in sequence
    ])
    assert send_input(len(inputs), inputs, c.sizeof(Input)) == len(inputs)


def tap(hwnd, key):
    keyboard(hwnd, [(key, 0, 0), (key, 0, 2)])
    time.sleep(.12)


def unicode_text(hwnd, text):
    raw = text.encode("utf-16-le")
    unicode_units(hwnd, [int.from_bytes(raw[i:i+2], "little") for i in range(0, len(raw), 2)])


def unicode_units(hwnd, units):
    strokes = []
    for unit in units:
        strokes.extend(((0, unit, 4), (0, unit, 6)))
    keyboard(hwnd, strokes)


def grouped_utf16(hwnd, scalar):
    """Post the Windows KEYDOWN → surrogate pair → KEYUP sequence as one group."""
    raw = scalar.encode("utf-16-le")
    assert len(raw) == 4 and foreground() == hwnd
    assert post(hwnd, 0x0100, 0xff, 1)
    for i in (0, 2):
        assert post(hwnd, 0x0102, int.from_bytes(raw[i:i+2], "little"), 1)
    assert post(hwnd, 0x0101, 0xff, 0xc0000001)


def point(hwnd, x, y):
    p = w.POINT(x, y)
    assert client_to_screen(hwnd, c.byref(p))
    return p


def wheel(hwnd, x, y, value, horizontal=False):
    p = point(hwnd, x, y)
    assert window_from_point(p) == hwnd
    assert post(hwnd, 0x020e if horizontal else 0x020a,
                (value & 0xffff) << 16, (p.x & 0xffff) | ((p.y & 0xffff) << 16))


def fullscreen_geometry(hwnd, width, height):
    client_size(hwnd, width, height, 24, 30)


def drag(hwnd, cancel=False, on_capture=None):
    first = point(hwnd, 138, 236)
    assert window_from_point(first) == hwnd and foreground() == hwnd
    previous = w.POINT()
    assert cursor(c.byref(previous)) and set_cursor(first.x, first.y)
    inputs = (Input * 1)(Input(0, InputData(mouse=Mouse(0, 0, 0, 2, 0, 0))))
    up = (Input * 1)(Input(0, InputData(mouse=Mouse(0, 0, 0, 4, 0, 0))))
    assert send_input(1, inputs, c.sizeof(Input)) == 1
    try:
        time.sleep(.12)
        assert owns_capture(hwnd)
        if on_capture is not None:
            on_capture()
            return
        # At this point the pressed window should own the captured release.
        outside = point(hwnd, 350, -18)
        assert set_cursor(outside.x, outside.y)
        time.sleep(.13)
        if cancel:
            tap(hwnd, 0x1b)
            assert not owns_capture(hwnd), "programmatic cancel must release native capture"
    finally:
        if not owns_capture(hwnd):
            assert window_from_point(first) == hwnd and set_cursor(first.x, first.y)
        assert send_input(1, up, c.sizeof(Input)) == 1
        assert set_cursor(previous.x, previous.y)


def lab(binary, out):
    log = out/"input.log"
    captures = {}
    with native(binary, log, ["--native-input", "--trace"]) as (hwnd, proc, command):
        require(log, proc, "native-input,window,", "focused=true")
        # Leave enough idle to distinguish steady processing from first frame setup.
        wait(log, lambda data: sum("native-input,window," in line for line in data) >= 3, proc)
        anchor = point(hwnd, 230, 245)
        assert set_cursor(anchor.x, anchor.y)
        require(log, proc, "PointerMoved", "230.0, 245.0")
        start = snapshot(log)
        for value in (30, 120, -60):
            wheel(hwnd, 322, 265, value)
        wheel(hwnd, 322, 265, -30, horizontal=True)
        require(log, proc, "Lines([0.0, 0.25])", start=start)
        require(log, proc, "Lines([0.0, -0.5])", start=start)
        require(log, proc, "Lines([0.25, 0.0])", start=start)
        require(log, proc, "Wheel(", "AtMessage(", "322.0, 265.0", start=start)
        require(log, proc, "anchor_error=0.000000000", start=start)
        captures["wheel"] = picture(hwnd, out/"wheel.png")

        # SendInput exercises physical virtual keys, modifiers, and OS repeat state.
        start = snapshot(log)
        keyboard(hwnd, [(0xA0, 0, 0), (0x41, 0, 0), (0x41, 0, 0), (0x41, 0, 2), (0xA0, 0, 2)])
        require(log, proc, "key: A", "Repeated", "shift: true", start=start)
        require(log, proc, "key: A", "Released", start=start)
        tap(hwnd, 0x74)  # F5
        require(log, proc, "mode,Unicode name")
        start = snapshot(log)
        unicode_text(hwnd, "æøåÆØÅ😀𐐷")
        require(log, proc, "TextCommitted", "æ", start=start)
        require(log, proc, "TextCommitted", "😀", start=start)
        require(log, proc, "TextCommitted", "𐐷", start=start)
        for character in "æøåÆØÅ😀𐐷":
            assert sum(f'TextCommitted("{character}")' in line
                       for line in log.read_text(encoding="utf-8").splitlines()[start:]) == 1
        start = snapshot(log)
        grouped_utf16(hwnd, "🚀")
        require(log, proc, 'TextCommitted("🚀")', start=start)
        assert sum('TextCommitted("🚀")' in line
                   for line in log.read_text(encoding="utf-8").splitlines()[start:]) == 1
        unicode_units(hwnd, [0xde00, 0xd800, ord("Z")])
        require(log, proc, 'TextCommitted("Z")', start=start)
        require(log, proc, "utf16,malformed=2", start=start)
        captures["unicode"] = picture(hwnd, out/"unicode.png")

        tap(hwnd, 0x75)  # F6
        unicode_text(hwnd, "12,5")
        tap(hwnd, 0x08)
        require(log, proc, "key: Backspace", "Pressed")

        tap(hwnd, 0x71)  # F2
        start = snapshot(log)
        drag(hwnd)
        require(log, proc, "CaptureChanged(Acquired)", start=start)
        require(log, proc, "drag,outside", start=start)
        require(log, proc, "CaptureChanged(Released)", start=start)
        require(log, proc, "drag,end", start=start)
        start = snapshot(log)
        drag(hwnd, cancel=True)
        require(log, proc, "drag,cancel", start=start)
        require(log, proc, "CaptureChanged(Released)", start=start)
        require(log, proc, "pressed: false", "origin: Cancelled", start=start)
        captures["drag"] = picture(hwnd, out/"drag.png")

        start = snapshot(log)

        def lose_focus_during_drag():
            try:
                assert user.ShowWindow(w.HWND(hwnd), 6)
                require(log, proc, "FocusChanged(false)", start=start)
                wait(log, lambda lines: any(
                    "button: Left, pressed: false" in line and
                    ("origin: FocusLost" in line or "origin: CaptureLost" in line)
                    for line in lines
                ), proc, start=start)
            finally:
                user.ShowWindow(w.HWND(hwnd), 9)
                activate_demo(hwnd)

        drag(hwnd, on_capture=lose_focus_during_drag)
        require(log, proc, "FocusChanged(true)", start=start)

        start = snapshot(log)
        fullscreen_geometry(hwnd, 1010, 642)
        require(log, proc, "Resized([1010, 642])", start=start)
        tap(hwnd, 0x74)
        keyboard(hwnd, [(0x41, 0, 0)])
        require(log, proc, "key: A", "Pressed", start=start)
        unicode_units(hwnd, [0xd83d])  # Pending decoder state must not survive focus loss.
        time.sleep(.12)
        try:
            assert user.ShowWindow(w.HWND(hwnd), 6)
            require(log, proc, "minimized: Some(true)", start=start)
            require(log, proc, "FocusChanged(false)", start=start)
            require(log, proc, "key: A", "Released", "FocusLost", start=start)
            require(log, proc, "Activated(false)", start=start)
            require(log, proc, "utf16,malformed=1", start=start)
        finally:
            user.ShowWindow(w.HWND(hwnd), 9)
            activate_demo(hwnd)
            keyboard(hwnd, [(0x41, 0, 2)])
        require(log, proc, "FocusChanged(true)", start=start)
        require(log, proc, "Activated(true)", start=start)
        start = snapshot(log)
        unicode_units(hwnd, [0xde00, ord("Y")])
        require(log, proc, 'TextCommitted("Y")', start=start)
        require(log, proc, "utf16,malformed=1", start=start)
        assert all('TextCommitted("\U0001f600")' not in line for line in
                   log.read_text(encoding="utf-8").splitlines()[start:])
        fullscreen_geometry(hwnd, 1180, 700)

        tap(hwnd, 0x70)  # F1
        start = snapshot(log)
        tap(hwnd, 0x7B)  # F12
        require(log, proc, "native-input,window,", "paused=true", start=start)
        start = snapshot(log)
        assert post(hwnd, 0x0010, 0, 0)
        require(log, proc, "CloseRequested", "attempts: 1", start=start)
        assert post(hwnd, 0x0010, 0, 0)
        require(log, proc, "CloseRequested", "attempts: 2", "deferred: true", start=start)
        captures["deferred"] = picture(hwnd, out/"deferred.png")
        tap(hwnd, 0x79)  # F10
        require(log, proc, "close,cancel", start=start)
        assert proc.poll() is None
        assert post(hwnd, 0x0010, 0, 0)
        require(log, proc, "CloseRequested", "id: 2", start=start)
        tap(hwnd, 0x78)  # F9
        assert proc.wait(timeout=6) == 0
        assert "native-input,exit,ok=true" in log.read_text(encoding="utf-8")
    return dict(command=command, screenshots=captures, process=windows_metrics(proc))


def stress(binary, out):
    log = out/"stress.log"
    runs = []
    with native(binary, log, ["--native-input", "--trace"]) as (hwnd, proc, command):
        require(log, proc, "native-input,window,", "focused=true")
        samples = wait(log, lambda lines: sum("native-input,window," in s for s in lines) >= 3, proc)
        runs.append({"name": "idle", "windows": [s for s in samples if "native-input,window," in s][1:]})
        tap(hwnd, 0x70)
        local = point(hwnd, 280, 335)
        assert window_from_point(local) == hwnd and set_cursor(local.x, local.y)
        screen_lparam = (local.x & 0xffff) | ((local.y & 0xffff) << 16)
        phases = (
            ("pointer", 256, "PointerMoved", lambda i: post(
                hwnd, 0x0200, 0, ((310 + i % 37) << 16) | (245 + i % 31))),
            ("wheel", 128, "Wheel(", lambda i: post(
                hwnd, 0x020e if i % 2 else 0x020a, 15 << 16, screen_lparam)),
            ("wheel_overflow", 1024, "Wheel(", lambda i: post(hwnd, 0x020a, 1 << 16, screen_lparam)),
        )
        for name, number, kind, send in phases:
            start = snapshot(log)
            began = time.perf_counter_ns()
            for i in range(number):
                assert send(i)
                if name == "wheel" and i % 16 == 15:
                    time.sleep(.02)
            sent_ns = time.perf_counter_ns() - began
            require(log, proc, f"native-input,event,{kind}", start=start)
            observed_ns = time.perf_counter_ns() - began
            samples = wait(log, lambda data: sum("native-input,window," in s for s in data) >= 2,
                           proc, start=start)
            runs.append(dict(name=name, posted=number, sender_ns=sent_ns,
                             observed_no_later_than_ns=observed_ns,
                             windows=[s for s in samples if "native-input,window," in s]))
        assert post(hwnd, 0x0010, 0, 0)
        require(log, proc, "CloseRequested")
        tap(hwnd, 0x78)
        assert proc.wait(timeout=6) == 0
    return dict(command=command, runs=runs, process=windows_metrics(proc))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", required=True, type=Path)
    p.add_argument("--out", default=ROOT/"evidence/native-input-lifecycle/native", type=Path)
    p.add_argument("--rotor-fit", action="store_true")
    p.add_argument("--stress", action="store_true")
    args = p.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    dpi_context(c.c_void_p(-4))
    binary = args.binary.resolve()
    if args.stress:
        data = stress(binary, args.out)
        (args.out/"stress.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        return
    if args.rotor_fit:
        log = args.out/"rotor-fit.log"
        with native(binary, log, ["--physics-parallel-solver", "--preset=rotors",
                                  "--workers=8", "--count=256", "--geometry"]) as (hwnd, proc, command):
            require(log, proc, "solver-lab,window,", "preset=rotors", "rejected=0")
            result = dict(command=command, screenshot=picture(hwnd, args.out/"rotor-fit.png"),
                          binary_sha256=sha256(binary.read_bytes()).hexdigest())
            assert post(hwnd, 0x0010, 0, 0) and proc.wait(timeout=5) == 0
        (args.out/"rotor-fit.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        return
    result = lab(binary, args.out)
    result["binary_sha256"] = sha256(binary.read_bytes()).hexdigest()
    (args.out/"checks.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
