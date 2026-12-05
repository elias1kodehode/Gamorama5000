"""Capture and verify configurable world panels using the existing Windows harness."""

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
sys.path.insert(0, str(REPO / "experiments/native-presentation-lab"))
from validate import (activate_demo, capture, client_size, client_to_screen, dpi_context, find_window,
                      focus, foreground, get_cursor, lose_focus, parse_row, post, set_cursor, set_pos, world_pixel)


def lines(folder):
    return (folder / "native.log").read_text(encoding="utf-8").splitlines()


def panel_row(line):
    _, uid, separate, shown, generation, size, dpi, bounds, active, retired, peak, allocations, reuses = line.split("|")
    return dict(id=int(uid), separate=separate == "true", shown=int(shown), generation=int(generation), size=json.loads(size),
                dpi=float(dpi), panel=json.loads(bounds), active=int(active), retired=int(retired), peak=int(peak),
                allocations=int(allocations), reuses=int(reuses))


def current(folder):
    panel = None
    for line in reversed(lines(folder)):
        if line.startswith("panel|") and line.count("|") == 12:
            panel = panel or panel_row(line)
        elif line.startswith("lab|") and panel and line.split("|", 2)[1] == str(panel["id"]):
            return parse_row(line) | panel
    return None


def save(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def run(binary, folder):
    folder.mkdir(parents=True, exist_ok=False)
    dpi_context(c.c_void_p(-4))
    original = w.POINT()
    assert get_cursor(c.byref(original))
    cmd = [str(binary.resolve()), "--presentation-lab", "--validate", "--redraw-hz", "120"]
    steps, shots = {}, {}
    with (folder / "native.log").open("wb") as out:
        process = subprocess.Popen(cmd, stdout=out, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(process.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            focus(hwnd)
            if foreground() != hwnd:
                assert post(hwnd, 0x86, 1, -1) and post(hwnd, 0x07, 0, 0)
            client_size(hwnd, 1187, 733, 24, 30)

            def wait(name, accept, seconds=6):
                deadline = time.monotonic() + seconds
                while time.monotonic() < deadline:
                    row = current(folder)
                    if row and accept(row):
                        if name:
                            steps[name] = row
                        return row
                    assert process.poll() is None, (name, lines(folder)[-5:])
                    time.sleep(0.035)
                raise AssertionError((name, current(folder)))

            def key(vk, scan, held=0.06):
                assert post(hwnd, 0x100, vk, (scan << 16) | 1)
                time.sleep(held)
                assert post(hwnd, 0x101, vk, 0xC0000000 | (scan << 16) | 1)

            def letter(symbol, scan):
                key(ord(symbol), scan)

            def move(point):
                x, y = point
                cursor = w.POINT(x, y)
                assert client_to_screen(hwnd, c.byref(cursor)) and set_cursor(cursor.x, cursor.y)
                time.sleep(0.05)
                arg = x | (y << 16)
                assert post(hwnd, 0x200, 0, arg)
                return arg

            def click(point):
                arg = move(point)
                assert post(hwnd, 0x201, 1, arg) and post(hwnd, 0x202, 0, arg)
                time.sleep(0.10)

            def presented(r):
                return r["shown"] != 0 and r["outcome"] == "Some(Presented)"

            def snap(name, accept):
                first = wait(None, lambda r: presented(r) and accept(r))
                # Paint the HUD after an update has observed the new published layout.
                row = wait(name, lambda r: r["id"] >= first["id"] + 3 and presented(r) and accept(r))
                shots[name] = dict(id=row["id"], capture=capture(hwnd, folder / f"{name}.png"))
                return row

            initial = wait("startup", lambda r: presented(r) and r["size"] == [1187, 733] and r["tick"] > 22 and r["focused"])
            assert initial["dpi"] == 1.0
            key(32, 0x39)
            full = snap("full-client", lambda r: r["paused"] and r["panel"] == [0, 0, 1187, 733])
            arg = move((982, 312))  # Pause on the right settings rail.
            assert post(hwnd, 0x201, 1, arg)
            down = wait("captured_press", lambda r: r["blocked"] > full["blocked"])
            letter("P", 0x19)
            split = snap("separate-direct", lambda r: r["panel"] == [12, 145, 893, 488])
            assert split["generation"] == full["generation"]
            assert post(hwnd, 0x202, 0, arg)
            time.sleep(0.16)
            released = wait("captured_release", lambda r: r["id"] > split["id"])
            assert released["paused"] and released["activations"] == down["activations"]

            # The settings control is in the client and outside the separate world panel.
            click((982, 457))
            via_button = wait("panel_button", lambda r: r["activations"] == released["activations"] + 1 and r["panel"][0] == 0)
            letter("P", 0x19)
            again = wait("separate_restored", lambda r: r["panel"] == split["panel"] and r["shown"] > via_button["shown"])
            assert again["body"] is not None
            location = world_pixel(again, [40 * again["body"][0], -40 * again["body"][1]])
            click(world_pixel(again, [-170.0, -55.0]))
            empty = wait("world_empty", lambda r: r["body"] is None)
            click(location)
            picked = snap("world-selection", lambda r: r["body"] is not None and r["world_presses"] > empty["world_presses"])
            assert picked["body"][:3] == again["body"][:3]
            click((1110, 529))
            outside = wait("outside_press", lambda r: r["world_presses"] > picked["world_presses"])
            assert outside["body"] == picked["body"]
            letter("R", 0x13)
            modal = wait("modal", lambda r: r["modal"])
            click(location)
            blocked = wait("modal_blocks", lambda r: r["blocked"] > modal["blocked"])
            assert blocked["world_presses"] == modal["world_presses"] and blocked["tick"] == modal["tick"]
            key(27, 0x01)
            wait("modal_cancel", lambda r: not r["modal"])

            letter("E", 0x12)
            key(0x27, 0x14D, 0.30)
            snap("camera", lambda r: r["zoom"] > 1.1 and r["cx"] > 8)
            letter("C", 0x2E)
            letter("V", 0x2F)
            snap("fixed-height-direct", lambda r: r["visibility"] == "Fixed height" and r["content"] == [12, 145, 893, 488])
            letter("V", 0x2F)
            wait("legacy-logical-direct", lambda r: r["visibility"] == "Logical" and r["content"] == [12, 145, 893, 488])
            letter("V", 0x2F)
            wait("fit-direct", lambda r: r["visibility"] == "Fit" and abs(r["content"][2] - 488 * 4 / 3) < 1e-8)

            letter("2", 0x03)
            nearest = snap("fixed-nearest", lambda r: r["raster"] == "Low" and r["active"] == 480000)
            letter("L", 0x26)
            snap("fixed-linear", lambda r: r["filter"] == "Linear" and r["shown"] > nearest["shown"] + 1)
            letter("L", 0x26)
            letter("J", 0x24)
            integer = snap("fixed-integer", lambda r: r["content"] == [258, 239, 400, 300])
            assert integer["allocations"] == 1 and integer["retired"] == 0
            for index in range(8):
                letter("P", 0x19)
                row = wait(f"reuse_{index}", lambda r: presented(r) and r["separate"] == bool(index % 2) and
                           r["panel"] == (split["panel"] if index % 2 else full["panel"]))
                assert row["active"] == 480000 and row["allocations"] == 1 and row["retired"] == 0
            assert row["reuses"] > integer["reuses"]

            previous = current(folder)
            letter("3", 0x04)
            skipped = wait("too_small_same_metrics", lambda r: r["outcome"] == "Some(Skipped(TooSmall))")
            assert skipped["generation"] == previous["generation"] and skipped["shown"] != 0
            time.sleep(0.17)
            assert current(folder)["shown"] == skipped["shown"]
            letter("2", 0x03)
            wait("after_target_recovery", lambda r: presented(r) and r["shown"] > skipped["shown"])
            client_size(hwnd, 665, 491, 24, 30)
            wait("too_small_resize", lambda r: r["size"] == [665, 491] and r["shown"] == 0 and r["outcome"] == "Some(Skipped(TooSmall))")
            letter("J", 0x24)
            recovered = snap("resize-recovery", lambda r: r["size"] == [665, 491] and r["separate"] and r["placement"] == "ContinuousFit")
            assert recovered["allocations"] == 1 and recovered["active"] == 480000
            client_size(hwnd, 1187, 733, 24, 30)
            wait("original_size", lambda r: presented(r) and r["panel"] == split["panel"])
            letter("1", 0x02)
            wait("back_to_direct", lambda r: presented(r) and r["raster"] == "Direct")

            steps["foreground"] = activate_demo(hwnd)
            def focus_wait(label, predicate):
                return wait(label, lambda r: predicate(r | {"focused": str(r["focused"]).lower()}))
            steps["real_focus"] = lose_focus(hwnd, focus_wait)
            client_size(hwnd, 670, 225, 24, 30)
            invalid = wait("invalid_direct", lambda r: r["size"] == [670, 225] and r["shown"] == 0 and
                           r["outcome"] == "Some(Skipped(InvalidDestination))")
            time.sleep(0.45)
            still = wait("invalid_continues", lambda r: r["id"] >= invalid["id"] + 12 and r["shown"] == 0)
            assert still["separate"] and still["outcome"] == invalid["outcome"]
            letter("P", 0x19)
            wait("full_recovery", lambda r: presented(r) and r["panel"] == [0, 0, 670, 225])
            client_size(hwnd, 1187, 733, 24, 30)
            snap("restored-full", lambda r: r["panel"] == full["panel"])
            key(27, 0x01)
            assert process.wait(timeout=7) == 0
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=7)
            set_cursor(original.x, original.y)
            save(folder / "execution.json", dict(command=cmd, exit=process.returncode, steps=steps, screenshots=shots))


def verify(folder):
    record = json.loads((folder / "execution.json").read_bytes())
    steps = record["steps"]
    assert record["exit"] == 0
    trace = lines(folder)
    events = [line.split("|", 5) for line in trace if line.startswith("panel_pointer|")]
    press = next(r for r in events if r[2] == "true" and steps["full-client"]["id"] < int(r[1]) <= steps["captured_press"]["id"])
    release = next(r for r in events if r[2] == "false" and steps["separate-direct"]["id"] < int(r[1]) <= steps["captured_release"]["id"])
    assert press[5].startswith("Inside") and release[5] == "OutsidePanel"
    assert press[4] == release[4] and int(release[3]) > int(press[3])
    assert steps["native focus loss"]["focused"] is False and steps["native focus restored"]["focused"] is True
    inside = [row.split("|") for row in trace if row.startswith("pointer|") and "|true|" in row and
              steps["world_empty"]["id"] < int(row.split("|")[1]) <= steps["world-selection"]["id"]]
    _, _, _, physical, pick = inside[0]
    px, py = json.loads(physical)
    picked = json.loads(re.fullmatch(r"Inside \{ world: (\[.*\]) \}", pick)[1])
    independent = [(px - 458.5) * 600 / 488, (py - 389.0) * 600 / 488]
    assert math.dist(picked, independent) < 1e-9
    assert steps["fixed-integer"]["content"] == [258, 239, 400, 300]
    assert {steps[f"reuse_{i}"]["allocations"] for i in range(8)} == {1}
    assert steps["resize-recovery"]["peak"] == 480000 and steps["resize-recovery"]["retired"] == 0

    png = runpy.run_path(str(REPO / "experiments/native-text/validate.py"))
    read_pixel, srgb = png["png"], png["srgb"]
    names = ["full-client", "separate-direct", "fixed-nearest", "fixed-linear", "fixed-integer", "camera"]
    samples = {n: read_pixel(folder / f"{n}.png") for n in names}
    title = [[p(x, y) for y in range(14, 44) for x in range(20, 315)] for p in samples.values()]
    assert len(set(title[0])) > 10 and all(a == title[0] for a in title[1:])
    bar = tuple(srgb(v) for v in (.012, .022, .043))
    target = tuple(srgb(v) for v in (.036, .066, .104))
    def close(actual, expected):
        return max(abs(a - b) for a, b in zip(actual, expected)) <= 1
    for name in ["fixed-nearest", "fixed-linear", "fixed-integer"]:
        p = samples[name]
        left, top, _, height = steps[name]["content"]
        x = math.ceil(left - .5)
        y = round(top + height / 2)
        assert close(p(x - 1, y), bar) and close(p(x + 3, y), target), (name, p(x - 1, y), p(x + 3, y))
    # The one-to-one integer image provides the source texels of the paused
    # scene. Predict both samplers at the continuous destination pixel centers.
    left, top, width, height = steps["fixed-nearest"]["content"]
    nearest, linear, integer = (samples[f"fixed-{mode}"] for mode in ("nearest", "linear", "integer"))
    nearest_error, linear_error, compared, ties = 0, 0, 0, 0
    def decode(channel):
        v = channel / 255
        return v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4
    for x in range(195, 221):
        for y in range(256, 281):
            sx, sy = (x + .5 - left) * 400 / width, (y + .5 - top) * 300 / height
            if any(abs(v - round(v)) < 1e-6 for v in (sx, sy)):
                ties += 1  # Adjacent nearest texels meet at this exact coordinate.
            else:
                expected = integer(258 + int(sx), 239 + int(sy))
                nearest_error = max(nearest_error, *(abs(a - b) for a, b in zip(nearest(x, y), expected)))
                compared += 1
            u, v = sx - .5, sy - .5
            i, j = math.floor(u), math.floor(v)
            taps = [(integer(258 + i + dx, 239 + j + dy), (1 - abs(u - i - dx)) * (1 - abs(v - j - dy)))
                    for dx in (0, 1) for dy in (0, 1)]
            expected = [srgb(sum(decode(color[k]) * weight for color, weight in taps)) for k in range(3)]
            linear_error = max(linear_error, *(abs(a - b) for a, b in zip(linear(x, y), expected)))
    assert compared > 600 and nearest_error <= 1 and linear_error <= 5
    direct = samples["camera"]
    assert close(direct(132, 421), bar) and not close(direct(133, 421), bar)
    ink = {}
    for name in ("separate-direct", "fixed-nearest", "fixed-integer", "camera"):
        row = steps[name]
        x, y = world_pixel(row, [-274, -178])
        p = samples[name]
        ink[name] = sum(min(p(a, b)) > 170 for a in range(x, x + 130) for b in range(y, y + 20))
        assert ink[name] > 25, (name, ink[name])
    result = dict(screenshots=len(record["screenshots"]), panel_changes_with_same_fixed_target=8, allocations=1,
                  world_point=picked, independent_world_point=independent, persistent_generation=int(press[4]),
                  event_frames=[int(press[3]), int(release[3])], overlay_title_pixels_equal=True,
                  world_text_ink_pixels=ink, direct_scissor_pixel=133, fixed_edge_samples_verified=3,
                  continuous_composite=dict(nearest_pixels=compared, nearest_ties_excluded=ties,
                                            nearest_max_channel_error=nearest_error, linear_pixels=compared + ties,
                                            linear_max_channel_error=linear_error), native_focus=True)
    save(folder / "summary.json", result)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--verify-existing", action="store_true")
    args = parser.parse_args()
    if not args.verify_existing:
        run(args.binary, args.folder)
    print(json.dumps(verify(args.folder)), flush=True)
