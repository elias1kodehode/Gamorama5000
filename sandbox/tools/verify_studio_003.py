"""Windows release evidence. Only inject into the owned foreground Studio client."""
import ast
import ctypes as c
import hashlib
import json
import re
import tempfile
import os
import shutil
from pathlib import Path
from capture_native_input import unicode_text, client_size, snapshot
import time
from capture_native_input import (ROOT, Input, InputData, Mouse, dpi_context, keyboard,
    native, owns_capture, picture, point, post, require, send_input, set_cursor,
    tap, window_from_point)
from verify_studio_tools import click

binary = ROOT / "target/release/gamorama5000-sandbox.exe"
out = ROOT / "evidence/studio-003/native"
out.mkdir(exist_ok=True)
log = out / "events.log"

def mouse(flag):
    event = Input(0, InputData(mouse=Mouse(0, 0, 0, flag, 0, 0)))
    assert send_input(1, c.byref(event), c.sizeof(Input)) == 1

def move(hwnd, x, y):
    p = point(hwnd, x, y)
    assert window_from_point(p) == hwnd and set_cursor(p.x,p.y)
    time.sleep(.12)

def drag(hwnd, start, end):
    move(hwnd,*start)
    mouse(2)
    try:
        time.sleep(.14)
        assert owns_capture(hwnd)
        move(hwnd,*end)
    finally:
        mouse(4)
    time.sleep(.18)

def bounds(control):
    matches = re.findall(r"studio-control," + re.escape(control) + r",(.+)",log.read_text(encoding="utf8"))
    return ast.literal_eval(matches[-1])[0]

def press(hwnd,control):
    x,y,w,h=bounds(control)
    click(hwnd,round(x+w/2),round(y+h/2))

def ctrl(hwnd,key):
    keyboard(hwnd,[(17,0,0),(ord(key),0,0),(ord(key),0,2),(17,0,2)])
    time.sleep(.18)

def replace_text(hwnd,value):
    ctrl(hwnd,"A")
    unicode_text(hwnd,value)
    time.sleep(.2)
    tap(hwnd,13)

def workflow(scratch):
    target = (scratch/"authored.scene").relative_to(ROOT).as_posix()
    sheet = scratch/"studio.gcss"
    with native(binary,log,["--studio","--windowed","--trace","--watch"]) as (hwnd,proc,command):
        def shot(name):
            time.sleep(.2)
            picture(hwnd,out/(name+".png"))
        def button(control):
            press(hwnd,control)
        def expect(*pieces,start=0):
            require(log,proc,*pieces,start=start,timeout=3)
        def point_at(x,y):
            left,top,w,h=bounds("Viewport")
            return round(left+w/2+x*67),round(top+h/2-y*67)
        time.sleep(.8)
        shot("editor")
        button("Row(0)")
        keyboard(hwnd,[(16,0,0)])
        try:
            button("Row(1)")
        finally:
            keyboard(hwnd,[(16,0,2)])
        expect("studio,row,","2 selected")
        tap(hwnd,49)
        drag(hwnd,point_at(.65,-.9),point_at(.9,-.9))
        expect("Position applied to 2 objects")
        shot("group")
        ctrl(hwnd,"Z")
        ctrl(hwnd,"Y")
        expect("studio,Redo,","history=1")
        button("Row(0)")
        tap(hwnd,50)
        drag(hwnd,point_at(-.47,.57),point_at(-.41,.85))
        expect("Rotation applied")
        tap(hwnd,51)
        drag(hwnd,point_at(-.4,.85),point_at(-.20,.86))
        expect("Resize applied")
        button("Snap")
        button("Add")
        shot("add-menu")
        tap(hwnd,13)
        move(hwnd,*point_at(-3.54,2.22))
        shot("placement")
        click(hwnd,*point_at(-3.54,2.22))
        expect("studio,place,","history=4")
        button("Tab(1)")
        button("Name")
        replace_text(hwnd,"Marble 003")
        expect("studio,Apply,","Marble 003","history=5")
        shot("object")
        button("Tab(0)")
        button("Frame")
        shot("frame")
        button("Fit")
        button("SaveAs")
        shot("dialog")
        replace_text(hwnd,target)
        expect("studio,saved,")
        assert (ROOT/target).is_file()
        shutil.copyfile(ROOT/target,out/"authored.scene")
        button("Play")
        time.sleep(.8)
        button("Play")
        expect("mode=Paused")
        button("Overlay(0)")
        button("Overlay(1)")
        button("Impulse")
        expect("studio,Impulse,","Runtime impulse")
        shot("debug")
        button("Step")
        button("Play")
        button("Launch")
        button("Stop")
        expect("studio,Stop,","history=5","tick=0")
        button("New")
        expect("studio,replaced,","New scene")
        button("Open")
        replace_text(hwnd,target)
        expect("studio,replaced,","Scene loaded")
        shot("reloaded")
        button("Row(0)")
        button("Tab(1)")
        button("Name")
        ctrl(hwnd,"A")
        unicode_text(hwnd,"Keep draft")
        time.sleep(.25)
        assert post(hwnd,16,0,0)
        expect("studio,close,","Keep draft")
        assert post(hwnd,16,0,0)
        shot("unsaved")
        button("Keep")
        expect("studio,Keep,","Keep draft","modal=false")
        button("Revert")
        button("Tab(2)")
        shot("world")
        marker=snapshot(log)
        with sheet.open("a") as f:
            f.write("\nbutton { border-radius: 8px; }\n")
        expect("studio,reload,",start=marker)
        client_size(hwnd,860,590,24,30)
        shot("resized")
        client_size(hwnd,1180,700,24,30)
        time.sleep(.4)
        button("Tab(0)")
        button("New")
        button("Add")
        tap(hwnd,13)
        click(hwnd,*point_at(0,0))
        expect("studio,place,","history=1")
        button("New")
        button("Confirm")
        tap(hwnd,27)
        expect("studio,Keep,","history=1")
        button("New")
        button("Leave")
        expect("studio,Leave,","New scene")
        # Start empty. Make a platform and a falling body without a fixture.
        button("Add")
        for _ in range(2):
            keyboard(hwnd,[(0,0x50,9),(0,0x50,11)])
        time.sleep(.1)
        tap(hwnd,13)
        click(hwnd,*point_at(0,-1))
        expect("studio,place,","Static platform")
        button("Add")
        tap(hwnd,13)
        click(hwnd,*point_at(0,2))
        expect("studio,place,","history=2","Dynamic circle")
        button("Tab(1)")
        button("Number(Mass)")
        replace_text(hwnd,"2.5")
        expect("studio,number,","history=3")
        button("Tab(2)")
        button("Detailed")
        expect("studio,Detailed,","history=4")
        button("New")
        button("Confirm")
        replace_text(hwnd,(scratch/"missing/no.scene").relative_to(ROOT).as_posix())
        expect("studio,save-failed,","history=4")
        shot("failed-save")
        tap(hwnd,27)
        button("SaveAs")
        fresh=(scratch/"from-empty.scene").relative_to(ROOT).as_posix()
        replace_text(hwnd,fresh)
        assert (ROOT/fresh).exists()
        shutil.copyfile(ROOT/fresh,out/"from-empty.scene")
        marker=snapshot(log)
        button("SaveAs")
        tap(hwnd,13)
        shot("overwrite")
        tap(hwnd,27)
        expect("studio,Keep,","history=4",start=marker)
        button("Play")
        time.sleep(1.)
        button("Play")
        click(hwnd,*point_at(0,-1))
        expect("studio,runtime-pick,","Static platform")
        shot("from-empty-paused")
        button("Stop")
        button("New")
        button("Open")
        replace_text(hwnd,fresh)
        expect("studio,replaced,","Scene loaded","Static platform")
        shot("from-empty-reloaded")
        for count in (10,100,1000):
            button("Open")
            replace_text(hwnd,f"target/studio-003/grid-{count}.scene")
            time.sleep(.8)
            button("Tab(3)")
            button("Overlay(0)")
            button("Overlay(1)")
            time.sleep(.8)
            button("Tab(0)")
        button("New")
        button("Open")
        replace_text(hwnd,fresh)
        button("Tab(1)")
        button("Name")
        ctrl(hwnd,"A")
        unicode_text(hwnd,"Saved draft")
        time.sleep(.2)
        marker=snapshot(log)
        assert post(hwnd,16,0,0)
        expect("studio,close,","Saved draft",start=marker)
        button("Confirm")
        assert proc.wait(timeout=6)==0
    assert "Saved draft" in (ROOT/fresh).read_text()
    data=log.read_text(encoding="utf8")
    digests=re.findall(r"state,(?:saved|Play|Step|Launch|Stop|replaced),mode=\w+,digest=(\w+)",data)
    assert len(set(digests[:7]+digests[8:9]))==1, digests
    ticks=[int(t) for t in re.findall(r"studio,Play,.*?tick=(\d+)",data)]
    assert ticks[2]==ticks[1]+1
    assert len(set(digests[11:15]+digests[16:17]))==1,digests
    assert " 2.5 " in (out/"from-empty.scene").read_text()
    (out/"observations.json").write_text(json.dumps(dict(command=command,
        injected=True,sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
        ticks=ticks,digests=digests),indent=2))

if __name__=="__main__":
    dpi_context(c.c_void_p(-4))
    with tempfile.TemporaryDirectory(dir=ROOT/"target",prefix="studio-check-") as temp:
        scratch=Path(temp)
        os.environ["GAMORAMA_STUDIO_PREFS"]=str(scratch/"prefs.txt")
        os.environ["GAMORAMA_STUDIO_STYLES"]=temp
        for f in (ROOT/"sandbox/assets/studio").glob("*.gcss"):
            shutil.copy(f,scratch)
        import runpy
        import sys
        if "--components-only" not in sys.argv:
            workflow(scratch)
        components=runpy.run_path(str(Path(__file__).with_name("verify_studio_002.py")))["components"]
        components(binary,out/"components")
