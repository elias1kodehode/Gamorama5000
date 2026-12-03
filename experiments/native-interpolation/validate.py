"""Exercise the 011F native path and verify its draw and admission records."""

import argparse
import csv
import ctypes as c
from ctypes import wintypes as w
import json
import math
from pathlib import Path
import runpy
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "native-viewport"))
from capture import bind, capture, client_size, client_to_screen, dpi_context, find_window, post, set_pos, u

focus = bind(u, "SetForegroundWindow", w.BOOL, w.HWND)
foreground = bind(u, "GetForegroundWindow", w.HWND)
get_cursor = bind(u, "GetCursorPos", w.BOOL, c.POINTER(w.POINT))
set_cursor = bind(u, "SetCursorPos", w.BOOL, c.c_int, c.c_int)


def read_trace(path):
    updates, frames, start = {}, [], None
    for row in csv.reader(path.read_text(encoding="utf-8", errors="replace").splitlines()):
        if not row:
            continue
        if row[0] == "start" and len(row) == 7:
            start = dict(zip(("solver_hz", "request_ceiling", "adapter", "backend", "present_mode", "dpi_scale"), row[1:]))
        if row[0] == "update" and len(row) == 14:
            (_, uid, elapsed, admitted, steps, tick, remainder, pause, slow,
             resets, reason, contacts, activations, extra) = row
            updates[int(uid)] = dict(elapsed=int(elapsed), admitted=int(admitted), steps=int(steps),
                tick=int(tick), remainder=int(remainder), pause=pause == "true", slow=slow == "true",
                resets=int(resets), reason=reason, contacts=int(contacts), activations=int(activations),
                extra=extra == "true")
        if row[0] == "draw" and len(row) == 22:
            (_, at, uid, update_at, mode, raster, width, height, alpha, px, py, pa, x, y, angle,
             x_draw, y_draw, angle_draw, camera, snapshot, published_camera, prior_issue) = row
            frames.append(dict(at=int(at), uid=int(uid), update_at=int(update_at), mode=mode,
                raster=raster, size=[int(width), int(height)], alpha=float(alpha),
                previous=list(map(float, (px, py, pa))), curr=list(map(float, (x, y, angle))),
                shown=list(map(float, (x_draw, y_draw, angle_draw))), camera=float(camera),
                snapshot=int(snapshot), published_camera=float(published_camera), prior_issue=prior_issue))
        if row[0] == "render" and len(row) == 6:
            (_, completed, presented, composites, prep, total) = row
            frames[-1].update(completed=int(completed), presented=presented == "true",
                composites=int(composites), draw_callback_ns=int(prep), render_total_ns=int(total))
    return updates, [f for f in frames if "completed" in f], start


def capture_run(binary, out):
    out.mkdir(parents=True, exist_ok=False)
    dpi_context(c.c_void_p(-4))
    original = w.POINT()
    assert get_cursor(c.byref(original))
    command = [str(binary.resolve()), "--interpolation-demo", "--validate"]
    trace = out / "native.log"
    observations = {}
    with trace.open("wb") as stream:
        app = subprocess.Popen(command, stdout=stream, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 24, 30, 0, 0, 0x11)
            focus(hwnd)
            if foreground() != hwnd:
                assert post(hwnd, 0x86, 1, -1) and post(hwnd, 0x07, 0, 0)
                observations["focus"] = "posted nonclient activation and focus"
            else:
                observations["focus"] = "Windows foreground"
            client_size(hwnd, 1000, 660, 24, 30)

            def wait(label, predicate):
                for _ in range(180):
                    updates, frames, _ = read_trace(trace)
                    if frames and predicate(frames[-1], updates[frames[-1]["uid"]]):
                        return frames[-1]
                    assert app.poll() is None, f"demo exited before {label}"
                    time.sleep(.025)
                raise AssertionError(f"missing {label}: {trace.read_text(encoding='utf-8', errors='replace')[-1800:]}")

            def key(vkey, scan):
                assert post(hwnd, 0x100, vkey, (scan << 16) | 1)
                time.sleep(.05)
                assert post(hwnd, 0x101, vkey, 0xC0000000 | (scan << 16) | 1)

            def shot(label, frame):
                observations[label] = {"near_draw_ns": frame["at"],
                                       "image": capture(hwnd, out / f"{label}.png")}

            row = wait("direct interpolation", lambda f, u: f["presented"] and f["size"] == [1000, 660]
                       and u["tick"] >= 6 and f["alpha"] > .2)
            for i in range(4):
                shot(f"interpolated-{i}", row)
                time.sleep(.055)
                row = wait("next frame", lambda f, u: f["presented"] and f["at"] > row["at"])

            point = w.POINT(70, 29)
            assert client_to_screen(hwnd, c.byref(point)) and set_cursor(point.x, point.y)
            time.sleep(.05)
            at = 70 | (29 << 16)
            assert post(hwnd, 0x200, 0, at) and post(hwnd, 0x201, 1, at) and post(hwnd, 0x202, 0, at)
            row = wait("one UI toggle", lambda f, u: f["mode"] == "Latest" and u["activations"] == 1)
            shot("latest", row)
            time.sleep(.30)
            key(ord("I"), 0x17)
            wait("interpolation restored", lambda f, u: f["mode"] == "Interpolated")
            key(ord("2"), 0x03)
            row = wait("fixed", lambda f, u: f["raster"] == "Fixed" and f["presented"])
            shot("fixed", row)
            key(ord("B"), 0x30)
            wait("body added", lambda f, u: u["extra"])
            wait("collision delivery", lambda f, u: u["contacts"] > 0)
            key(ord("C"), 0x2E)
            row = wait("sampled camera", lambda f, u: f["camera"] not in (240.0, 400.0, 560.0) and f["presented"])
            shot("follow", row)
            key(32, 0x39)
            wait("pause", lambda f, u: u["pause"] and f["alpha"] == 1.0)
            key(ord("T"), 0x14)
            row = wait("teleport", lambda f, u: u["reason"] == "teleport" and f["shown"][0] == 80.0)
            shot("teleport-paused", row)
            key(ord("N"), 0x31)
            wait("manual tick", lambda f, u: u["reason"] == "manual" and f["shown"][0] == 88.0)
            key(ord("B"), 0x30)
            wait("body removed", lambda f, u: not u["extra"])
            client_size(hwnd, 650, 500, 24, 30)
            row = wait("resized fixed", lambda f, u: f["size"] == [650, 500] and f["raster"] == "Fixed" and f["presented"])
            shot("resized", row)
            key(ord("3"), 0x04)
            wait("native skip with snapshot", lambda f, u: f["raster"] == "Strict" and not f["presented"]
                 and f["snapshot"] > 0 and f["prior_issue"] == "Some(TooSmall)")
            time.sleep(.20)
            key(ord("1"), 0x02)
            row = wait("direct recovery", lambda f, u: f["size"] == [650, 500] and f["raster"] == "Direct" and f["presented"])
            shot("recovered", row)
            key(32, 0x39)
            wait("resume", lambda f, u: not u["pause"] and u["reason"] == "resume")
            key(ord("S"), 0x1F)
            wait("full speed", lambda f, u: not u["slow"] and u["reason"] == "time-scale")
            time.sleep(.45)
            key(27, 0x01)
            assert app.wait(timeout=5) == 0
        finally:
            set_cursor(original.x, original.y)
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
            (out / "capture.json").write_text(json.dumps(
                dict(command=command, exit=app.returncode, observations=observations), indent=2),
                encoding="utf-8")


def verify_pixels(out, frames):
    helpers = runpy.run_path(str(Path(__file__).resolve().parents[1] / "native-text" / "validate.py"))
    png, srgb = helpers["png"], helpers["srgb"]
    blue = tuple(map(srgb, (.15, .55, 1.0)))
    gold = tuple(map(srgb, (1.0, .63, .10)))
    rows = {f["at"]: f for f in frames}
    observations = json.loads((out / "capture.json").read_bytes())["observations"]
    checked = {}
    for name, observation in observations.items():
        if name == "focus":
            continue
        width, height = observation["image"]["size"]
        f = rows[observation["near_draw_ns"]]
        assert f["size"] == [width, height]
        pixel = png(out / f"{name}.png")
        scale = min(width / 800, height / 600)
        center_x = width / 2 + (f["shown"][0] - f["camera"]) * scale
        center_y = height / 2 + (f["shown"][1] - 300) * scale
        colors = {"blue": [], "gold": []}
        for y in range(max(128, round(center_y) - 45), min(height, round(center_y) + 46)):
            for x in range(max(0, round(center_x) - 60), min(width, round(center_x) + 61)):
                color = pixel(x, y)
                if all(abs(a - b) <= 2 for a, b in zip(color, blue)):
                    colors["blue"].append(x)
                if all(abs(a - b) <= 2 for a, b in zip(color, gold)):
                    colors["gold"].append(x)
        assert len(colors["blue"]) > 100 and len(colors["gold"]) > 50, name
        label_pixels = (pixel(x, y) for y in range(18, 44) for x in range(20, 150))
        white_hud = sum(min(rgb) > 180 and max(rgb) - min(rgb) < 25 for rgb in label_pixels)
        assert white_hud > 20, name
        checked[name] = {"blue_pixels": len(colors["blue"]), "gold_pixels": len(colors["gold"]),
                         "blue_centroid_x": sum(colors["blue"]) / len(colors["blue"]),
                         "bright_achromatic_label_pixels": white_hud}
    sequence = [checked[f"interpolated-{i}"]["blue_centroid_x"] for i in range(4)]
    assert all(b > a + 2 for a, b in zip(sequence, sequence[1:])), sequence
    return checked


def verify(out):
    updates, frames, start = read_trace(out / "native.log")
    assert start and frames and updates
    remainder = tick = 0
    for uid, u in updates.items():
        if u["pause"]:
            assert u["admitted"] == 0 and u["steps"] in (0, 1)
        else:
            expected_admitted = u["elapsed"] // 2 if u["slow"] else u["elapsed"]
            assert expected_admitted == u["admitted"]
            due, remainder = divmod(remainder + u["admitted"] * 30, 10**9)
            assert min(4, due) == u["steps"], uid
        tick += u["steps"]
        assert (tick, remainder) == (u["tick"], u["remainder"]), uid
    max_position_error = max_angle_error = 0.0
    presentations = []
    same_admission = held_moving_pair = zero_tick_progress = latest_held = latest_steps = skipped = 0
    for f in frames:
        u = updates[f["uid"]]
        assert f["completed"] >= f["at"] >= f["update_at"]
        px, py, pa = f["previous"]
        x, y, angle = f["curr"]
        if f["mode"] == "Latest":
            assert f["alpha"] == -1.0
            expected = [40 * x, -40 * y, -angle]
        else:
            assert f["alpha"] == (1.0 if u["pause"] else u["remainder"] / 10**9)
            a = f["alpha"]
            delta = (angle - pa + math.pi) % math.tau - math.pi
            expected = [40 * (px + a * (x - px)), -40 * (py + a * (y - py)),
                        -pa - a * delta]
        max_position_error = max(max_position_error, math.dist(f["shown"][:2], expected[:2]))
        max_angle_error = max(max_angle_error, abs(math.remainder(f["shown"][2] - expected[2], math.tau)))
        if f["presented"]:
            assert f["composites"] == int(f["raster"] != "Direct")
            presentations.append(f)
        else:
            assert f["raster"] == "Strict" and f["snapshot"] > 0
            skipped += 1
    for a, b in zip(frames, frames[1:]):
        if a["size"] == b["size"] and a["snapshot"] > 0:
            assert b["snapshot"] == a["snapshot"] + int(a["presented"])
            expected_camera = a["camera"] if a["presented"] else a["published_camera"]
            assert abs(expected_camera - b["published_camera"]) < 1e-9
    for a, b in zip(presentations, presentations[1:]):
        ua, ub = updates[a["uid"]], updates[b["uid"]]
        if a["mode"] != b["mode"] or ua["resets"] != ub["resets"] or ub["pause"]:
            continue
        if b["mode"] == "Interpolated":
            if a["uid"] == b["uid"]:
                assert a["shown"] == b["shown"] and a["alpha"] == b["alpha"]
                same_admission += 1
                held_moving_pair += int(a["previous"][0] != a["curr"][0])
            elif ua["tick"] == ub["tick"] and a["shown"] != b["shown"]:
                assert ub["steps"] == 0 and a["alpha"] < b["alpha"]
                zero_tick_progress += 1
        elif a["shown"] == b["shown"]:
            latest_held += 1
        else:
            assert ub["tick"] > ua["tick"]
            latest_steps += 1
    assert max_position_error < 1e-9 and max_angle_error < 1e-12
    assert zero_tick_progress and latest_held and latest_steps and skipped
    assert max(u["contacts"] for u in updates.values()) > 0
    assert max(u["activations"] for u in updates.values()) == 1
    assert {"pause", "teleport", "manual", "resume", "time-scale"} <= {u["reason"] for u in updates.values()}
    assert any(updates[f["uid"]]["reason"] == "teleport" and f["shown"] == [80.0, 220.0, 0.0]
               for f in presentations)
    assert any(updates[f["uid"]]["extra"] for f in presentations)
    assert len({f["shown"][2] for f in presentations}) > 30
    first, last = presentations[0], presentations[-1]
    seconds = (last["completed"] - first["completed"]) / 1e9
    segment = [f for f in presentations if updates[f["uid"]]["slow"]
               and not updates[f["uid"]]["pause"] and updates[f["uid"]]["resets"] == 0]
    slow_seconds = (segment[-1]["completed"] - segment[0]["completed"]) / 1e9
    slow_tick_hz = (updates[segment[-1]["uid"]]["tick"] - updates[segment[0]["uid"]]["tick"]) / slow_seconds
    summary = dict(start=start, draws=len(frames), presentations=len(presentations),
        successful_presentations_per_second=(len(presentations) - 1) / seconds,
        callbacks_per_second=(len(frames) - 1) / seconds,
        reduced_speed_tick_hz=slow_tick_hz,
        zero_tick_update_presentations=sum(updates[f["uid"]]["steps"] == 0 for f in presentations),
        distinct_interpolated_pairs_after_zero_tick_admission=zero_tick_progress,
        held_interpolated_pairs_same_admission=same_admission,
        held_moving_pairs_same_admission=held_moving_pair,
        latest_held_pairs=latest_held, latest_steps=latest_steps, skipped=skipped,
        max_position_error=max_position_error, max_wrapped_angle_error=max_angle_error,
        ui_activations=1, count_contact_begins=max(u["contacts"] for u in updates.values()),
        pixels=verify_pixels(out, frames))
    (out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    assert held_moving_pair > 0, summary
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--verify-existing", action="store_true")
    args = parser.parse_args()
    if not args.verify_existing:
        capture_run(args.binary, args.out)
    print(json.dumps(verify(args.out)))


if __name__ == "__main__":
    main()
