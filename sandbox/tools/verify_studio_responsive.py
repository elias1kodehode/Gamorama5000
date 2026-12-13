"""Exercise Studio's adaptive workspace and native window lifecycle on Windows."""

import argparse
from ast import literal_eval
from contextlib import contextmanager
import ctypes as c
from ctypes import wintypes as win
from hashlib import sha256
import json
from math import cos, sin
from pathlib import Path
import subprocess
import time

from capture_native_input import (
    ROOT, Input, InputData, Mouse, keyboard, owns_capture, picture, point,
    require, send_input, set_cursor, snapshot, unicode_text, wait, wheel, window_from_point,
)
from capture import bind, client_rect, client_size, dpi_context, find_window, post, set_pos, show, u, window_rect, get_dpi
from native import foreground
from verify_studio_tools import click

BINARY = ROOT / "target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe"
OUT = ROOT / "evidence/studio-002/responsive/native"
IS_MAXIMIZED = bind(u, "IsZoomed", win.BOOL, win.HWND)
IS_MINIMIZED = bind(u, "IsIconic", win.BOOL, win.HWND)
SET_FOREGROUND = bind(u, "SetForegroundWindow", win.BOOL, win.HWND)
MONITOR_FROM_WINDOW = bind(u, "MonitorFromWindow", win.HANDLE, win.HWND, win.DWORD)


class MonitorInfo(c.Structure):
    _fields_ = [("size", win.DWORD), ("monitor", win.RECT), ("work", win.RECT), ("flags", win.DWORD)]


GET_MONITOR_INFO = bind(u, "GetMonitorInfoW", win.BOOL, win.HANDLE, c.POINTER(MonitorInfo))
MonitorCallback = c.WINFUNCTYPE(win.BOOL, win.HANDLE, win.HDC, c.POINTER(win.RECT), win.LPARAM)
ENUM_MONITORS = bind(u, "EnumDisplayMonitors", win.BOOL, win.HDC, c.POINTER(win.RECT), MonitorCallback, win.LPARAM)


def display_rectangles():
    results = []
    @MonitorCallback
    def visit(_, __, bounds, ___):
        area = bounds.contents
        results.append([area.left, area.top, area.right, area.bottom])
        return True
    assert ENUM_MONITORS(None,None,visit,0)
    return results


def monitor_rect(hwnd):
    info = MonitorInfo()
    info.size = c.sizeof(info)
    assert GET_MONITOR_INFO(MONITOR_FROM_WINDOW(hwnd, 2), c.byref(info))
    return [info.monitor.left, info.monitor.top, info.monitor.right, info.monitor.bottom]


def physical_client(hwnd):
    bounds = win.RECT()
    assert client_rect(hwnd, c.byref(bounds))
    return [bounds.right, bounds.bottom]


def parse(lines):
    layout = None
    observations = []
    for line in lines:
        if line.startswith("studio-layout,"):
            physical, dpi, size, scale, viewport, camera, zoom, tick, history, marble = literal_eval(
                line.removeprefix("studio-layout,"))
            layout = dict(physical=physical, dpi=dpi, size=size, scale=scale, viewport=viewport,
                          camera=camera, zoom=zoom, tick=tick, history=history, marble=marble, controls={})
        elif layout is not None and line.startswith("studio-control,"):
            _, control, bounds = line.split(",", 2)
            layout["controls"][control] = literal_eval(bounds)
        elif layout is not None and line.startswith("studio-inspector,"):
            layout["inspector"], layout["scroll"], layout["limit"] = literal_eval(
                line.removeprefix("studio-inspector,"))
            observations.append(layout)
            layout = None
    return observations


def await_layout(log, proc, condition=lambda row: True, start=0):
    def last(lines):
        records = parse(lines)
        return bool(records and condition(records[-1]))
    return parse(wait(log, last, proc, start=start))[-1]


def inside(hwnd, client_point):
    p = point(hwnd, *client_point)
    return window_from_point(p) == hwnd


def capture_if_visible(hwnd, path):
    width, height = physical_client(hwnd)
    points = ((4, 4), (width - 4, 4), (4, height - 4),
              (width - 4, height - 4), (width // 2, height // 2))
    origin=point(hwnd,0,0)
    # WindowFromPoint can return the HWND even outside display coverage.
    # A full screenshot needs the entire client within a single active display.
    covered=any(left<=origin.x and top<=origin.y and origin.x+width<=right
                and origin.y+height<=bottom for left,top,right,bottom in display_rectangles())
    if not covered or not all(inside(hwnd, p) for p in points):
        return None
    time.sleep(.2)
    return picture(hwnd, path)


def physical(layout, workspace_point):
    return tuple(round(value * layout["dpi"] * layout["scale"]) for value in workspace_point)


def button(layout, control):
    _, (x, y, width, height) = layout["controls"][control]
    assert width > 0 and height > 0, (control, layout)
    return physical(layout, (x + width / 2, y + height / 2))


def project(layout, world):
    x, y, width, height = layout["viewport"]
    magnification = layout["zoom"] / layout["scale"]
    return physical(layout, (
        x + width / 2 + (world[0] - layout["camera"][0]) * magnification,
        y + height / 2 - (world[1] - layout["camera"][1]) * magnification,
    ))


def action_camera(log, action):
    line = [line for line in log.read_text(encoding="utf-8").splitlines()
            if line.startswith(f"studio,{action},")][-1]
    center = literal_eval(line.split("camera=")[1].split(",committed_at=")[0])
    zoom = float(line.split("zoom=")[1].split(",")[0])
    return center, zoom


def drag(hwnd, start, end, before_release=None):
    p, q = point(hwnd, *start), point(hwnd, *end)
    assert window_from_point(p) == hwnd and set_cursor(p.x, p.y)
    time.sleep(.1)
    def pkt(flag):
        message = Input(0, InputData(mouse=Mouse(0, 0, 0, flag, 0, 0)))
        assert send_input(1, c.byref(message), c.sizeof(Input)) == 1
    pkt(2)
    try:
        deadline=time.monotonic()+3.
        while not owns_capture(hwnd):
            assert time.monotonic()<deadline,"native window did not acquire capture"
            time.sleep(.02)
        assert set_cursor(q.x, q.y)
        time.sleep(.16)
        if before_release is not None:
            before_release()
    finally:
        pkt(4)
    time.sleep(.18)


@contextmanager
def studio(binary, log, flags=()):
    command = [str(binary), "--studio", "--trace", *flags]
    with log.open("wb") as stream:
        proc = subprocess.Popen(command, cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(proc.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 0, 0, 0, 0, 0x13)
            SET_FOREGROUND(hwnd)
            assert foreground() == hwnd
            yield hwnd, proc, command
        finally:
            if proc.poll() is None:
                post(hwnd, 0x10, 0, 0)
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    proc.terminate()
                    proc.wait(timeout=5)


def native_resize(hwnd, proc, log, requested, left, top):
    mark = snapshot(log)
    if physical_client(hwnd) == list(requested):
        return await_layout(log, proc, lambda state: state["physical"] == list(requested))
    outer = win.RECT()
    assert window_rect(hwnd,c.byref(outer))
    origin = point(hwnd,0,0)
    client_size(hwnd,*requested,left-(origin.x-outer.left),top-(origin.y-outer.top))
    actual = physical_client(hwnd)
    row=await_layout(log, proc, lambda state: state["physical"] == actual, start=mark)
    require(log,proc,"studio-presented,"+str(actual)+",",start=mark)
    return row


def checks(binary, out):
    out.mkdir(parents=True, exist_ok=True)
    log = out / "window.log"
    screenshots = {}
    sizes = []
    display_transfers = []
    with studio(binary, log) as (hwnd, proc, command):
        launch = await_layout(log, proc)
        assert IS_MAXIMIZED(hwnd), launch
        left, top, right, bottom = monitor_rect(hwnd)
        capture = capture_if_visible(hwnd, out / "startup-maximized.png")
        if capture:
            screenshots["startup-maximized"] = capture

        mark = snapshot(log)
        show(hwnd, 9)
        assert not IS_MAXIMIZED(hwnd)
        base = await_layout(log, proc, lambda row: row["physical"] == physical_client(hwnd), start=mark)
        initial_restore = win.RECT()
        assert window_rect(hwnd,c.byref(initial_restore))
        monitor=MonitorInfo()
        monitor.size=c.sizeof(monitor)
        assert GET_MONITOR_INFO(MONITOR_FROM_WINDOW(hwnd,2),c.byref(monitor))
        title_middle=(initial_restore.left+initial_restore.right)//2
        assert monitor.work.left<=title_middle<monitor.work.right
        assert monitor.work.top-8<=initial_restore.top<monitor.work.bottom
        # Pause before resize checks so the unchanged tick and marble pose are observable.
        click(hwnd, *button(base, "Play"))
        require(log, proc, "studio,Play,")
        peg = [-1.45, .9]
        anchor = project(base, peg)
        wheel(hwnd, *anchor, 120)
        require(log, proc, "studio,zoom,")
        center, zoom = action_camera(log, "zoom")
        assert zoom > base["zoom"]
        after_zoom = dict(base, camera=center, zoom=zoom)
        assert max(abs(a-b) for a,b in zip(project(after_zoom, peg),anchor)) <= 1

        candidates = [(800, 600), (1280, 720), (1920, 1080), (2560, 1440), (3840, 2160),
                      (1600, 470), (640, 900)]
        baseline = None
        for requested in candidates:
            label = f"{requested[0]}x{requested[1]}"
            previous = physical_client(hwnd)
            row = native_resize(hwnd, proc, log, requested, left, top)
            assert row["camera"] == center and abs(row["zoom"]-zoom) < .01
            if baseline is None:
                baseline = row
            assert [row["tick"], row["marble"], row["history"]] == [
                baseline["tick"], baseline["marble"], baseline["history"]]
            assert row["controls"]["Play"][0][3] == base["controls"]["Play"][0][3]
            assert row["viewport"][2] > 0 and row["viewport"][3] > 0
            screenshot = capture_if_visible(hwnd, out/f"{label}.png")
            if screenshot:
                screenshots[label] = screenshot
            sizes.append(dict(requested=requested, actual=row["physical"], viewport=row["viewport"],
                              exact_size=row["physical"] == list(requested), captured=bool(screenshot), presented=True,
                              changed_from_previous=row["physical"] != previous))

        small = native_resize(hwnd, proc, log, (800, 600), left, top)
        at = button(small, "Splitter")
        mark = snapshot(log)
        drag(hwnd, at, (at[0]-100, at[1]))
        split = await_layout(log, proc, lambda row: row["viewport"][2] < small["viewport"][2], start=mark)
        assert split["inspector"][2] > small["inspector"][2]
        assert split["camera"] == center and split["zoom"] == small["zoom"]
        ix, iy, iw, ih = split["inspector"]
        mark = snapshot(log)
        wheel(hwnd,*physical(split,(ix+iw/2,iy+ih/2)),-1200)
        scrolled = await_layout(log, proc, lambda row: row["scroll"][1] > 0, start=mark)
        assert scrolled["controls"]["Surface"][1][3] > 0
        shot = capture_if_visible(hwnd,out/"inspector-scrolled.png")
        if shot:
            screenshots["inspector-scrolled"] = shot

        mark = snapshot(log)
        click(hwnd, *button(scrolled, "Panel"))
        hidden = await_layout(log, proc, lambda row: row["viewport"][2] > scrolled["viewport"][2], start=mark)
        assert hidden["camera"] == center and hidden["tick"] == baseline["tick"]
        shot = capture_if_visible(hwnd,out/"inspector-hidden.png")
        if shot:
            screenshots["inspector-hidden"] = shot

        mark = snapshot(log)
        show(hwnd, 3)
        assert IS_MAXIMIZED(hwnd)
        enlarged = await_layout(log, proc, lambda row: row["physical"] == physical_client(hwnd), start=mark)
        assert enlarged["camera"] == center and enlarged["marble"] == baseline["marble"]
        show(hwnd, 6)
        assert IS_MINIMIZED(hwnd)
        time.sleep(.15)
        show(hwnd, 9)
        assert not IS_MINIMIZED(hwnd)
        if IS_MAXIMIZED(hwnd):
            show(hwnd, 9)
        resumed = native_resize(hwnd, proc, log, (1280, 720), left, top)
        assert resumed["camera"] == center and resumed["marble"] == baseline["marble"]

        for target in display_rectangles():
            if target == [left,top,right,bottom] or target[2]-target[0]<800 or target[3]-target[1]<600:
                continue
            # Move and resize a single HWND. Windows applies the target monitor DPI.
            client_size(hwnd,800,600,target[0]+14,target[1]+32)
            time.sleep(.3)
            transferred=await_layout(log,proc,lambda row: row["physical"]==physical_client(hwnd))
            dpi=get_dpi(hwnd)/96.
            assert transferred["dpi"]==dpi and transferred["camera"]==center
            assert transferred["marble"]==baseline["marble"] and transferred["tick"]==baseline["tick"]
            captured=capture_if_visible(hwnd,out/f"display-{len(display_transfers)+2}.png")
            if captured:
                screenshots[f"display-{len(display_transfers)+2}"]=captured
            display_transfers.append(dict(target=target,dpi=dpi,metrics=transferred["physical"]))
            resumed=native_resize(hwnd,proc,log,(1280,720),left,top)

        mark = snapshot(log)
        click(hwnd, *project(resumed, peg))
        require(log, proc, "studio,pick,selected=0",start=mark)
        require(log, proc, "studio,unchanged-gesture,", "history=0",start=mark)
        # Same projection feeds the final authoritative rotation after several real window sizes.
        angle = -.418879
        start = project(resumed, (peg[0]+.78*cos(angle),peg[1]+.78*sin(angle)))
        end = project(resumed, (peg[0]+.78*cos(angle+.48),peg[1]+.78*sin(angle+.48)))
        drag(hwnd,start,end)
        require(log,proc,"studio,commit-gesture,","applies=1","history=1")
        keyboard(hwnd,[(0x11,0,0),(0x5a,0,0),(0x5a,0,2),(0x11,0,2)])
        require(log,proc,"studio,Undo,","actual=-0.41888","history=0")
        mark=snapshot(log)
        def resize_during_capture():
            changed=native_resize(hwnd,proc,log,(970,640),left,top)
            assert changed["history"]==0
            require(log,proc,"studio,cancel-gesture,","history=0",start=mark)
        drag(hwnd,start,end,resize_during_capture)
        assert not any(line.startswith("studio,commit-gesture,")
                       for line in log.read_text(encoding="utf-8").splitlines()[mark:])

        restored=native_resize(hwnd,proc,log,(1280,720),left,top)
        mark=snapshot(log)
        click(hwnd,*button(restored,"Panel"))
        panel=await_layout(log,proc,lambda row:row["controls"]["Name"][1][3]>0,start=mark)
        x,y,width,height=panel["controls"]["Name"][1]
        click(hwnd,*physical(panel,(x+width-12,y+height/2)))
        unicode_text(hwnd," Oslo")
        require(log,proc,"studio,name,","Upper ramp Oslo")
        native_resize(hwnd,proc,log,(1130,690),left,top)
        mark=snapshot(log)
        assert post(hwnd,0x10,0,0) and post(hwnd,0x10,0,0)
        require(log,proc,"studio,close,","Upper ramp Oslo","modal=true",start=mark)
        modal=await_layout(log,proc,lambda row:row["controls"]["Keep"][1][3]>0,start=mark)
        shot=capture_if_visible(hwnd,out/"close-after-resize.png")
        if shot:
            screenshots["close-after-resize"]=shot
        click(hwnd,*button(modal,"Keep"))
        require(log,proc,"studio,Keep,","Upper ramp Oslo","modal=false")
        mark=snapshot(log)
        assert post(hwnd,0x10,0,0)
        modal=await_layout(log,proc,lambda row:row["controls"]["Leave"][1][3]>0,start=mark)
        click(hwnd,*button(modal,"Leave"))
        assert proc.wait(timeout=6)==0

    log = out / "scaled.log"
    with studio(binary, log, ("--windowed", "--ui-scale=1.25")) as (hwnd, proc, scaled_command):
        scaled = await_layout(log, proc)
        assert not IS_MAXIMIZED(hwnd) and scaled["scale"] == 1.25
        assert scaled["zoom"] == launch["zoom"] == 67.
        assert scaled["controls"]["Play"][0][3] == launch["controls"]["Play"][0][3]
        assert 1.25*scaled["controls"]["Play"][0][3] == 45.
        scaled = native_resize(hwnd, proc, log, (640, 650), left, top)
        assert scaled["controls"]["Splitter"][1][3] == 0.
        mark = snapshot(log)
        click(hwnd, *button(scaled,"Panel"))
        drawer = await_layout(log, proc, lambda row: row["inspector"][2] > 0. and
                              row["controls"]["Theme"][1][3] > 0., start=mark)
        assert scaled["viewport"] == drawer["viewport"]
        shot = capture_if_visible(hwnd, out/"compact-ui-scale-125.png")
        if shot:
            screenshots["compact-ui-scale-125"] = shot
        assert post(hwnd,0x10,0,0) and proc.wait(timeout=6)==0
    return dict(binary_sha256=sha256(binary.read_bytes()).hexdigest(), commands=[command,scaled_command],
                screenshots=screenshots, sizes=sizes, maximize_restore_minimize=True,
                initial_native_dpi=launch["dpi"], scaled_native_dpi=scaled["dpi"], monitor=[left,top,right,bottom],
                initial_restore_bounds=[initial_restore.left,initial_restore.top,initial_restore.right,initial_restore.bottom],
                resized_while_paused=dict(tick=baseline["tick"], marble=baseline["marble"]),
                camera_center=center, zoom=zoom, inspector_scroll=scrolled["scroll"], undo=True,
                display_transfers=display_transfers, displays=display_rectangles(),
                resize_cancelled_gesture=True, preserved_draft_and_close_confirmation=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=BINARY)
    parser.add_argument("--out", type=Path, default=OUT)
    args = parser.parse_args()
    dpi_context(c.c_void_p(-4))
    data = checks(args.binary.resolve(),args.out.resolve())
    (args.out/"verification.json").write_text(json.dumps(data,indent=2)+"\n",encoding="utf-8")
