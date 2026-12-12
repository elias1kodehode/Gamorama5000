"""Run the Win32 clipboard fixture in a fresh, private window station."""

import argparse
import ctypes as c
from ctypes import wintypes as w
from hashlib import file_digest
import json
import msvcrt
import os
from pathlib import Path
import subprocess
from uuid import uuid4

ROOT = Path(__file__).resolve().parents[2]
TARGET = ROOT/"target/physics-rotational-ccd/candidate-build"
OUT = ROOT/"evidence/native-input-lifecycle/native"


class Startup(c.Structure):
    _fields_ = [
        ("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR), ("title", w.LPWSTR),
        *((name, w.DWORD) for name in ("x", "y", "width", "height", "x_chars", "y_chars",
                                       "fill", "flags")),
        ("show", w.WORD), ("reserved_bytes", w.WORD), ("data", c.c_void_p),
        ("stdin", w.HANDLE), ("stdout", w.HANDLE), ("stderr", w.HANDLE),
    ]


class Process(c.Structure):
    _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]


def bind(dll, name, result, *args):
    function = getattr(dll, name)
    function.restype, function.argtypes = result, args
    return function


def test_binary(out):
    command = ["cargo", "test", "--locked", "--offline", "-p", "gamorama5000-engine",
               "--lib", "--all-features", "--release", "--target-dir", str(TARGET),
               "--no-run", "--message-format=json"]
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    (out/"private-clipboard-build.log").write_bytes(result.stderr)
    result.check_returncode()
    artifacts = [json.loads(line) for line in result.stdout.splitlines()]
    candidates = [Path(a["executable"]) for a in artifacts if a["reason"] == "compiler-artifact"
                  and a.get("executable") and a["target"]["name"] == "gamorama5000_engine"]
    [test] = candidates
    return test


def run_in_private_station(command, path):
    user = c.WinDLL("user32", use_last_error=True)
    kernel = c.WinDLL("kernel32", use_last_error=True)
    get_station = bind(user, "GetProcessWindowStation", w.HANDLE)
    set_station = bind(user, "SetProcessWindowStation", w.BOOL, w.HANDLE)
    create_station = bind(user, "CreateWindowStationW", w.HANDLE, w.LPCWSTR, w.DWORD,
                          w.DWORD, c.c_void_p)
    close_station = bind(user, "CloseWindowStation", w.BOOL, w.HANDLE)
    create_desktop = bind(user, "CreateDesktopW", w.HANDLE, w.LPCWSTR, w.LPCWSTR, c.c_void_p,
                           w.DWORD, w.DWORD, c.c_void_p)
    close_desktop = bind(user, "CloseDesktop", w.BOOL, w.HANDLE)
    launch = bind(kernel, "CreateProcessW", w.BOOL, w.LPCWSTR, w.LPWSTR,
                  c.c_void_p, c.c_void_p, w.BOOL, w.DWORD, c.c_void_p, w.LPCWSTR,
                  c.POINTER(Startup), c.POINTER(Process))
    wait = bind(kernel, "WaitForSingleObject", w.DWORD, w.HANDLE, w.DWORD)
    terminate = bind(kernel, "TerminateProcess", w.BOOL, w.HANDLE, w.UINT)
    close = bind(kernel, "CloseHandle", w.BOOL, w.HANDLE)
    exit_code = bind(kernel, "GetExitCodeProcess", w.BOOL, w.HANDLE, c.POINTER(w.DWORD))

    name = "GamoramaClipboard_" + uuid4().hex
    original = get_station()
    if not original:
        raise c.WinError(c.get_last_error())
    private = create_station(name, 0, 0x037f, None)
    if not private:
        raise c.WinError(c.get_last_error())
    desktop = None
    process = Process()
    try:
        if not set_station(private):
            raise c.WinError(c.get_last_error())
        desktop = create_desktop("Default", None, None, 0, 0x01ff, None)
        if not desktop:
            raise c.WinError(c.get_last_error())
        with path.open("wb") as log, open(os.devnull, "rb") as null:
            for stream in (null, log):
                os.set_handle_inheritable(msvcrt.get_osfhandle(stream.fileno()), True)
            output = msvcrt.get_osfhandle(log.fileno())
            startup = Startup(cb=c.sizeof(Startup), desktop=name + "\\Default", flags=0x100,
                              stdin=msvcrt.get_osfhandle(null.fileno()), stdout=output, stderr=output)
            line = c.create_unicode_buffer(subprocess.list2cmdline(list(map(str, command))))
            if not launch(str(command[0]), line, None, None, True, 0x08000000, None, str(ROOT),
                          c.byref(startup), c.byref(process)):
                raise c.WinError(c.get_last_error())
            if wait(process.process, 30_000) != 0:
                terminate(process.process, 1)
                wait(process.process, 5000)
                raise RuntimeError("Private-station clipboard verifier did not exit within 30 seconds")
            result = w.DWORD()
            if not exit_code(process.process, c.byref(result)):
                raise c.WinError(c.get_last_error())
            return name, result.value
    finally:
        if process.thread:
            close(process.thread)
        if process.process:
            close(process.process)
        if desktop:
            close_desktop(desktop)
        if not set_station(original):
            raise c.WinError(c.get_last_error())
        close_station(private)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=OUT)
    parser.add_argument("--interactive", choices=("empty", "replace"),
                        help="use only with the owner's explicit approval or a confirmed empty clipboard")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    binary = test_binary(args.out)
    label = "interactive-clipboard" if args.interactive else "private-clipboard"
    log = args.out/f"{label}.log"
    if args.interactive:
        command = [binary, "guarded_interactive_clipboard_round_trips", "--ignored", "--nocapture"]
        env = dict(os.environ, GAMORAMA_CLIPBOARD_FIXTURE_MODE=args.interactive)
        with log.open("wb") as report:
            code = subprocess.run(command, cwd=ROOT, env=env, stdout=report,
                                  stderr=subprocess.STDOUT, timeout=30).returncode
        station = None
    else:
        command = [binary, "private_station_clipboard_round_trips", "--ignored", "--nocapture"]
        station, code = run_in_private_station(command, log)
    trace = log.read_text(encoding="utf-8", errors="replace")
    print(trace, end="")
    assert code == 0
    assert args.interactive or f"clipboard-window-station,{station}" in trace
    assert ("clipboard-native,unicode=true,empty=true,invalid=true,unsupported=true,busy=true,"
            "writer_destroyed=true,fixture_cleared=true,generation_guard=true") in trace
    data = dict(command=list(map(str, command)), window_station=station, exit=code, private=station is not None,
                interactive_guard=args.interactive)
    with binary.open("rb") as stream:
        data["binary_sha256"] = file_digest(stream, "sha256").hexdigest()
    (args.out/f"{label}.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
