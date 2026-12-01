"""Generate original PNG fixtures with Python's standard library."""
import argparse
import struct
import zlib
from pathlib import Path

SIGNATURE = b"\x89PNG\r\n\x1a\n"
ADAM7 = ((0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4),
         (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2))
ROOT = Path(__file__).resolve().parents[2]


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(width, height, depth, color, rows, extra=b"", interlace=0):
    header = struct.pack(">IIBBBBB", width, height, depth, color, 0, 0, interlace)
    scanlines = b"".join(b"\x00" + row for row in rows)
    return (SIGNATURE + chunk(b"IHDR", header) + extra
            + chunk(b"IDAT", zlib.compress(scanlines, 9)) + chunk(b"IEND", b""))


def atlas_pixel(x, y):
    blue = (38, 116, 220, 255)
    gold = (246, 183, 43, 255)
    white = (224, 232, 241, 255)
    local = x % 32
    if x < 32 and 7 <= local < 26 and 6 <= y < 25:
        return white if local <= 12 and y < 12 else blue
    if x >= 32 and abs(local - 15) + abs(y - 15) <= 11:
        return white if y < 10 else gold
    if 3 <= local < 12 and 23 <= y < 30:
        return (*gold[:3], 112) if x < 32 else (*blue[:3], 112)
    return (0, 0, 0, 0)


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def fixtures():
    atlas = [bytes(c for x in range(64) for c in atlas_pixel(x, y)) for y in range(32)]
    write(ROOT / "sandbox/assets/sprites/atlas.png", png(64, 32, 8, 6, atlas))
    target = ROOT / "crates/engine/tests/fixtures/assets"
    write(target / "rgb.png", png(2, 2, 8, 2, [bytes([7, 17, 27, 37, 47, 57]),
                                               bytes([67, 77, 87, 97, 107, 117])]))
    write(target / "rgba.png", png(2, 1, 8, 6, [bytes([4, 8, 12, 16, 32, 64, 128, 255])]))
    write(target / "gray.png", png(4, 1, 2, 0, [b"\x1b"]))
    write(target / "gray-alpha.png", png(2, 1, 8, 4, [bytes([13, 99, 17, 0])]))
    rgb_key = chunk(b"tRNS", struct.pack(">HHH", 1, 2, 3))
    write(target / "rgb-key.png", png(2, 1, 8, 2, [bytes([1, 2, 3, 9, 8, 7])], rgb_key))
    palette = chunk(b"PLTE", bytes([10, 20, 30, 40, 50, 60]))
    transparent = chunk(b"tRNS", bytes([0, 127]))
    write(target / "palette.png", png(2, 1, 1, 3, [b"\x40"], palette + transparent))
    write(target / "sixteen.png", png(1, 1, 16, 0, [b"\x12\x34"]))
    write(target / "oversize.png", png(4097, 1, 8, 0, [bytes(4097)]))
    adam_rows = []
    for x0, y0, dx, dy in ADAM7:
        for y in range(y0, 9, dy):
            adam_rows.append(bytes((11 * x + 17 * y) % 256 for x in range(x0, 9, dx)))
    write(target / "adam7.png", png(9, 9, 8, 0, adam_rows, interlace=1))


def baseline(output):
    for size in (64, 256, 1024):
        # RGB plus a transparent key. The pattern repeats without random state.
        def pixel(x, y):
            if size == 256 and (x // 16 + y // 16) % 2 == 0:
                return (0, 0, 0)
            return ((x * 13 + y * 3) & 255, (x * 5 + y * 7) & 255, (x ^ y) & 255)

        rows = [bytes(value for x in range(size) for value in pixel(x, y))
                for y in range(size)]
        key = chunk(b"tRNS", struct.pack(">HHH", 0, 0, 0)) if size == 256 else b""
        write(output / f"sprites/load-{size}.png", png(size, size, 8, 2, rows, key))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path)
    args = parser.parse_args()
    if args.baseline is None:
        fixtures()
    else:
        baseline(args.baseline)
