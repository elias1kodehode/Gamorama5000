"""Exercise one native editor workflow in an owned Windows release window."""
import ctypes as c
import json
import time
from hashlib import sha256
from pathlib import Path
from capture_native_input import (ROOT, Input, InputData, Mouse, send_input, native, require, picture, dpi_context, post,
                                  client_size, point, set_cursor, window_from_point, unicode_text,
                                  activate_demo, owns_capture, snapshot, keyboard, user, wheel)

def run(binary, out):
    out.mkdir(parents=True, exist_ok=True)
    log = out / "editor.log"
    with native(binary, log, ["--studio", "--trace"]) as (hwnd, proc, command):
        client_size(hwnd, 1110, 640, 24, 30)
        time.sleep(.8)
        def click(x, y, end=None, lose_focus=False):
            p = point(hwnd, x, y)
            assert window_from_point(p) == hwnd and set_cursor(p.x, p.y)
            time.sleep(.08)
            def mouse(flags):
                packets=(Input*len(flags))(*(Input(0, InputData(mouse=Mouse(0,0,0,f,0,0))) for f in flags))
                assert send_input(len(flags),packets,c.sizeof(Input))==len(flags)
            if end:
                mouse([2])
                time.sleep(.1)
                x,y=end
                p=point(hwnd,x,y)
                assert set_cursor(p.x,p.y)
                time.sleep(.12)
                assert owns_capture(hwnd)
                if lose_focus:
                    mark=snapshot(log)
                    try:
                        user.ShowWindow(hwnd,6)
                        require(log,proc,"studio,cancel-gesture,",start=mark)
                    finally:
                        mouse([4])
                        user.ShowWindow(hwnd,9)
                        activate_demo(hwnd)
                else:
                    mouse([4])
            else:
                mouse([2,4])
            time.sleep(.12)
        click(810,165)
        click(980,388,(1020,388))
        picture(hwnd,out/"draft.png")
        click(262,94)
        click(820,480)
        require(log,proc,"studio,Apply,","applies=1","history=1")
        click(570,94)
        require(log,proc,"studio,Undo,","actual=-0.41888","undos=1","history=0")
        click(60,94)
        require(log,proc,"studio,Play,")
        click(170,94)
        require(log,proc,"studio,Step,")
        wheel(hwnd,440,424,120)
        require(log,proc,"studio,zoom,","zoom=76.38")
        click(440,424)
        require(log,proc,"studio,pick,selected=1")
        keyboard(hwnd,[(0,0x4d,9),(0,0x4d,11)])
        require(log,proc,"studio,camera,","zoom=76.38","camera=[365.84, 355.6]")
        picture(hwnd,out/"viewport-zoom.png")
        mark=snapshot(log)
        keyboard(hwnd,[(0,0x47,9),(0,0x47,11)])
        require(log,proc,"studio,camera,","zoom=67.00","camera=[396.0, 364.0]",start=mark)
        click(1020,388,(1090,388),lose_focus=True)
        require(log,proc,"studio,cancel-gesture,selected=1","actual=0.31416","draft=0.31416","history=0")
        click(810,165)
        click(1060,305)
        unicode_text(hwnd," Ø")
        require(log,proc,"studio,name,","Upper ramp Ø")
        assert post(hwnd,0x10,0,0) and post(hwnd,0x10,0,0)
        require(log,proc,"studio,close,","modal=true")
        time.sleep(.15)
        picture(hwnd,out/"confirmation.png")
        click(410,365)
        require(log,proc,"studio,Keep,","Upper ramp Ø","modal=false")
        assert post(hwnd,0x10,0,0)
        time.sleep(.15)
        click(620,365)
        assert proc.wait(timeout=5)==0
    lines=log.read_text(encoding="utf-8").splitlines()
    def ticks_after(action):
        at=next(i for i,s in enumerate(lines) if s.startswith("studio,"+action+","))
        return int(next(s for s in lines[at:] if s.startswith("studio,schedule,")).split("ticks=")[1].split(",")[0])
    schedule={action:ticks_after(action) for action in ("Apply","Play","Step")}
    assert schedule["Apply"]>=2 and schedule["Play"]==0 and schedule["Step"]==1,schedule
    assert len([s for s in lines if s.startswith("studio,Apply,")])==1
    initial=next(s for s in lines if s.startswith("studio,Angle,"))
    assert "actual=-0.41888" in initial and "draft=0.90990" in initial and "trajectory=601" in initial
    assert sum(s.startswith("studio,close,") for s in lines)>=2
    (out/"verified.json").write_text(json.dumps(dict(command=command, binary_sha256=sha256(binary.read_bytes()).hexdigest(), graceful_exit=True,schedule=schedule),indent=2))

if __name__=="__main__":
    import argparse
    parser=argparse.ArgumentParser()
    parser.add_argument("--out",type=Path,default=ROOT/"evidence/studio-001/native")
    parser.add_argument("--binary",type=Path,
                        default=ROOT/"target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe")
    args=parser.parse_args()
    dpi_context(c.c_void_p(-4))
    run(args.binary.resolve(),args.out)
