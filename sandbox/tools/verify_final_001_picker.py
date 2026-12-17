"""Exercise Save As on a disposable, owned Studio window on Windows."""
import ast
import ctypes as c
from ctypes import wintypes as w
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory
import time

from capture_native_input import (
    ROOT, cursor, dpi_context, foreground, keyboard, native, require,
    set_cursor, snapshot, tap, unicode_text, user, window_thread,
)
from verify_studio_tools import click


def wait_for_window(proc, predicate):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline and proc.poll() is None:
        window = foreground()
        if window and predicate(window):
            return window
        time.sleep(0.05)
    raise RuntimeError("Expected the owned picker or Studio to receive focus")


def verify(binary, output):
    output.mkdir(parents=True)
    log = output / "native-picker.log"
    owner = user.GetWindow
    owner.argtypes = [w.HWND, w.UINT]
    owner.restype = w.HWND
    dpi_context(c.c_void_p(-4))
    original_cursor = w.POINT()
    assert cursor(c.byref(original_cursor))
    binary_hash = sha256(binary.read_bytes()).hexdigest()
    try:
        with TemporaryDirectory(dir=ROOT / "target", prefix="final-001-picker-") as folder:
            scratch = Path(folder)
            os.environ["GAMORAMA_STUDIO_PREFS"] = str(scratch / "studio.prefs")
            with native(binary, log, ["--studio", "--windowed", "--trace"]) as (hwnd, proc, _):
                def button(control):
                    require(log, proc, f"studio-control,{control},")
                    matches = re.findall(r"^studio-control," + re.escape(control) + r",(.+)$",
                                         log.read_text(encoding="utf8"), re.M)
                    x, y, width, height = ast.literal_eval(matches[-1])[0]
                    assert foreground() == hwnd
                    click(hwnd, round(x + width / 2), round(y + height / 2))

                def pick(path):
                    button("SaveAs")
                    button("Browse(Native)")
                    dialog = wait_for_window(proc, lambda win: win != hwnd and owner(win, 4) == hwnd)
                    pid = w.DWORD()
                    window_thread(dialog, c.byref(pid))
                    assert pid.value == proc.pid
                    if path is None:
                        tap(dialog, 27)
                    else:
                        keyboard(dialog, [(17, 0, 0), (65, 0, 0), (65, 0, 2), (17, 0, 2)])
                        unicode_text(dialog, str(path))
                        tap(dialog, 13)
                    wait_for_window(proc, lambda win: win == hwnd)

                existing = scratch / "existing.scene"
                new = scratch / "new.scene"
                sentinel = b"Competing writer contents"
                existing.write_bytes(sentinel)
                mark = snapshot(log)
                pick(None)
                require(log, proc, "studio,dialog-cancel,", start=mark)
                tap(hwnd, 27)
                assert not new.exists()
                mark = snapshot(log)
                pick(new)
                require(log, proc, "studio,saved,", start=mark)
                expected = new.read_bytes()
                marker = snapshot(log)
                pick(existing)
                require(log, proc, "studio,overwrite-confirmation,", start=marker)
                assert existing.read_bytes() == sentinel
                tap(hwnd, 27)  # Cancel the Studio confirmation.
                require(log, proc, "studio,Keep,", "modal=false", start=marker)
                assert sum(line.startswith("studio,overwrite-confirmation,")
                           for line in log.read_text(encoding="utf8").splitlines()[marker:]) == 1
                assert existing.read_bytes() == sentinel
                marker = snapshot(log)
                pick(existing)
                require(log, proc, "studio,overwrite-confirmation,", start=marker)
                assert existing.read_bytes() == sentinel
                focus_marker = snapshot(log)
                tap(hwnd, 9)  # Move from Cancel to Replace.
                require(log, proc, "studio-route,", "focus=Confirm", start=focus_marker)
                tap(hwnd, 13)
                require(log, proc, "studio,saved,", start=marker)
                assert sum(line.startswith("studio,overwrite-confirmation,")
                           for line in log.read_text(encoding="utf8").splitlines()[marker:]) == 1
                assert existing.read_bytes() == expected
        (output / "native-picker.json").write_text(json.dumps({
            "binary_sha256": binary_hash,
            "native_cancel_preserved_scene": True,
            "native_new_path_published": True,
            "existing_path_cancel_preserved_bytes": True,
            "existing_path_replaced_after_one_studio_confirmation": True,
        }, indent=2), encoding="utf8")
    finally:
        set_cursor(original_cursor.x, original_cursor.y)


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve())
