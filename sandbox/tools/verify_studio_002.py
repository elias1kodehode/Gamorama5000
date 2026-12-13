"""Collect native evidence for the STUDIO-002 workflows in owned release windows."""
import argparse
import ctypes as c
import json
import os
from pathlib import Path
import shutil
import tempfile
import time
from hashlib import sha256
from zipfile import ZipFile

from capture_native_input import (
    ROOT, Input, InputData, Mouse, activate_demo, client_size, dpi_context, keyboard, native, owns_capture,
    picture, point, post, require, send_input, set_cursor, snapshot, tap, user, wait, window_from_point, windows_metrics,
)
from verify_studio_tools import click

OUT = ROOT / "evidence/studio-002"
TARGET = ROOT / "target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe"


def rounded(binary, out, baseline=False):
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="rounded-") as temp:
        if baseline:
            with ZipFile(ROOT / "evidence/studio-001/gamorama-studio-001-review.zip") as archive:
                for name in ("studio.gcss","dark.gcss","light.gcss"):
                    (Path(temp)/name).write_bytes(archive.read("sandbox/assets/studio/"+name))
        else:
            for path in (ROOT / "sandbox/assets/studio").glob("*.gcss"):
                shutil.copyfile(path, Path(temp) / path.name)
        sheet = Path(temp) / "studio.gcss"
        with sheet.open("a", encoding="utf-8") as file:
            file.write("\nbutton {border-radius:16px; border-width:2px; border-color:#89b4cf;}\n")
        os.environ["GAMORAMA_STUDIO_STYLES"] = temp
        with native(binary, out / "rounded.log", ["--studio", "--trace", "--watch"]) as (hwnd, proc, command):
            client_size(hwnd, 1110, 640, 24, 30)
            time.sleep(0.6)
            picture(hwnd, out / "rounded-16.png")
            mark = snapshot(out / "rounded.log")
            with sheet.open("a", encoding="utf-8") as file:
                file.write("\nbutton { font-size:20px; padding:5px 10px; }\n")
            require(out / "rounded.log", proc, "studio,reload,", start=mark)
            picture(hwnd, out / "rounded-20.png")
            assert post(hwnd, 0x10, 0, 0)
            assert proc.wait(timeout=6) == 0
    (out / "rounded.json").write_text(json.dumps({
        "binary_sha256": sha256(binary.read_bytes()).hexdigest(), "command": command
    }, indent=2) + "\n", encoding="utf-8")


def editor(binary, out):
    out.mkdir(parents=True, exist_ok=True)
    log = out / "editor.log"

    def mouse(flag):
        event = Input(0, InputData(mouse=Mouse(0, 0, 0, flag, 0, 0)))
        assert send_input(1, c.byref(event), c.sizeof(Input)) == 1

    def move(hwnd, x, y, check=True):
        p = point(hwnd, x, y)
        assert not check or window_from_point(p) == hwnd
        assert set_cursor(p.x, p.y)
        time.sleep(.1)

    def drag(hwnd, start, end, before_release=None):
        move(hwnd, *start)
        mouse(2)
        try:
            time.sleep(.10)
            assert owns_capture(hwnd)
            move(hwnd, *end, check=False)
            if before_release:
                before_release()
        finally:
            mouse(4)
        time.sleep(.12)

    def command_key(hwnd, key):
        keyboard(hwnd, [(0x11, 0, 0), (key, 0, 0), (key, 0, 2), (0x11, 0, 2)])
        time.sleep(.12)

    with native(binary, log, ["--studio", "--trace"]) as (hwnd, proc, command):
        client_size(hwnd, 1110, 640, 24, 30)
        time.sleep(.6)
        click(hwnd, 262, 94)
        drag(hwnd, (351, 327), (352, 267), lambda: picture(hwnd, out / "rotation-preview.png"))
        require(log, proc, "studio,commit-gesture,", "status=\"Rotation applied:", "applies=1", "history=1")
        picture(hwnd, out / "rotation-applied.png")
        click(hwnd, 262, 94)
        command_key(hwnd, 0x5a)
        require(log, proc, "studio,Undo,", "actual=-0.41888", "history=0")
        click(hwnd, 62, 94)
        require(log, proc, "studio,Play,")
        click(hwnd,414,94)
        require(log,proc,"studio,menu-open,")
        picture(hwnd,out/"tool-menu.png")
        keyboard(hwnd,[(0,0x48,9),(0,0x48,11)])
        tap(hwnd,0x0d)
        require(log,proc,"studio,menu-select,")
        drag(hwnd, (299, 304), (440, 424))
        require(log, proc, "studio,reject-gesture,", "actual=-0.41888", "history=0", "status=\"Edit rejected:")
        picture(hwnd, out / "translation-rejected.png")
        drag(hwnd, (299, 304), (325, 304), lambda: tap(hwnd, 0x1b))
        require(log, proc, "studio,cancel-gesture,", "history=0", "applies=1")
        picture(hwnd, out / "cancelled.png")
        mark=snapshot(log)
        move(hwnd,299,304)
        mouse(8)
        mouse(16)
        require(log,proc,"studio,menu-open,",start=mark)
        picture(hwnd,out/"context-menu.png")
        mark=snapshot(log)
        click(hwnd,1000,370)
        require(log,proc,"studio,menu-close,",start=mark)
        assert not any(line.startswith("studio,Angle,") for line in log.read_text(encoding="utf-8").splitlines()[mark:])
        move(hwnd,580,94)
        time.sleep(.65)
        picture(hwnd,out/"tooltip.png")
        mark = snapshot(log)
        click(hwnd, 299, 304)
        require(log, proc, "studio,unchanged-gesture,", "applies=1", "history=0", start=mark)
        mark=snapshot(log)
        drag(hwnd,(299,304),(760,312))
        require(log,proc,"studio,cancel-gesture,","history=0",start=mark)
        mark=snapshot(log)
        drag(hwnd,(299,304),(1130,312))
        require(log,proc,"studio,cancel-gesture,","history=0",start=mark)
        mark=snapshot(log)
        def minimize():
            user.ShowWindow(hwnd,6)
            require(log,proc,"studio,cancel-gesture,","history=0",start=mark)
        try:
            drag(hwnd,(299,304),(325,304),minimize)
        finally:
            user.ShowWindow(hwnd,9)
            activate_demo(hwnd)
        drag(hwnd, (299, 304), (321, 304))
        require(log, proc, "studio,commit-gesture,", "applies=2", "history=1", "Position applied")
        command_key(hwnd, 0x5a)
        require(log, proc, "studio,Undo,", "undos=2", "history=0")
        command_key(hwnd, 0x59)
        require(log, proc, "studio,Redo,", "applies=2", "history=1")
        tap(hwnd,0x33)
        drag(hwnd,(342,313),(371,326))
        require(log,proc,"studio,commit-gesture,","applies=3","history=2","Resize applied")
        picture(hwnd,out/"resize-applied.png")
        assert post(hwnd, 0x10, 0, 0)
        require(log, proc, "studio,close,", "modal=true")
        click(hwnd, 623, 365)
        assert proc.wait(timeout=6) == 0
    lines = log.read_text(encoding="utf-8").splitlines()
    releases = [i for i, line in enumerate(lines) if line.startswith("studio,commit-gesture,")]
    assert len(releases) == 3
    ticks = [int(next(line for line in lines[i:] if line.startswith("studio,schedule,")).split("ticks=")[1].split(",")[0]) for i in releases]
    assert ticks[0] >= 2 and ticks[1:] == [0, 0], ticks
    (out / "verified.json").write_text(json.dumps({
        "command":command, "sha256":sha256(binary.read_bytes()).hexdigest(), "commit_ticks":ticks,
        "commits":len(releases), "graceful_exit":True,
    }, indent=2) + "\n", encoding="utf-8")


def components(binary, out):
    out.mkdir(parents=True, exist_ok=True)
    log = out / "components.log"
    with native(binary, log, ["--ui-lab", "--trace", "--watch"]) as (hwnd, proc, command):
        time.sleep(.6)
        picture(hwnd,out/"controls.png")
        click(hwnd,1009,45)
        keyboard(hwnd,[(0,0x4d,9),(0,0x4d,11)])
        require(log,proc,"focus=styles-tab")
        click(hwnd,187,304)
        require(log,proc,"focus=inspection-row")
        picture(hwnd,out/"measured-layout.png")
        click(hwnd,1085,45)
        keyboard(hwnd,[(0,0x4b,9),(0,0x4b,11)])
        require(log,proc,"focus=controls-tab")
        def cursor(x,y):
            p=point(hwnd,x,y)
            assert window_from_point(p)==hwnd and set_cursor(p.x,p.y)
            time.sleep(.12)
        def button(flag):
            event=Input(0,InputData(mouse=Mouse(0,0,0,flag,0,0)))
            assert send_input(1,c.byref(event),c.sizeof(Input))==1
        cursor(1133,142)
        button(2)
        try:
            time.sleep(.12)
            assert owns_capture(hwnd)
            cursor(1133,360)
        finally:
            button(4)
        def scrollbar_offsets(lines):
            return [float(line.split("scroll=")[1].split(",")[0]) for line in lines
                    if line.startswith("lab,input,") and "focus=object-scrollbar" in line]
        final_scroll = wait(log,lambda lines:max(scrollbar_offsets(lines),default=0)>100000,proc)
        offsets=scrollbar_offsets(final_scroll)
        picture(hwnd,out/"scrollbar.png")
        client_size(hwnd,850,574,24,30)
        time.sleep(.25)
        picture(hwnd,out/"resized.png")
        client_size(hwnd,650,480,24,30)
        time.sleep(.22)
        picture(hwnd,out/"compact.png")
        assert post(hwnd,0x10,0,0)
        assert proc.wait(timeout=6)==0
    (out/"verified.json").write_text(json.dumps({"command":command,"sha256":sha256(binary.read_bytes()).hexdigest(),
        "max_scroll":max(offsets),"exit":0},indent=2)+"\n",encoding="utf-8")


def soak(binary,out):
    """Use live process counters after repeated popup cycles and hot reload."""
    out.mkdir(parents=True,exist_ok=True)
    log=out/"soak.log"
    samples=[]
    with tempfile.TemporaryDirectory(dir=ROOT/"target",prefix="studio-soak-") as path:
        for stylesheet in (ROOT/"sandbox/assets/studio").glob("*.gcss"):
            shutil.copyfile(stylesheet,Path(path)/stylesheet.name)
        os.environ["GAMORAMA_STUDIO_STYLES"]=path
        style=Path(path)/"studio.gcss"
        original=style.read_bytes()
        with native(binary,log,["--studio","--trace","--watch"]) as (hwnd,proc,command):
            client_size(hwnd,1110,640,24,30)
            time.sleep(.75)
            click(hwnd,62,94)
            require(log,proc,"studio,Play,")
            # Let the initial fonts, window and prediction settle before sampling.
            for n in range(6):
                click(hwnd,396,94)
                tap(hwnd,0x1b)
            samples.append(dict(cycles=0,**windows_metrics(proc,live=True)))
            for group in range(1,6):
                for n in range(8):
                    click(hwnd,396,94)
                    tap(hwnd,0x1b)
                mark=snapshot(log)
                style.write_bytes(original+b"\nbutton { border-radius:"+str(4+group).encode()+b"px; }\n")
                require(log,proc,"studio,reload,",start=mark)
                samples.append(dict(cycles=group*8,**windows_metrics(proc,live=True)))
            # A real drag with a GCSS change published before pointer release.
            position=point(hwnd,351,327)
            assert set_cursor(position.x,position.y)
            time.sleep(.15)
            def button(flag):
                event=Input(0,InputData(mouse=Mouse(0,0,0,flag,0,0)))
                assert send_input(1,c.byref(event),c.sizeof(Input))==1
            button(2)
            try:
                time.sleep(.15)
                assert owns_capture(hwnd)
                position=point(hwnd,352,267)
                assert set_cursor(position.x,position.y)
                time.sleep(.15)
                mark=snapshot(log)
                style.write_bytes(original)
                require(log,proc,"studio,cancel-gesture,","history=0",start=mark)
                require(log,proc,"studio,reload,","history=0",start=mark)
            finally:
                button(4)
            time.sleep(.16)
            assert post(hwnd,0x10,0,0) and proc.wait(timeout=6)==0
        lines=log.read_text(encoding="utf-8").splitlines()
        assert sum(line.startswith("studio,menu-open,") for line in lines)==46
        assert sum(line.startswith("studio,menu-close,") for line in lines)==46
        assert not any(line.startswith("studio,commit-gesture,") for line in lines)
    (out/"samples.json").write_text(json.dumps({
        "command":command,"sha256":sha256(binary.read_bytes()).hexdigest(),"samples":samples,
        "popup_cycles":46,"valid_stylesheet_changes":6,"gesture_cancelled_by_reload":True,
        "graceful_exit":True
    },indent=2)+"\n",encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=TARGET)
    parser.add_argument("--out", type=Path, required=True)
    phase=parser.add_mutually_exclusive_group()
    phase.add_argument("--editor",action="store_true")
    phase.add_argument("--components",action="store_true")
    phase.add_argument("--baseline",action="store_true")
    phase.add_argument("--soak",action="store_true")
    args = parser.parse_args()
    dpi_context(c.c_void_p(-4))
    if args.editor or args.components or args.soak:
        verify = editor if args.editor else components if args.components else soak
        verify(args.binary.resolve(),args.out.resolve())
    else:
        rounded(args.binary.resolve(),args.out.resolve(),args.baseline)
