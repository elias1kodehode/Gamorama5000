"""Check selected client pixels and presentation diagnostics in a completed capture."""
import argparse
import json
from pathlib import Path
import struct
import zlib


def read_png(path):
    data = path.read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    width, height = struct.unpack_from(">II", data, 16)
    # The capture tool emits IHDR, one IDAT with unfiltered RGB rows, and IEND.
    assert data[37:41] == b"IDAT" and data[-8:-4] == b"IEND"
    rows = zlib.decompress(data[41:-16])
    pitch = width * 3 + 1
    assert len(rows) == height * pitch and not any(rows[::pitch])

    def pixel(x, y):
        assert 0 <= x < width and 0 <= y < height
        offset = y * pitch + x * 3 + 1
        return tuple(rows[offset:offset + 3])

    return width, height, pixel


def verify(out):
    observations = json.loads((out / "observations.json").read_text())
    black = (0, 0, 0)
    edge_results = {}
    for name, points in {
        "fit-wide": [(159, 360), (160, 360), (1119, 360), (1120, 360)],
        "fit-odd": [(159, 360), (160, 360), (1119, 360), (1120, 360)],
        "fit-ultrawide": [(359, 360), (360, 360), (1319, 360), (1320, 360)],
        "fit-portrait": [(300, 174), (300, 175), (300, 625), (300, 626)],
    }.items():
        _, _, pixel = read_png(out / f"{name}.png")
        samples = [pixel(*point) for point in points]
        assert [value == black for value in samples] == [True, False, False, True], name
        edge_results[name] = dict(points=points, samples=samples)
    _, _, odd = read_png(out / "fit-odd.png")
    assert odd(159, 648) == black and odd(160, 648) == (255, 209, 56)
    assert odd(1120, 648) == black

    overlay_region = [(x, y) for y in range(12, 36) for x in range(12, 108)]
    expected_overlay = [odd(*p) for p in overlay_region]
    for name in ("fixed-height", "camera-motion", "legacy-policy", "after-minimize", "second-monitor"):
        _, _, pixel = read_png(out / f"{name}.png")
        assert [pixel(*p) for p in overlay_region] == expected_overlay, name
        assert pixel(55, 18) == (255, 255, 255), name
    for name in ("fit-four-three", "fit-odd", "fixed-height", "camera-motion"):
        width, height, pixel = read_png(out / f"{name}.png")
        disk = [(x, y) for y in range(37, height - 5) for x in range(4, width - 4)
                if pixel(x, y) == (48, 129, 212)]
        span_x = max(x for x, _ in disk) - min(x for x, _ in disk) + 1
        span_y = max(y for _, y in disk) - min(y for _, y in disk) + 1
        assert abs(span_x - span_y) <= 2 and span_x > 100, name
        observations[name]["circle_span_px"] = [span_x, span_y]

    _, _, pixel = read_png(out / "fit-four-three.png")
    assert pixel(420, 415) == (242, 184, 41)
    assert all(abs(a - b) <= 2 for a, b in zip(pixel(420, 435), (189, 158, 140), strict=True))

    log = (out / "demo.log").read_text()
    presented = [line for line in log.splitlines() if line.startswith("present,")]
    rows = [list(map(float, line.split(",")[1:])) for line in presented]
    assert "unavailable" in log
    assert all(a[1] < b[1] and a[0] <= b[0] for a, b in zip(rows, rows[1:]))
    stable = [row for row in rows if row[2:4] == [1281, 720]]
    generation = stable[0][0]
    states = [row for row in stable if row[0] == generation]
    assert [row[7:9] for row in states[:4]] == [[800, 600], [1067.5, 600], [1067.5, 600], [1281, 720]]
    assert "position: [475.0, 275.0]" in log and "zoom: 1.35" in log
    assert all(v["dpi"] == 96 for v in observations.values())
    assert observations["tiny-os-clamped"]["size"] == [2, 2]
    (out / "pixel-verification.json").write_text(json.dumps({
        "captures": len(observations), "observations": observations,
        "fit_edge_samples": edge_results, "identical_overlay_pixels_per_comparison": len(expected_overlay),
        "observed_snapshot_changes": presented, "scripted_camera_confirmed": True,
        "tiny_actual_physical_size": [2, 2], "same_dpi_monitor_move": True,
        "capture_source": "client screen pixels composited by Windows, not in-process GPU readback"
    }, indent=2) + "\n", encoding="utf-8")


def verify_half_pixel(out):
    observations = json.loads((out / "observations.json").read_text())
    log = (out / "demo.log").read_text()
    snapshots = [list(map(float, line.split(",")[1:]))
                 for line in log.splitlines() if line.startswith("present,")]
    results = []
    for width, height, first_y, end_y in ((656, 603, 55, 547), (328, 301, 27, 273),
                                         (1312, 1201, 108, 1092)):
        name = f"fit-{width}x{height}"
        actual_w, actual_h, pixel = read_png(out / f"{name}.png")
        assert (actual_w, actual_h) == (width, height)
        assert observations[name]["dpi"] == 96
        record = next(r for r in snapshots if r[2:4] == [width, height])
        assert record[10] == first_y + 0.5 and record[12] == end_y + 0.5
        assert record[13:17] == [0, first_y, width, end_y - first_y]
        column = width // 2
        rows = [first_y - 1, first_y, end_y - 1, end_y]
        samples = [pixel(column, row) for row in rows]
        assert [v == (0, 0, 0) for v in samples] == [True, False, False, True], name
        assert pixel(55, 18) == (255, 255, 255), name
        results.append(dict(size=[width, height], generation=int(record[0]), frame_id=int(record[1]),
                            scissor_rows=[first_y, end_y], sample_column=column,
                            sampled_rows=rows, sampled_rgb=samples))
    assert all(a["frame_id"] < b["frame_id"] and a["generation"] < b["generation"]
               for a, b in zip(results, results[1:]))
    (out / "pixel-verification.json").write_text(json.dumps({
        "captures": len(results), "results": results,
        "capture_source": "Windows-composited client pixels, not in-process GPU readback"
    }, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--half-pixel", action="store_true")
    args = parser.parse_args()
    (verify_half_pixel if args.half_pixel else verify)(args.out)
