"""Verify the 011F.2 demo at 0.9 on an interactive Windows desktop."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "investigations/011f1"))
from native import activate_demo, foreground, get_cursor, mouse_event, set_cursor, window_from_point
from capture import capture, client_size, dpi_context, find_window, pid_for, post, set_pos

FIELDS = ("update", "tick", "admitted_ns", "completed", "boxes", "escaped", "extra", "epoch",
          "state", "focused", "raster", "mode", "follow", "remainder", "reset_reason", "contacts")
INTEGERS = {"update", "tick", "admitted_ns", "completed", "boxes", "escaped", "epoch", "remainder", "contacts"}


def rows(trace):
    return trace.read_text(encoding="utf-8").splitlines()


def records(lines):
    for line in lines:
        parts = line.split(",")
        if parts[0] == "life" and len(parts) == len(FIELDS) + 1:
            yield {key: int(value) if key in INTEGERS else value for key, value in zip(FIELDS, parts[1:])}


def lose_focus(hwnd, wait):
    import tkinter as tk
    helper = tk.Tk()
    previous = w.POINT()
    assert get_cursor(c.byref(previous))
    try:
        helper.title("011F.2 focus witness")
        helper.geometry("280x120+1120+40")
        helper.attributes("-topmost", True)
        helper.update()
        point = w.POINT(helper.winfo_rootx() + 80, helper.winfo_rooty() + 45)
        owner = w.DWORD()
        pid_for(window_from_point(point), c.byref(owner))
        assert owner.value == os.getpid(), "click target must belong to the focus witness"
        assert set_cursor(point.x, point.y)
        mouse_event(0x02, 0, 0, 0, 0)
        mouse_event(0x04, 0, 0, 0, 0)
        helper.update()
        pid_for(foreground(), c.byref(owner))
        assert owner.value == os.getpid() and foreground() != hwnd
        lost = wait("native focus loss", lambda row: row["focused"] == "false")
        activation = activate_demo(hwnd)
        restored = wait("native focus restored", lambda row: row["focused"] == "true")
        return [lost, {"activation": activation}, restored]
    finally:
        helper.destroy()
        set_cursor(previous.x, previous.y)


def verify(out):
    lines = rows(out / "native.log")
    execution = json.loads((out / "execution.json").read_bytes())
    observations = list(records(lines))
    inject = [line for line in lines if line.startswith("injected,")]
    latch = [line for line in lines if line.startswith("latched,")]
    assert len(inject) == len(latch) == 1
    injector_update, committed = map(int, inject[0].split(",")[1:])
    failure = re.fullmatch(
        r'latched,(\d+),Tick \{ attempted: (\d+), error: Step\(SimulationNumerical\("velocity outside the admitted domain"\)\) \}',
        latch[0])
    assert failure, latch
    failed_update, attempted = map(int, failure.groups())
    assert failed_update >= injector_update and attempted == committed + 1
    before, after = lines[:lines.index(inject[0])], lines[lines.index(latch[0]):]
    uninterrupted = list(records(before))
    assert all(row["state"] != "Latched / awaiting reset" for row in uninterrupted)
    native_escape = next(row for row in uninterrupted if row["escaped"] == 1)
    assert native_escape["boxes"] == 1 and native_escape["extra"] == "false" and native_escape["tick"] < 300
    beyond = next(row for row in uninterrupted if row["tick"] >= 4400)
    assert beyond["state"] == "Running" and beyond["escaped"] == 1
    focus_history = [row["focused"] for row in uninterrupted if row["tick"] >= native_escape["tick"]]
    assert "false" in focus_history and focus_history[-1] == "true"
    latched = [row for row in observations if row["state"] == "Latched / awaiting reset"]
    assert len(latched) >= 3 and {row["tick"] for row in latched} == {committed}
    assert latched[0]["completed"] == 0 and len({row["remainder"] for row in latched}) == 1
    assert all(row["admitted_ns"] == row["completed"] == 0 for row in latched[1:])
    assert len({row["contacts"] for row in latched}) == 1
    assert {row["raster"] for row in latched} == {"Direct", "Fixed"}
    assert {row["mode"] for row in latched} == {"Interpolated", "Latest"}
    reset = next(row for row in observations if row["epoch"] == 1)
    assert (reset["tick"], reset["admitted_ns"], reset["remainder"], reset["boxes"]) == (0, 0, 0, 2)
    assert reset["state"] == "Running" and reset["extra"] == "false"
    resumed = next(row for row in observations if row["epoch"] == 1 and row["tick"] >= 12)
    presents = [line.split(",") for line in after if line.startswith("present,")]
    assert len(presents) > 2 and {row[-1] for row in presents} == {"0", "1"}
    assert execution["exit"] == 0
    for name in execution["screenshots"]:
        assert (out / f"{name}.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    results = dict(natural_escape=native_escape, beyond_original_failure=beyond,
                   observed_focus_losses=sum(a == "true" and b == "false" for a, b in zip(focus_history, focus_history[1:])),
                   injected_attempt=attempted, injected_update=injector_update,
                   frozen_observations=len(latched), stable_committed_tick=committed,
                   frozen_presents=execution["frozen_present_counter_delta"], reset=reset, resumed=resumed)
    assert results["frozen_presents"] >= 60
    (out / "summary.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    return results


def capture_trial(binary, out):
    out.mkdir(parents=True, exist_ok=False)
    dpi_context(c.c_void_p(-4))
    command = [str(binary.resolve()), "--interpolation-demo", "--validate-lifecycle"]
    trace = out / "native.log"
    screenshots, focus = {}, []
    frozen_delta = None
    begin = time.monotonic()
    with trace.open("wb") as log:
        app = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            client_size(hwnd, 1050, 675, 24, 30)
            activate_demo(hwnd)

            def wait(label, predicate, seconds=8):
                deadline = time.monotonic() + seconds
                while time.monotonic() < deadline:
                    assert app.poll() is None, label
                    lines = rows(trace)
                    actual = list(records(lines))
                    if actual and predicate(actual[-1]):
                        return actual[-1]
                    time.sleep(.10)
                raise AssertionError((label, rows(trace)[-8:]))

            def key(vkey, scan):
                assert post(hwnd, 0x100, vkey, (scan << 16) | 1)
                time.sleep(.055)
                assert post(hwnd, 0x101, vkey, 0xC0000000 | (scan << 16) | 1)

            def snap(name, row):
                time.sleep(.12)
                screenshots[name] = {"sample": row, "image": capture(hwnd, out / f"{name}.png")}

            def refocus():
                if foreground() != hwnd:
                    activate_demo(hwnd)

            initial = wait("startup", lambda r: r["boxes"] == 2 and r["tick"] >= 4)
            snap("startup", initial)
            escaped = wait("natural escape removed", lambda r: r["escaped"] == 1 and r["boxes"] == 1)
            snap("culled", escaped)
            refocus()
            before = wait("demo initially focused", lambda r: r["focused"] == "true")
            focus.append(before)
            focus.extend(lose_focus(hwnd, wait))
            past = wait("past original failure tick", lambda r: r["tick"] >= 4400 and
                        r["state"] == "Running" and r["escaped"] == 1, 167)
            snap("past-4357", past)
            refocus()
            key(ord("2"), 0x03)
            key(ord("I"), 0x17)
            key(ord("C"), 0x2E)
            view = wait("fixed, latest and following", lambda r: r["raster"] == "Fixed" and
                        r["mode"] == "Latest" and r["follow"] == "true")
            snap("fixed-latest", view)
            key(ord("B"), 0x30)
            wait("spawn extra", lambda r: r["extra"] == "true" and r["boxes"] == 2)
            key(ord("B"), 0x30)
            wait("remove extra", lambda r: r["extra"] == "false" and r["boxes"] == 1)
            key(32, 0x39)
            paused = wait("intentionally paused", lambda r: r["state"] == "Paused")
            key(ord("N"), 0x31)
            wait("single-step while paused", lambda r: r["tick"] == paused["tick"] + 1 and r["state"] == "Paused")
            key(ord("T"), 0x14)
            wait("probe teleport while paused", lambda r: r["tick"] == paused["tick"] + 1 and r["reset_reason"] == "teleport")
            key(32, 0x39)
            wait("resumed", lambda r: r["state"] == "Running")
            key(0x77, 0x42)  # F8, profiling validation only.
            frozen = wait("injected failure latched", lambda r: r["state"] == "Latched / awaiting reset")
            snap("latched-fixed", frozen)
            present_ids = lambda: [int(r.split(",")[1]) for r in rows(trace) if r.startswith("present,")]
            first_present = present_ids()[-1]
            time.sleep(.6)
            key(32, 0x39)
            key(ord("N"), 0x31)
            key(ord("T"), 0x14)
            key(ord("B"), 0x30)
            key(ord("I"), 0x17)
            key(ord("1"), 0x02)
            direct = wait("latched but responsive", lambda r: r["state"] == frozen["state"] and
                          r["mode"] == "Interpolated" and r["raster"] == "Direct")
            assert (direct["tick"], direct["boxes"], direct["reset_reason"]) == (frozen["tick"], 1, "failure")
            snap("latched-direct", direct)
            time.sleep(.7)
            frozen_delta = present_ids()[-1] - first_present
            key(ord("R"), 0x13)
            recovered = wait("fresh running scene", lambda r: r["epoch"] == 1 and r["state"] == "Running")
            snap("recovered", recovered)
            wait("successful ticks after reset", lambda r: r["epoch"] == 1 and r["tick"] >= 12)
            key(27, 0x01)
            assert app.wait(timeout=6) == 0
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=6)
            (out / "execution.json").write_text(json.dumps(dict(
                command=command, seconds=time.monotonic() - begin, exit=app.returncode,
                focus=focus, screenshots=screenshots, frozen_present_counter_delta=frozen_delta,
            ), indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--verify-existing", action="store_true")
    args = parser.parse_args()
    if not args.verify_existing:
        capture_trial(args.binary, args.out)
    print(json.dumps(verify(args.out)), flush=True)


if __name__ == "__main__":
    main()
