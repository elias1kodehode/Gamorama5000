"""Bounded Windows capture of the production viewport demo. Run on an uncovered desktop."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import struct
import subprocess
import time
import zlib

u = c.WinDLL("user32", use_last_error=True)
g = c.WinDLL("gdi32", use_last_error=True)


def bind(dll, name, restype, *args):
    func = getattr(dll, name)
    func.restype, func.argtypes = restype, args
    return func


H = w.HWND
I = c.c_int
DWORD = w.DWORD
REFRECT = c.POINTER(w.RECT)
Find = c.WINFUNCTYPE(w.BOOL, H, w.LPARAM)
enum_windows = bind(u, "EnumWindows", w.BOOL, Find, w.LPARAM)
pid_for = bind(u, "GetWindowThreadProcessId", DWORD, H, c.POINTER(DWORD))
visible = bind(u, "IsWindowVisible", w.BOOL, H)
window_rect = bind(u, "GetWindowRect", w.BOOL, H, REFRECT)
client_rect = bind(u, "GetClientRect", w.BOOL, H, REFRECT)
client_to_screen = bind(u, "ClientToScreen", w.BOOL, H, c.POINTER(w.POINT))
set_pos = bind(u, "SetWindowPos", w.BOOL, H, H, I, I, I, I, w.UINT)
show = bind(u, "ShowWindow", w.BOOL, H, I)
post = bind(u, "PostMessageW", w.BOOL, H, w.UINT, w.WPARAM, w.LPARAM)
get_dpi = bind(u, "GetDpiForWindow", w.UINT, H)
dpi_context = bind(u, "SetProcessDpiAwarenessContext", w.BOOL, w.HANDLE)
get_dc = bind(u, "GetDC", w.HDC, H)
release_dc = bind(u, "ReleaseDC", I, H, w.HDC)
compatible_dc = bind(g, "CreateCompatibleDC", w.HDC, w.HDC)
compatible_bmp = bind(g, "CreateCompatibleBitmap", w.HBITMAP, w.HDC, I, I)
select_object = bind(g, "SelectObject", w.HGDIOBJ, w.HDC, w.HGDIOBJ)
delete_object = bind(g, "DeleteObject", w.BOOL, w.HGDIOBJ)
delete_dc = bind(g, "DeleteDC", w.BOOL, w.HDC)
blit = bind(g, "BitBlt", w.BOOL, w.HDC, I, I, I, I, w.HDC, I, I, DWORD)
dibits = bind(g, "GetDIBits", I, w.HDC, w.HBITMAP, w.UINT, w.UINT, c.c_void_p, c.c_void_p, w.UINT)


def find_window(pid):
    found = []
    @Find
    def visit(handle, _):
        owner = DWORD()
        pid_for(handle, c.byref(owner))
        if owner.value == pid and visible(handle):
            found.append(handle)
        return True
    for _ in range(100):
        enum_windows(visit, 0)
        if found:
            return found[0]
        time.sleep(.1)
    raise RuntimeError("viewport demo did not create a visible window")


def png_chunk(kind, payload):
    content = kind + payload
    return struct.pack(">I", len(payload)) + content + struct.pack(">I", zlib.crc32(content))


def capture(handle, path):
    rect, origin = w.RECT(), w.POINT()
    assert client_rect(handle, c.byref(rect)) and client_to_screen(handle, c.byref(origin))
    width, height = rect.right, rect.bottom
    assert width > 0 and height > 0
    screen = get_dc(None)
    memory = compatible_dc(screen)
    bitmap = compatible_bmp(screen, width, height)
    try:
        prior = select_object(memory, bitmap)
        copied = blit(memory, 0, 0, width, height, screen, origin.x, origin.y, 0x40CC0020)
        select_object(memory, prior)
        assert copied
        pixels = c.create_string_buffer(width * height * 4)
        header = c.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32,
                                                    0, len(pixels), 0, 0, 0, 0))
        assert dibits(memory, bitmap, 0, height, pixels, header, 0) == height
    finally:
        delete_object(bitmap)
        delete_dc(memory)
        release_dc(None, screen)
    bgra = pixels.raw
    rows = bytearray()
    rgb = bytearray(width * height * 3)
    rgb[0::3], rgb[1::3], rgb[2::3] = bgra[2::4], bgra[1::4], bgra[0::4]
    for row in range(height):
        rows.extend(b"\0")
        rows.extend(rgb[row * width * 3:(row + 1) * width * 3])
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                     + png_chunk(b"IDAT", zlib.compress(rows, 7)) + png_chunk(b"IEND", b""))
    def pixel(x, y):
        if 0 <= x < width and 0 <= y < height:
            i = (y * width + x) * 3
            return tuple(rgb[i:i + 3])
        return None
    return dict(size=[width, height], dpi=get_dpi(handle), client_origin=[origin.x, origin.y],
                samples={name: pixel(x, y) for name, x, y in (
                    ("left_mid", 2, height // 2), ("top_mid", width // 2, 2),
                    ("world", width // 2, height // 2), ("overlay_white", 55, 18),
                    ("overlay_sprite", 20, 20), ("overlay_gold", 55, 28))})


def wait_phase(log, name):
    for _ in range(80):
        if f"sequence,{name}" in log.read_text(encoding="utf-8"):
            return
        time.sleep(.05)
    raise AssertionError(f"demo did not reach {name}")


def client_size(handle, width, height, x=72, y=72):
    outer, inner = w.RECT(), w.RECT()
    assert window_rect(handle, c.byref(outer)) and client_rect(handle, c.byref(inner))
    extra_x = outer.right - outer.left - inner.right
    extra_y = outer.bottom - outer.top - inner.bottom
    assert set_pos(handle, None, x, y, width + extra_x, height + extra_y, 0x14)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--half-pixel", action="store_true",
                        help="Capture the three half-pixel resize regressions only")
    args = parser.parse_args()
    out = args.out
    out.mkdir(parents=True, exist_ok=False)
    dpi_context(c.c_void_p(-4))
    observations = {}
    with (out / "demo.log").open("wb") as log:
        command = ["target/release/gamorama5000-sandbox.exe", "--viewport-demo"]
        if not args.half_pixel:
            command.append("--validation-sequence")
        app = subprocess.Popen(command,
                               stdout=log, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            # Keep other applications out of capture without touching their windows.
            assert set_pos(hwnd, c.c_void_p(-1), 0, 0, 0, 0, 0x13)
            def take(name):
                time.sleep(.3)
                observations[name] = capture(hwnd, out / f"{name}.png")
            windows = (("fit-656x603", (656, 603)), ("fit-328x301", (328, 301)),
                       ("fit-1312x1201", (1312, 1201))) if args.half_pixel else (
                           ("fit-wide", (1280, 720)), ("fit-four-three", (800, 600)),
                           ("fit-portrait", (601, 801)), ("fit-ultrawide", (1680, 720)),
                           ("fit-odd", (1281, 720)))
            for name, dims in windows:
                client_size(hwnd, *dims)
                take(name)
            if not args.half_pixel:
                for phase in ("fixed-height", "camera-motion", "legacy-policy"):
                    wait_phase(out / "demo.log", phase)
                    take(phase)
                wait_phase(out / "demo.log", "fit-restored")
                show(hwnd, 3)
                take("maximized")
                show(hwnd, 9)
                take("restored")
                show(hwnd, 6)
                time.sleep(.45)
                show(hwnd, 9)
                take("after-minimize")
                client_size(hwnd, 2, 2)
                take("tiny-os-clamped")
                client_size(hwnd, 1281, 720, x=2610, y=440)
                take("second-monitor")
            post(hwnd, 0x10, 0, 0)
            assert app.wait(timeout=10) == 0
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
    (out / "observations.json").write_text(json.dumps(observations, indent=2) + "\n", encoding="utf-8")
    print(f"Captured {len(observations)} client images.")


if __name__ == "__main__":
    main()
