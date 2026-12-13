"""Exercise external GCSS changes and an independently launched component lab."""
import ctypes as c
import json
import os
from pathlib import Path
import shutil
import tempfile
import time
from hashlib import sha256

from capture_native_input import (ROOT, native, require, picture, client_size, dpi_context, post,
                                 point, set_cursor, window_from_point, unicode_text, tap, wheel,
                                 Input, InputData, Mouse, send_input, keyboard)

OUT=ROOT/"evidence/studio-001/tools"
BINARY=ROOT/"target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe"

def click(hwnd,x,y):
    p=point(hwnd,x,y)
    assert window_from_point(p)==hwnd and set_cursor(p.x,p.y)
    time.sleep(.065)
    events=(Input*2)(*(Input(0,InputData(mouse=Mouse(0,0,0,f,0,0))) for f in (2,4)))
    assert send_input(2,events,c.sizeof(Input))==2
    time.sleep(.12)

def verify():
    OUT.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT/"target",prefix="studio-themes-") as temp:
        for file in (ROOT/"sandbox/assets/studio").glob("*.gcss"):
            shutil.copy(file,temp)
        os.environ["GAMORAMA_STUDIO_STYLES"]=temp
        sheet=Path(temp)/"studio.gcss"
        valid=sheet.read_bytes()
        log=OUT/"reload.log"
        with native(BINARY,log,["--studio","--trace","--watch"]) as (hwnd,proc,_):
            client_size(hwnd,1110,640,24,30)
            time.sleep(.6)
            click(hwnd,1002,388)
            click(hwnd,262,94)
            click(hwnd,820,480)
            require(log,proc,"studio,Apply,","history=1")
            click(hwnd,1062,305)
            unicode_text(hwnd," Oslo")
            require(log,proc,"studio,name,","Upper ramp Oslo")
            sheet.write_bytes(valid+b"\nbutton {background:#765898;}\n")
            require(log,proc,"studio,reload,","Upper ramp Oslo","history=1")
            time.sleep(.12)
            picture(hwnd,OUT/"valid-reload.png")
            sheet.write_bytes(b"button { padding:")
            require(log,proc,"studio,invalid-stylesheet,","Upper ramp Oslo","history=1")
            unicode_text(hwnd,"X")
            require(log,proc,"studio,name,","Upper ramp OsloX")
            picture(hwnd,OUT/"invalid-reload.png")
            sheet.write_bytes(valid)
            time.sleep(.5)
            click(hwnd,996,94)
            click(hwnd,830,94)
            picture(hwnd,OUT/"light-inspector.png")
            assert post(hwnd,0x10,0,0)
            time.sleep(.18)
            click(hwnd,620,365)
            assert proc.wait(timeout=6)==0
        log=OUT/"components.log"
        with native(BINARY,log,["--ui-lab","--watch","--trace"]) as (hwnd,proc,_):
            time.sleep(.8)
            picture(hwnd,OUT/"component-lab.png")
            click(hwnd,650,186)
            require(log,proc,"lab,input,selected=Some(1)","focus=row-1")
            wheel(hwnd,690,280,-480)
            require(log,proc,"selected=Some(1)","scroll=128,")
            click(hwnd,660,110)
            require(log,proc,"selected=Some(1)","focus=entries")
            click(hwnd,118,189)
            require(log,proc,"focus=snap","checked=true")
            click(hwnd,125,304)
            keyboard(hwnd,[(0x11,0,0),(0x41,0,0),(0x41,0,2),(0x11,0,2)])
            unicode_text(hwnd,"73.5")
            click(hwnd,130,352)
            require(log,proc,"focus=commit","value=73.5")
            mark=len(log.read_text(encoding="utf8").splitlines())
            click(hwnd,125,304)
            keyboard(hwnd,[(0x11,0,0),(0x41,0,0),(0x41,0,2),(0x11,0,2)])
            unicode_text(hwnd,"-")
            click(hwnd,130,352)
            require(log,proc,"focus=commit","value=73.5",start=mark)
            click(hwnd,118,470)
            click(hwnd,118,470)
            time.sleep(.35)
            tap(hwnd,0x09)
            client_size(hwnd,930,625,24,30)
            time.sleep(.2)
            picture(hwnd,OUT/"component-lab-resized.png")
            assert post(hwnd,0x10,0,0) and proc.wait(timeout=6)==0
    (OUT/"verification.json").write_text(json.dumps(dict(binary_sha256=sha256(BINARY.read_bytes()).hexdigest(),screenshots={p.name:sha256(p.read_bytes()).hexdigest() for p in OUT.glob("*.png")},exits=[0,0]),indent=2))

if __name__=="__main__":
    import argparse
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out",type=Path,default=OUT)
    parser.add_argument("--binary",type=Path,default=BINARY)
    args=parser.parse_args()
    OUT=args.out.resolve()
    BINARY=args.binary.resolve()
    dpi_context(c.c_void_p(-4))
    verify()
