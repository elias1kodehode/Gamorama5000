"""Run the isolated 0.9 demo twice on Windows and compare focus conditions."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "experiments/native-viewport"))
from capture import bind, capture, client_size, client_to_screen, dpi_context, find_window, post, set_pos, show, u

focus = bind(u, "SetForegroundWindow", w.BOOL, w.HWND)
foreground = bind(u, "GetForegroundWindow", w.HWND)
window_from_point = bind(u, "WindowFromPoint", w.HWND, w.POINT)
get_cursor = bind(u, "GetCursorPos", w.BOOL, c.POINTER(w.POINT))
set_cursor = bind(u, "SetCursorPos", w.BOOL, c.c_int, c.c_int)
mouse_event = bind(u, "mouse_event", None, w.DWORD, w.DWORD, w.DWORD, w.DWORD, w.WPARAM)


def activate_demo(hwnd):
    focus(hwnd)
    if foreground() == hwnd:
        return "foreground API"
    previous, point = w.POINT(), w.POINT(900, 150)
    assert get_cursor(c.byref(previous)) and client_to_screen(hwnd, c.byref(point))
    # Click only the diagnostic demo after verifying it owns this screen point.
    assert window_from_point(point) == hwnd
    try:
        assert set_cursor(point.x, point.y)
        assert window_from_point(point) == hwnd
        mouse_event(0x02, 0, 0, 0, 0)
        mouse_event(0x04, 0, 0, 0, 0)
        time.sleep(.12)
    finally:
        set_cursor(previous.x, previous.y)
    assert foreground() == hwnd
    return "desktop click inside verified demo window"


def phase(rows, kind):
    return [row for row in rows if row.startswith(kind + ",")]


def observe(binary, out, switch):
    out.mkdir(parents=True, exist_ok=False)
    command = [str(binary.resolve()), "--interpolation-demo", "--validate"]
    trace = out / "native.log"
    started = time.monotonic()
    actions = []
    with trace.open("wb") as stream:
        app = subprocess.Popen(command, stdout=stream, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1050, 675, 24, 30)
            focus(hwnd)
            transitions = iter((120, 4190)) if switch else iter(())
            focus_at = next(transitions, None)
            captured = False
            while time.monotonic() - started < 182:
                assert app.poll() is None
                rows = trace.read_text(encoding="utf-8", errors="replace").splitlines()
                updates = phase(rows, "update")
                tick = int(updates[-1].split(",")[5]) if updates else 0
                if focus_at is not None and tick >= focus_at:
                    show(hwnd, 6)  # SW_MINIMIZE targets only the demo.
                    time.sleep(.75)
                    lost = phase(trace.read_text(encoding="utf-8", errors="replace").splitlines(), "focus")
                    assert lost[-1] == "focus,false" and foreground() != hwnd
                    actions.append({"action": "minimized and lost native focus", "tick": tick,
                                    "elapsed": time.monotonic() - started})
                    show(hwnd, 9)  # SW_RESTORE
                    activation = activate_demo(hwnd)
                    time.sleep(.15)
                    restored = phase(trace.read_text(encoding="utf-8", errors="replace").splitlines(), "focus")
                    assert restored[-1] == "focus,true" and foreground() == hwnd
                    actions.append({"action": "restored native focus", "activation": activation,
                                    "elapsed": time.monotonic() - started})
                    focus_at = next(transitions, None)
                failures = phase(rows, "failure")
                if len(failures) >= 4 and not captured:
                    assert foreground() == hwnd
                    actions.append({"action": "capture after repeated failures",
                                    "capture": capture(hwnd, out / "frozen.png")})
                    captured = True
                if captured and len(failures) >= 9:
                    assert post(hwnd, 0x10, 0, 0)
                    assert app.wait(timeout=6) == 0
                    break
                time.sleep(.08)
            assert captured and app.returncode == 0
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
            (out / "execution.json").write_text(json.dumps(
                {"command": command, "focus_switch_requested": switch, "actions": actions,
                 "exit": app.returncode, "seconds": time.monotonic() - started}, indent=2), encoding="utf-8")
    rows = trace.read_text(encoding="utf-8").splitlines()
    before = rows.index(phase(rows, "failure")[0])
    focus_records = phase(rows[:before], "focus")
    if switch:
        assert focus_records.count("focus,false") >= 2 and focus_records[-1] == "focus,true"
    else:
        assert "focus,false" not in focus_records
    failures = phase(rows, "failure")
    assert len(failures) >= 9
    states = [line.split("|")[2] for line in failures]
    assert all(state == states[0] for state in states)
    assert all(line.split(",")[1:3] == ["4357", "341"] for line in failures)
    assert all('Step(SimulationNumerical("pose outside the admitted domain"))' in line for line in failures)
    phases = {int(line.split(",")[4]) for line in failures}
    assert len(phases) > 1 and all(int(line.split(",")[3]) > 0 for line in failures)
    rendering = phase(rows[before:], "render")
    assert len(rendering) >= 2
    summary = {
        "focus_records_before_failure": focus_records, "failure_observations": len(failures),
        "last_successful_tick": 4357, "contact_begins": 341, "distinct_failure_remainders": len(phases),
        "renders_after_first_failure": int(rendering[-1].split(",")[1]) - int(rendering[0].split(",")[1]),
        "same_rolled_back_body_after_each_failure": True,
    }
    (out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(out.name, json.dumps(summary), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--focus-only", action="store_true")
    args = parser.parse_args()
    dpi_context(c.c_void_p(-4))
    if not args.focus_only:
        observe(args.binary, args.output / "foreground", False)
    observe(args.binary, args.output / "focus-change", True)


if __name__ == "__main__":
    main()
