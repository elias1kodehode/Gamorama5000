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
out = ROOT / "evidence/studio-004/first"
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

import sys
import capture_native_input as capture
original_activate = capture.activate_demo
def ready(hwnd):
    time.sleep(1.1)
    for _ in range(3):
        try:
            original_activate(hwnd)
            return
        except AssertionError:
            time.sleep(.35)
    original_activate(hwnd)
capture.activate_demo = ready

def inspector(stage):
    global log
    log = out/(stage+".log")
    with native(binary,log,["--studio","--windowed","--trace"]) as (hwnd,proc,command):
        time.sleep(.85)
        x,y,w,h=ast.literal_eval(re.findall("studio-inspector,(.+)",log.read_text(encoding="utf8"))[-1])[0]
        pad=(int(x+4),int(y+52))
        for name,op in [("idle",lambda:move(hwnd,360,290)),("hover",lambda:move(hwnd,*pad)),
                        ("click",lambda:click(hwnd,*pad)),("tab",lambda:tap(hwnd,9)),
                        ("child",lambda:move(hwnd,int(x+40),int(y+24)))]:
            op()
            time.sleep(.15)
            picture(hwnd,out/(stage+"-"+name+".png"))
        (out/(stage+".json")).write_text(json.dumps(dict(command=command,injected=True,padding=pad,
            sha256=hashlib.sha256(binary.read_bytes()).hexdigest()),indent=2))

def groups():
    with native(binary,log,["--studio","--windowed","--trace"]) as (hwnd,proc,command):
        def button(name):
            assert capture.foreground()==hwnd
            press(hwnd,name)
        def shot(name):
            time.sleep(.24)
            picture(hwnd,out/(name+".png"))
        def expect(*pieces,start=0):
            require(log,proc,*pieces,start=start,timeout=4)
        def load_scene(name):
            button("Open")
            marker=snapshot(log)
            replace_text(hwnd,"evidence/studio-004/workloads/"+name+".scene")
            expect("studio,replaced,","Scene loaded",start=marker)
        load_scene("author-240-1-1")
        ctrl(hwnd,"A")
        expect("1000 selected")
        tap(hwnd,49)
        left,top,width,height=bounds("Viewport")
        zoom=.85*min(width,height)/31.4
        x=round(left+width/2-15.5*zoom)
        y=round(top+height/2+15.5*zoom)
        shot("thousand-selected")
        drag(hwnd,(x,y),(x+6,y-4))
        expect("studio,commit-gesture,","Position applied to 1000 objects","history=1")
        ctrl(hwnd,"Z")
        ctrl(hwnd,"Y")
        expect("studio,Redo,","history=1")
        ctrl(hwnd,"Z")
        button("Row(0)")
        keyboard(hwnd,[(16,0,0)])
        try:
            button("Row(1)")
        finally:
            keyboard(hwnd,[(16,0,2)])
        drag(hwnd,(x,y),(x+round(zoom),y))
        expect("studio,reject-gesture,","history=0","overlaps")
        shot("rejected-group")
        load_scene("reject-240-1-1")
        button("Play")
        time.sleep(.4)
        shot("ccd-paused")
        capture.wheel(hwnd,940,400,-1200)
        time.sleep(.35)
        button("Overlay(5)")
        button("Launch")
        time.sleep(.3)
        button("Tab(0)")
        expect("state,Tab(0),","mode=Paused")
        expect("studio,Tab(0),","tick=0","rejected")
        button("Stop")
        load_scene("towers-240-4gv-1")
        button("Play")
        time.sleep(.9)
        button("Play")
        capture.wheel(hwnd,940,400,-1200)
        time.sleep(.35)
        button("Overlay(3)")
        button("Overlay(4)")
        shot("parallel")
        button("Stop")
        for width,height in [(800,600),(1280,720),(1920,1080),(2560,1440),(3840,2160),(760,1200),(2000,680),(1180,700)]:
            client_size(hwnd,width,height,24,30)
            time.sleep(.4)
            expect("studio-layout,",f"[{width}, {height}]")
            if width==800:shot("compact")
        assert post(hwnd,0x112,0xf020,0)
        time.sleep(.38)
        assert post(hwnd,0x112,0xf120,0)
        time.sleep(.5)
        expect("minimized: Some(true)")
        ready(hwnd)
        button("Theme")
        shot("light")
        button("Open")
        shot("light-browser")
        tap(hwnd,27)
        (out/"groups.json").write_text(json.dumps(dict(command=command,injected=True,sha256=hashlib.sha256(binary.read_bytes()).hexdigest()),indent=2))

def large(scratch):
    global log
    location=scratch/"Br\u00f8nn"
    location.mkdir()
    places=scratch/"prefs.txt.browser"
    places.write_text(f"last\t{location}\n",encoding="utf8")
    data=(ROOT/"sandbox/assets/studio/rotor.scene").read_bytes()
    for i in range(5000):
        (location/f"file{i:04}.scene").write_bytes(data)
    selected=location/"file4999.scene"
    bad=location/"bad.scene"
    bad.write_bytes(b"GamoramaStudio 95\n")
    (location/"hidden.txt").write_bytes(data)
    for phase in ("large","reopen"):
        log=out/(phase+".log")
        with native(binary,log,["--studio","--windowed","--trace"]) as (hwnd,proc,command):
            def button(name):
                assert capture.foreground()==hwnd
                press(hwnd,name)
                time.sleep(.14)
            button("Open")
            time.sleep(.4)
            if phase=="large":
                button("Browse(Star)")
                button("Browse(Next)")
                picture(hwnd,out/"large-page.png")
                button("Browse(Search)")
                unicode_text(hwnd,"file4999")
                time.sleep(.35)
            else:
                button("Browse(Recent)")
                picture(hwnd,out/"reopen.png")
            marker=snapshot(log)
            for attempt in range(24):
                button("Browse(Item(0))")
                if any("focus=Item(0)" in line for line in log.read_text(encoding="utf8").splitlines()[marker:]):
                    break
                time.sleep(.5)
            else:
                raise AssertionError("No selectable search result")
            if phase=="large":
                picture(hwnd,out/"large-search.png")
            tap(hwnd,13)
            require(log,proc,"studio,replaced,","Scene loaded",'name="Floor"',start=marker,timeout=4)
            persisted=places.read_text(encoding="utf8").splitlines()
            for key,value in (("last",location),("star",location),("recent",selected)):
                assert f"{key}\t{value}" in persisted,persisted
            if phase=="reopen":
                button("Tab(1)")
                button("Name")
                ctrl(hwnd,"A")
                unicode_text(hwnd,"Keep draft")
                time.sleep(.3)
                button("Open")
                replace_text(hwnd,str(bad))
                time.sleep(.3)
                picture(hwnd,out/"dirty-open.png")
                marker=snapshot(log)
                tap(hwnd,9)
                require(log,proc,"focus=Leave",start=marker,timeout=3)
                tap(hwnd,13)
                require(log,proc,"Load failed","Keep draft","history=0",start=marker,timeout=4)
                picture(hwnd,out/"kept-draft.png")
                button("Revert")
    (out/"large.json").write_text(json.dumps(dict(injected=True,entries=5002,selected=selected.name,
        second_process=True,failed_open_retained_draft=True,sha256=hashlib.sha256(binary.read_bytes()).hexdigest()),indent=2))

def browser(scratch,mode):
    location=scratch/"Br\u00f8nn"
    location.mkdir()
    new=location/"L\u00f8ype.scene"
    copy=location/"Kopi.scene"
    bad=location/"invalid.scene"
    bad.write_text("GamoramaStudio 95\n")
    results=[]
    with native(binary,log,["--studio","--windowed","--trace"]) as (hwnd,proc,command):
        def shot(name):
            time.sleep(.25)
            picture(hwnd,out/(name+".png"))
        def button(control):
            assert capture.foreground()==hwnd
            press(hwnd,control)
        def nav(cmd):
            button("Browse("+cmd+")")
        def expect(*pieces,start=0):
            require(log,proc,*pieces,start=start,timeout=3)
        def system(action,accept=None,stationary=False):
            from ctypes import wintypes as w
            user=capture.user
            owner=user.GetWindow
            owner.argtypes=[w.HWND,w.UINT]
            owner.restype=w.HWND
            enabled=user.IsWindowEnabled
            enabled.argtypes=[w.HWND]
            control="Folder" if action=="folder" else "Native"
            if stationary:
                x,y,width,height=bounds("Browse("+control+")")
                p=point(hwnd,round(x+width/2),round(y+height/2))
                at=w.POINT()
                assert capture.cursor(c.byref(at)) and (at.x,at.y)==(p.x,p.y)
                assert window_from_point(at)==hwnd and capture.foreground()==hwnd
                mouse(2)
                time.sleep(.06)
                mouse(4)
            else:
                nav(control)
            time.sleep(.85)
            dialog=capture.foreground()
            assert dialog and dialog!=hwnd and owner(dialog,4)==hwnd and not enabled(hwnd), "expected owned modal"
            pid=w.DWORD()
            capture.window_thread(dialog,c.byref(pid))
            assert pid.value==proc.pid
            # Capture only the owned command button, avoiding shell history and the sidebar.
            item=user.GetDlgItem
            item.argtypes=[w.HWND,c.c_int]
            item.restype=w.HWND
            get_class=user.GetClassNameW
            get_class.argtypes=[w.HWND,w.LPWSTR,c.c_int]
            child=item(dialog,1)
            name=c.create_unicode_buffer(64)
            if child and get_class(child,name,len(name)) and name.value.lower()=="button":
                picture(child,out/("system-"+action+".png"))
            if accept and action!="folder":
                ctrl(dialog,"A")
                unicode_text(dialog,str(accept))
                time.sleep(.32)
            tap(dialog,13 if accept else 27)
            time.sleep(.6)
            assert capture.foreground()==hwnd and enabled(hwnd) and not owns_capture(hwnd),"focus recovery"
            results.append(dict(dialog=action,stationary=stationary,owned=True,accepted=bool(accept),focus_recovered=True))
        button("Open")
        nav("Samples")
        time.sleep(.25)
        shot("samples")
        nav("Item(0)")
        shot("selected")
        tap(hwnd,13)
        expect("studio,replaced,","Scene loaded")
        shot("sample-open")
        if mode=="layout":return
        button("Open")
        system("open")
        system("open",stationary=True)
        system("folder")
        system("folder",stationary=True)
        system("folder",True,stationary=True)
        tap(hwnd,27)
        button("SaveAs")
        system("save")
        system("save",stationary=True)
        tap(hwnd,27)
        assert not new.exists()
        button("New")
        button("SaveAs")
        system("save",new)
        assert new.is_file()
        button("SaveAs")
        system("save",copy)
        assert new.read_bytes()==copy.read_bytes()
        button("Open")
        system("open",new)
        expect("studio,replaced,","Scene loaded")
        button("Open")
        nav("Star")
        nav("Up")
        shot("parent")
        nav("Favorites")
        time.sleep(.26)
        nav("Item(0)")
        nav("Item(0)")
        shot("favorite")
        nav("Recent")
        time.sleep(.26)
        shot("recent")
        marker=snapshot(log)
        nav("Item(0)")
        nav("Item(0)")
        expect("studio,replaced,","Scene loaded",start=marker)
        button("Open")
        marker=snapshot(log)
        replace_text(hwnd,str(bad))
        expect("Load failed",start=marker)
        shot("failed")
        button("Open")
        nav("Samples")
        nav("Search")
        unicode_text(hwnd,"Connected")
        time.sleep(.5)
        shot("title-search")
        keyboard(hwnd,[(0,80,9),(0,80,11)])
        time.sleep(.17)
        tap(hwnd,13)
        expect("studio,replaced,","Scene loaded",start=marker)
        shot("title-result")
        button("SaveAs")
        replace_text(hwnd,str(copy))
        shot("overwrite")
        tap(hwnd,27)
        assert new.read_bytes()==copy.read_bytes()
        (out/"dialogs.json").write_text(json.dumps(dict(command=command,injected=True,results=results,sha256=hashlib.sha256(binary.read_bytes()).hexdigest()),indent=2))
        shutil.copyfile(new,out/"unicode-save.scene")

if __name__=="__main__":
    dpi_context(c.c_void_p(-4))
    with tempfile.TemporaryDirectory(dir=ROOT/"target",prefix="studio-check-") as temp:
        scratch=Path(temp)
        os.environ["GAMORAMA_STUDIO_PREFS"]=str(scratch/"prefs.txt")
        if sys.argv[1] in ("before","after"):
            inspector(sys.argv[1])
        else:
            out=out.parent/"native"
            out.mkdir(exist_ok=True)
            log=out/(sys.argv[1]+".log")
            if sys.argv[1] in ("editor","components"):
                import runpy
                for sheet in (ROOT/"sandbox/assets/studio").glob("*.gcss"):
                    shutil.copy(sheet,scratch)
                os.environ["GAMORAMA_STUDIO_STYLES"]=temp
                if sys.argv[1]=="editor":
                    workflow=runpy.run_path(str(Path(__file__).with_name("verify_studio_003.py")))["workflow"]
                    workflow.__globals__.update(out=out,log=out/"events.log")
                    workflow(scratch)
                else:
                    components=runpy.run_path(str(Path(__file__).with_name("verify_studio_002.py")))["components"]
                    components(binary,out/"components")
            elif sys.argv[1]=="large":
                large(scratch)
            elif sys.argv[1]=="groups":
                groups()
            else:
                browser(scratch,sys.argv[1])
