"""Capture and verify the production text demo on an uncovered Windows desktop."""
import argparse
import ctypes as c
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import time
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "native-viewport"))
from capture import capture, client_size, dpi_context, find_window, post, set_pos, wait_phase


def png(path):
    data = path.read_bytes()
    assert data.startswith(b"\x89PNG\r\n\x1a\n")
    chunks = {}
    offset = 8
    while offset < len(data):
        length = int.from_bytes(data[offset:offset + 4], "big")
        tag = data[offset + 4:offset + 8]
        chunks.setdefault(tag, bytearray()).extend(data[offset + 8:offset + 8 + length])
        offset += length + 12
    width = int.from_bytes(chunks[b"IHDR"][:4], "big")
    height = int.from_bytes(chunks[b"IHDR"][4:8], "big")
    rows = zlib.decompress(chunks[b"IDAT"])
    stride = width * 3 + 1
    assert len(rows) == stride * height
    assert all(rows[i] == 0 for i in range(0, len(rows), stride))

    def pixel(x, y):
        at = y * stride + x * 3 + 1
        return tuple(rows[at:at + 3])

    return pixel


def srgb(linear):
    return round(255 * (linear * 12.92 if linear <= 0.0031308 else 1.055 * linear ** (1 / 2.4) - 0.055))


def pixels(out, mask, observations):
    initial, camera, resized = [png(out / f"{name}.png") for name in ("initial", "camera", "resized")]
    mask_data = mask.read_bytes()
    header, body = mask_data.split(b"\n255\n", 1)
    assert header == b"P5\n14 15" and len(body) == 210
    dpi = observations["initial"]["dpi"]
    assert dpi == 96, f"exact coverage fixture requires 96 DPI, observed {dpi}"
    errors = []
    for sample in (initial, camera, resized):
        for x, rgba in ((551, (1, 1, 1, 1)), (590, (1, 0, 0, .5)), (629, (1, .68, .09, 1))):
            for origin in (x, x + 14):
                for index, coverage in enumerate(body):
                    actual = sample(origin - 1 + index % 14, 59 + index // 14)
                    expected = [srgb(channel * rgba[3] * coverage / 255) for channel in rgba[:3]]
                    if coverage == 0:
                        assert actual == (0, 0, 0), (origin, index, actual)
                    errors.extend(abs(a - e) for a, e in zip(actual, expected))
    assert max(errors) <= 6, f"coverage/alpha channel error {max(errors)}"

    def diff(a, b, box):
        x0, y0, x1, y1 = box
        return sum(a(x, y) != b(x, y) for y in range(y0, y1) for x in range(x0, x1))

    assert diff(initial, camera, (30, 22, 503, 138)) == 0
    counter_changes = diff(initial, camera, (29, 146, 425, 180))
    world_changes = diff(initial, camera, (380, 295, 680, 475))
    assert counter_changes > 60 and world_changes > 1000

    bar = tuple(srgb(c) for c in (.015, .021, .038))
    world = tuple(srgb(c) for c in (.037, .065, .105))
    for name, sample in (("initial", initial), ("camera", camera), ("resized", resized)):
        width, height = observations[name]["size"]
        edge = (width - height * 4 / 3) / 2
        assert edge > 25
        assert all(sample(x, y) == bar for x in (5, int(edge) - 2)
                   for y in range(320, min(height - 2, 630)))
    assert abs(initial(200, 575)[0] - world[0]) < 2
    edge = round((1100 - 680 * 4 / 3) / 2)
    clipped_ink = sum(initial(x, y)[0] > 170 and initial(x, y)[2] < 130
                      for x in range(edge, edge + 10) for y in range(475, 525))
    assert clipped_ink > 20

    def label_center(sample, center, angle, zoom):
        # Invert the known camera matrix and inspect only the label's world box.
        cos, sin = math.cos(angle), math.sin(angle)
        ratio = zoom * 680 / 600
        locations = []
        for y in range(285, 510):
            for x in range(290, 720):
                r, g, b = sample(x, y)
                if not (80 <= r <= 170 and g > 155 and b > 224):
                    continue
                dx, dy = (x + .5 - 550) / ratio, (y + .5 - 340) / ratio
                wx = center[0] + cos * dx - sin * dy
                wy = center[1] + sin * dx + cos * dy
                if 270 < wx < 530 and 253 < wy < 346:
                    locations.append((x, y))
        assert len(locations) > 600
        return tuple(round(sum(axis) / len(locations), 2) for axis in zip(*locations))

    initial_label = label_center(initial, (400, 300), 0, 1)
    moved_label = label_center(camera, (475, 275), .31, 1.35)
    assert 520 < initial_label[0] < 580 and 310 < initial_label[1] < 375
    assert moved_label[0] < initial_label[0] - 65 and moved_label[1] > initial_label[1] + 43
    gold_ink = sum(initial(x, y)[0] > initial(x, y)[2] for y in range(231, 245) for x in range(35, 195))
    sprite_underlay = initial(26, 223)
    stripe_over_sprite = initial(275, 250)
    assert gold_ink > 150 and sprite_underlay == (22, 70, 146)
    linear = [(v / 255 / 12.92 if v <= 10 else ((v / 255 + .055) / 1.055)**2.4)
              for v in (22, 70, 146)]
    stripe = tuple(srgb(a * .74 + b * .26) for a, b in zip((.07, .12, .24), linear))
    assert all(abs(a - b) <= 2 for a, b in zip(stripe, stripe_over_sprite))
    return dict(channel_comparisons=len(errors), maximum_channel_error=max(errors),
                unchanged_overlay_pixels=(503-30)*(138-22), changed_counter_pixels=counter_changes,
                changed_world_pixels=world_changes, gold_over_sprite_pixels=gold_ink,
                sprite_underlay=sprite_underlay, stripe_over_sprite=stripe_over_sprite,
                clipping_verified=True, gold_ink_next_to_clip=clipped_ink,
                initial_world_label_centroid=initial_label, moved_world_label_centroid=moved_label,
                observations=observations)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--mask", type=Path)
    parser.add_argument("--measure", action="store_true")
    parser.add_argument("--verify-existing", action="store_true")
    args = parser.parse_args()
    if args.verify_existing:
        verify(args.out, args.mask)
        return
    args.out.mkdir(parents=True, exist_ok=False)
    dpi_context(c.c_void_p(-4))
    log_path = args.out / "demo.log"
    command = [str(args.binary.resolve()), "--text-demo", "--measure" if args.measure else "--validation-sequence"]
    observations = {}
    started = time.monotonic()
    with log_path.open("wb") as log:
        app = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 16, 32, 0, 0, 0x11)
            if args.measure:
                assert app.wait(timeout=50) == 0
            else:
                for name in ("initial", "camera"):
                    wait_phase(log_path, name)
                    time.sleep(.16)
                    observations[name] = capture(hwnd, args.out / f"{name}.png")
                client_size(hwnd, 970, 600, 16, 32)
                wait_phase(log_path, "resize")
                time.sleep(.18)
                observations["resized"] = capture(hwnd, args.out / "resized.png")
                assert observations["resized"]["size"] == [970,600]
                assert post(hwnd, 0x0010, 0, 0)
                assert app.wait(timeout=5) == 0
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
    execution = dict(command=command, exit=app.returncode, elapsed_seconds=time.monotonic() - started)
    (args.out / "execution.json").write_text(json.dumps(execution, indent=2) + "\n")
    if not args.measure:
        (args.out / "observations.json").write_text(json.dumps(observations, indent=2) + "\n")
        verify(args.out, args.mask)


def verify(out, mask):
    observations = json.loads((out / "observations.json").read_text())
    verified = pixels(out, mask, observations)
    phases = [line for line in (out / "demo.log").read_text(encoding="utf-8").splitlines()
              if re.match("^sequence,", line)]
    verified["presentation_snapshots"] = phases
    (out / "verification.json").write_text(json.dumps(verified, indent=2) + "\n")
    print(json.dumps(verified))


if __name__ == "__main__":
    main()
