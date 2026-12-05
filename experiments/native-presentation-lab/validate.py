"""Drive the presentation laboratory via its Windows client and verify evidence."""

import argparse
import ctypes as c
from ctypes import wintypes as w
import json
import math
from pathlib import Path
import re
import runpy
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(REPO / p) for p in ("investigations/011f1", "experiments/native-viewport",
                                     "experiments/native-interpolation")]
from capture import capture, client_size, client_to_screen, dpi_context, find_window, post, set_pos
from native import activate_demo, focus, foreground, get_cursor, set_cursor
from validate_lifecycle import lose_focus

FIELDS = ("id", "tick", "completed", "modal", "paused", "slow", "focused", "raster", "sampling", "placement",
          "visibility", "bodies", "failed", "resets", "activations", "world_presses", "blocked", "dropped",
          "remainder", "reseeds", "frame", "content", "outcome", "cx", "cy", "zoom", "body", "history_rows",
          "history_bytes", "attachment", "contacts", "filter", "cursor")
INTS = {"id", "tick", "completed", "bodies", "resets", "activations", "world_presses", "blocked", "dropped",
        "remainder", "reseeds", "frame", "history_rows", "history_bytes", "attachment", "contacts"}
BOOLS = {"modal", "paused", "slow", "focused", "failed"}


def parse_row(line):
    values = line.split("|")
    assert len(values) == len(FIELDS) + 1, line
    result = dict(zip(FIELDS, values[1:]))
    for key in INTS:
        result[key] = int(result[key])
    for key in BOOLS:
        result[key] = result[key] == "true"
    for key in ("cx", "cy", "zoom"):
        result[key] = float(result[key])
    result["content"] = json.loads(result["content"])
    result["body"] = None if result["body"] == "none" else json.loads(result["body"])
    result["cursor"] = None if result["cursor"] == "none" else json.loads(result["cursor"])
    return result


def read(directory):
    return (directory / "native.log").read_text(encoding="utf-8").splitlines()


def last_state(folder):
    lines = read(folder)
    for line in reversed(lines):
        if line.startswith("lab|") and len(line.split("|")) == len(FIELDS) + 1:
            return parse_row(line)
    return None


def world_pixel(row, world):
    x, y, width, height = row["content"]
    scale = width / 800 * row["zoom"]
    return (round(x + width / 2 + (world[0] - row["cx"]) * scale),
            round(y + height / 2 + (world[1] - row["cy"]) * scale))


def capture_run(binary, folder):
    folder.mkdir(parents=True, exist_ok=False)
    dpi_context(c.c_void_p(-4))
    original = w.POINT()
    assert get_cursor(c.byref(original))
    command = [str(binary.resolve()), "--presentation-lab", "--validate", "--redraw-hz", "240"]
    steps, shots = {}, {}
    with (folder / "native.log").open("wb") as output:
        app = subprocess.Popen(command, stdout=output, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            focus(hwnd)
            if foreground() != hwnd:
                assert post(hwnd, 0x86, 1, -1) and post(hwnd, 0x07, 0, 0)
            width, height = 1187, 733
            client_size(hwnd, width, height, 24, 30)

            def wait(name, predicate, seconds=7):
                deadline = time.monotonic() + seconds
                while time.monotonic() < deadline:
                    row = last_state(folder)
                    if row and predicate(row):
                        if name:
                            steps[name] = row
                        return row
                    assert app.poll() is None, (name, read(folder)[-8:])
                    time.sleep(0.045)
                raise AssertionError((name, last_state(folder)))

            def key(vk, scan, hold=0.055):
                assert post(hwnd, 0x100, vk, (scan << 16) | 1)
                time.sleep(hold)
                assert post(hwnd, 0x101, vk, 0xC0000000 | (scan << 16) | 1)

            def letter(symbol, scan):
                key(ord(symbol), scan)

            def move(point, held=False):
                x, y = point
                screen = w.POINT(x, y)
                assert client_to_screen(hwnd, c.byref(screen)) and set_cursor(screen.x, screen.y)
                time.sleep(0.05)
                arg = x | (y << 16)
                assert post(hwnd, 0x200, int(held), arg)
                return arg

            def mouse(point, release=None):
                down = move(point)
                assert post(hwnd, 0x201, 1, down)
                up = down
                if release is not None:
                    time.sleep(0.095)
                    up = move(release, held=True)
                assert post(hwnd, 0x202, 0, up)
                time.sleep(0.13)

            def button(index):
                x = width / display_scale - 12 - 258
                return (round((x + 12 + (index % 2) * 120.5 + 54) * display_scale),
                        round((145 + 39 + index // 2 * 29 + 12) * display_scale))

            def snap(name):
                pre = wait(name, lambda r: r["frame"] > 0 and r["outcome"] == "Some(Presented)")
                shots[name] = {"update": pre["id"], "image": capture(hwnd, folder / f"{name}.png")}
                return pre

            initial = wait("startup", lambda r: r["raster"] == "Direct" and r["tick"] >= 24 and
                           r["outcome"] == "Some(Presented)" and r["focused"])
            start = next(line.split("|") for line in read(folder) if line.startswith("start|"))
            display_scale = float(start[7])
            snap("direct")
            mouse(button(8))
            paused = wait("ui_pause", lambda r: r["paused"] and r["activations"] == initial["activations"] + 1)
            origin = paused["body"]
            selected_pixel = world_pixel(paused, [40 * origin[0], -40 * origin[1]])
            empty = world_pixel(paused, [-270.0, -35.0])
            mouse(empty)
            cleared = wait("empty_world", lambda r: r["body"] is None)
            mouse(selected_pixel)
            selected = wait("selected", lambda r: r["body"] is not None and r["world_presses"] > cleared["world_presses"])
            assert selected["body"][:3] == origin[:3]
            snap("selection")
            mouse(button(11), empty)
            drag = wait("drag_cancel", lambda r: r["blocked"] > selected["blocked"])
            assert drag["bodies"] == 8 and drag["activations"] == selected["activations"]

            letter("R", 0x13)
            modal = wait("modal_open", lambda r: r["modal"])
            mouse(selected_pixel)
            blocked = wait("modal_block", lambda r: r["blocked"] > modal["blocked"])
            assert blocked["world_presses"] == modal["world_presses"] and blocked["tick"] == modal["tick"]
            snap("modal")
            key(27, 0x01)
            wait("modal_cancel", lambda r: not r["modal"])

            letter("E", 0x12)
            key(0x27, 0x14D, 0.31)
            wait("zoom_pan", lambda r: r["zoom"] > 1.1 and r["cx"] > 8.0)
            snap("camera")
            letter("C", 0x2E)
            letter("F", 0x21)
            wait("follow", lambda r: abs(r["cx"] - 40 * r["body"][0]) < 0.001)
            letter("C", 0x2E)
            letter("V", 0x2F)
            wait("fixed_height_view", lambda r: r["visibility"] == "Fixed height" and r["content"][2:] == [width, height])
            letter("V", 0x2F)
            wait("logical_view", lambda r: r["visibility"] == "Logical")
            letter("2", 0x03)
            wait("fixed_unavailable", lambda r: r["visibility"] == "Logical" and r["raster"] == "Direct")
            letter("V", 0x2F)
            wait("fit_restored", lambda r: r["visibility"] == "Fit")
            letter("2", 0x03)
            wait("low_fixed", lambda r: r["raster"] == "Low" and r["attachment"] == 480000)
            snap("fixed")
            letter("L", 0x26)
            before = wait("linear", lambda r: r["outcome"] == "Some(Presented)" and r["raster"] == "Low" and r["filter"] == "Linear")
            mouse(button(5))
            disabled = wait("disabled_placement", lambda r: r["blocked"] > before["blocked"])
            assert disabled["activations"] == before["activations"] and disabled["placement"] == "ContinuousFit"
            letter("L", 0x26)
            letter("J", 0x24)
            integer = wait("integer", lambda r: r["placement"] == "IntegerFit" and r["content"][2:] == [800, 600])
            assert integer["content"][:2] == [193.0, 66.0]
            snap("integer-fit")
            mouse((24, 510))
            wait("bar_press", lambda r: r["world_presses"] > integer["world_presses"])

            key(0x78, 0x43)  # F9 deliberately rejects Linear + IntegerFit.
            key(0x76, 0x41)  # F7 applies an incompatible visibility to an already fixed view.
            skipped = wait("incompatible", lambda r: r["outcome"] == "Some(Skipped(IncompatibleSettings))")
            assert skipped["frame"] > 0
            time.sleep(0.15)
            assert last_state(folder)["frame"] == skipped["frame"]
            key(0x76, 0x41)
            wait("incompatible_recovered", lambda r: r["raster"] == "Low" and r["frame"] > skipped["frame"])

            letter("3", 0x04)
            wait("high_fixed", lambda r: r["raster"] == "High" and r["attachment"] == 1920000)
            width, height = 670, 500
            client_size(hwnd, width, height, 24, 30)
            small = wait("too_small", lambda r: r["outcome"] == "Some(Skipped(TooSmall))" and r["frame"] == 0)
            assert post(hwnd, 0x201, 1, 16 | (16 << 16)) and post(hwnd, 0x202, 0, 16 | (16 << 16))
            invalid = wait("pointer_after_resize", lambda r: r["blocked"] > small["blocked"])
            assert invalid["world_presses"] == small["world_presses"]
            letter("2", 0x03)
            wait("too_small_recovered", lambda r: r["outcome"] == "Some(Presented)" and r["raster"] == "Low")
            snap("resize-recovery")
            assert small["raster"] == "High"
            width, height = 1187, 733
            client_size(hwnd, width, height, 24, 30)
            letter("1", 0x02)
            wait("direct_recovered", lambda r: r["outcome"] == "Some(Presented)" and r["raster"] == "Direct" and r["content"][3] == height)

            letter("B", 0x30)
            wait("spawn_circle", lambda r: r["bodies"] == 9 and r["history_rows"] == 13)
            letter("X", 0x2D)
            wait("spawn_box", lambda r: r["bodies"] == 10 and r["history_rows"] == 14)
            letter("T", 0x14)
            teleported = wait("teleport", lambda r: r["body"][:2] == [0.0, 4.8])
            assert teleported["body"][3:5] == [0.0, -192.0]
            snap("teleported")
            letter("G", 0x22)
            letter("N", 0x31)
            manual = wait("manual_step", lambda r: r["tick"] == teleported["tick"] + 1)
            assert manual["paused"] and manual["body"][1] > 4.8
            letter("I", 0x17)
            wait("latest", lambda r: r["sampling"] == "Latest")
            snap("latest-paused")
            key(0x2E, 0x153)
            wait("removed", lambda r: r["bodies"] == 9 and r["body"] is None and r["history_rows"] == 13)
            letter("S", 0x1F)
            wait("reduced_speed", lambda r: r["slow"])
            key(32, 0x39)
            wait("resume", lambda r: not r["paused"] and r["tick"] > manual["tick"])
            steps["foreground_activation"] = activate_demo(hwnd)
            assert foreground() == hwnd
            def focus_wait(label, predicate):
                return wait(label, lambda row: predicate(row | {"focused": str(row["focused"]).lower()}))
            steps["focus"] = lose_focus(hwnd, focus_wait)
            key(0x77, 0x42)
            failed = wait("latched", lambda r: r["failed"])
            snap("failure")
            time.sleep(0.55)
            held = wait("latched_redraw", lambda r: r["failed"] and r["frame"] > failed["frame"] + 10)
            assert (held["tick"], held["remainder"], held["contacts"]) == (failed["tick"], failed["remainder"], failed["contacts"])
            for count in range(1, 5):
                letter("R", 0x13)
                wait(f"reset_dialog_{count}", lambda r: r["modal"])
                key(13, 0x1C)
                wait(f"reset_{count}", lambda r: r["resets"] == count and r["bodies"] == 8 and not r["failed"])
            wait("reset_resumed", lambda r: r["resets"] == 4 and r["tick"] >= 10)
            snap("reset")
            key(27, 0x01)
            assert app.wait(timeout=7) == 0
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=7)
            set_cursor(original.x, original.y)
            (folder / "execution.json").write_text(json.dumps(dict(command=command, exit=app.returncode,
                steps=steps, captures=shots), indent=2) + "\n", encoding="utf-8")


def verify(folder):
    lines = read(folder)
    data = json.loads((folder / "execution.json").read_bytes())
    rows = {r["id"]: r for line in lines if line.startswith("lab|") and (r := parse_row(line))}
    steps = data["steps"]
    assert data["exit"] == 0 and len(data["captures"]) >= 10
    press = steps["selected"]
    matching = [line for line in lines if line.startswith(f"pointer|{press['id']}|true|")]
    if not matching:
        matching = [line for line in lines if line.startswith("pointer|") and line.split("|")[2] == "true" and
                    steps["empty_world"]["id"] < int(line.split("|")[1]) <= press["id"]]
    assert matching
    _, _, _, where, pick = matching[-1].split("|")
    inside = re.fullmatch(r"Inside \{ world: (\[.*\]) \}", pick)
    assert inside, matching[-1]
    px, py = json.loads(where)
    x, y, width, height = press["content"]
    analytic = [(px - x - width / 2) * 800 / width, (py - y - height / 2) * 600 / height]
    assert math.dist(analytic, json.loads(inside[1])) < 1e-8
    assert any(line.endswith("|Bar") and line.startswith("pointer|") for line in lines)
    assert any(line.endswith("|Unavailable") and line.startswith("pointer|") for line in lines)
    assert any(line.endswith("|IntegerNeedsNearest") for line in lines if line.startswith("typed|"))
    assert any(line.endswith("|Some(IncompatibleVisibility)") for line in lines if line.startswith("draw|"))
    failed = [line for line in lines if line.startswith("failure|")]
    assert len(failed) == 1 and 'Step(SimulationNumerical("velocity outside the admitted domain"))' in failed[0]
    attempted = int(re.search(r"attempted: (\d+)", failed[0])[1])
    assert attempted == steps["latched"]["tick"] + 1
    for count in range(1, 5):
        first = next(row for row in rows.values() if row["resets"] == count)
        assert first["tick"] == first["completed"] == first["remainder"] == 0 and first["history_rows"] == 12
        assert first["history_bytes"] == steps["startup"]["history_bytes"]
    same_admission = 0
    draws = [line.split("|") for line in lines if line.startswith("draw|")]
    for a, b in zip(draws, draws[1:]):
        if a[1] == b[1]:
            assert a[2:5] == b[2:5]
            same_admission += 1
    assert same_admission > 30
    captures = data["captures"]
    png = runpy.run_path(str(REPO / "experiments/native-text/validate.py"))["png"]
    title_pixels = []
    world_ink = {}
    for name in ["direct", "fixed", "integer-fit", "camera"]:
        pixels = png(folder / f"{name}.png")
        assert captures[name]["image"]["size"] == [1187, 733]
        title_pixels.append([pixels(x, y) for y in range(15, 44) for x in range(20, 315)])
        row = rows[captures[name]["update"]]
        x, y = world_pixel(row, [-274.0, -178.0])
        width = round(row["content"][2] / 800 * row["zoom"] * 188)
        height = round(row["content"][3] / 600 * row["zoom"] * 28)
        world_ink[name] = sum(min(pixels(px, py)) > 175 for py in range(max(y, 134), y + height)
                              for px in range(max(x, 105), x + width))
        assert world_ink[name] > 30, (name, world_ink[name])
    assert all(p == title_pixels[0] for p in title_pixels[1:]), "native title pixels changed with world settings"
    camera = png(folder / "camera.png")
    assert camera(104, 598) == camera(2, 598) and camera(105, 598) != camera(2, 598)
    render = [line.split("|") for line in lines if line.startswith("render|") and "|true|" in line]
    assert {int(r[18]) for r in render} == {1}, "marker texture was uploaded again"
    for shot in captures:
        assert (folder / f"{shot}.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    result = dict(case_count=len(steps), successful_captures=sorted(captures), same_admission_draw_pairs=same_admission,
                  authoritative_pick=analytic, overlays_equal=True, world_label_ink_pixels=world_ink,
                  native_world_clip_verified=True, loaded_textures=1, peak_atlas_pages=max(int(r[16]) for r in render),
                  reset_history_reserved_bytes=steps["startup"]["history_bytes"], injected_attempt=attempted,
                  reset_count=steps["reset_resumed"]["resets"], lab_updates=len(rows))
    (folder / "summary.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--verify-existing", action="store_true")
    args = parser.parse_args()
    if not args.verify_existing:
        capture_run(args.binary, args.folder)
    print(json.dumps(verify(args.folder)), flush=True)


if __name__ == "__main__":
    main()
