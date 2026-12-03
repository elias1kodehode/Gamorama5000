"""Convert clean GPU readbacks to PNG and check shared presentation invariants."""
import argparse
import json
from pathlib import Path
import struct
import zlib


def read_ppm(path):
    kind, size, depth, pixels = path.read_bytes().split(b"\n", 3)
    width, height = map(int, size.split())
    assert kind == b"P6" and depth == b"255" and len(pixels) == width * height * 3, path
    return width, height, pixels


def png_chunk(kind, payload):
    content = kind + payload
    return struct.pack(">I", len(payload)) + content + struct.pack(">I", zlib.crc32(content))


def png(width, height, pixels):
    stride = width * 3
    rows = b"".join(b"\0" + pixels[start:start + stride] for start in range(0, len(pixels), stride))
    return (b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + png_chunk(b"sRGB", b"\0") + png_chunk(b"IDAT", zlib.compress(rows, 9))
            + png_chunk(b"IEND", b""))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", type=Path)
    args = parser.parse_args()
    results = {}
    for mode in ("fit", "stretch", "nearest", "linear", "matched"):
        for frame, size in ((9, (960, 640)), (40, (601, 801)), (70, (961, 641))):
            source = args.captures / f"{mode}-{frame}.ppm"
            width, height, rgb = read_ppm(source)
            assert (width, height) == size, source

            def pixel(x, y):
                offset = (y * width + x) * 3
                return tuple(rgb[offset:offset + 3])

            # White alternating stripes and the solid underline occupy the same
            # physical pixels even when the presentation target changes.
            for y in range(12, 30):
                for x in range(12, 84):
                    assert (pixel(x, y) == (255, 255, 255)) == (x % 2 == 0 or y == 29), source
            quarter = pixel(width // 2, 2)
            assert (quarter == (0, 0, 0)) == (mode != "stretch" and frame == 40), source
            source.with_suffix(".png").write_bytes(png(width, height, rgb))
            results[source.stem] = {"width": width, "height": height, "overlay_pixels_checked": 72 * 18,
                                    "top_center_rgb": quarter}
    for frame in (9, 40, 70):
        _, _, nearest = read_ppm(args.captures / f"nearest-{frame}.ppm")
        _, _, linear = read_ppm(args.captures / f"linear-{frame}.ppm")
        assert nearest != linear
        results[f"filter_comparison_{frame}"] = {
            "different_rgb_components": sum(a != b for a, b in zip(nearest, linear, strict=True))
        }
    (args.captures / "pixel-verification.json").write_text(json.dumps(results, indent=2) + "\n",
                                                           encoding="utf-8")


if __name__ == "__main__":
    main()
