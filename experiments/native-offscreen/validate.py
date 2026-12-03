"""Verify the production fixed world demo using desktop pixels and posted Win32 input."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import runpy
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "native-viewport"))
from capture import bind, capture, client_size, client_to_screen, dpi_context, find_window, get_dpi, post, set_pos, show, u

focus = bind(u, "SetForegroundWindow", w.BOOL, w.HWND)
foreground = bind(u, "GetForegroundWindow", w.HWND)
get_cursor = bind(u, "GetCursorPos", w.BOOL, c.POINTER(w.POINT))
set_cursor = bind(u, "SetCursorPos", w.BOOL, c.c_int, c.c_int)
BUDGET = 128 * 1024 * 1024
BLUE = (25,90,210)
GOLD = (232,165,48)

def optional(value):
    if value == "None":
        return None
    return json.loads(value.removeprefix("Some(").removesuffix(")"))

def report(line):
    (_, outcome, target, sampling, placement, physical, logical, scale, requested, displayed, identity,
     allocations, active, retired, peak, retires, completed, use, completed_use) = line.split("|")
    return dict(outcome=outcome, target=json.loads(target), sampling=sampling, placement=placement,
                physical=optional(physical), logical=optional(logical), scale=optional(scale),
                requested=optional(requested), displayed=optional(displayed), identity=int(identity),
                allocations=int(allocations), active=int(active), retired=int(retired), peak=int(peak),
                retirements=int(retires), completed=int(completed), retired_last_use=int(use),
                completed_last_use=int(completed_use))

def decode(n):
    value = n / 255
    return value / 12.92 if value <= .04045 else ((value + .055) / 1.055) ** 2.4

def encode(value):
    return round(255 * (12.92 * value if value <= .0031308 else 1.055 * value ** (1/2.4) - .055))

def pixels(out):
    read = runpy.run_path(str(Path(__file__).resolve().parents[1] / "native-text" / "validate.py"))["png"]
    names = ("direct","matching","nearest","linear","small","camera","resized","returned-direct")
    images = {name:read(out / f"{name}.png") for name in names}
    def check(actual, expected, tol=2):
        assert all(abs(a-b)<=tol for a,b in zip(actual,expected)), (actual,expected)
    nearest = images["nearest"]
    linear = images["linear"]
    for dy in range(4):
        for dx in range(4):
            reference = BLUE if dx//2 == dy//2 else GOLD
            check(nearest(180+dx,80+dy),reference)
            check(images["matching"](180+dx,80+dy),reference)
            check(images["direct"](180+dx,80+dy),reference)
    linear_observations = []
    for x,y,t in ((181,81,.625),(182,81,.375),(181,82,.375),(182,82,.625)):
        expected = tuple(encode(t*decode(a)+(1-t)*decode(b)) for a,b in zip(BLUE,GOLD))
        actual = linear(x,y)
        check(actual,expected,3)
        assert actual != nearest(x,y)
        linear_observations.append(dict(x=x,y=y,expected=expected,actual=actual))
    base = (.03,.21,.61)
    mixed = tuple(a*.5+b*.5 for a,b in zip((.97,.54,.08),base))
    for name in ("direct","matching","nearest","linear","small","returned-direct"):
        check(images[name](272,88),tuple(map(encode,base)))
        check(images[name](312,118),tuple(map(encode,mixed)))
    direct = images["direct"]
    for name in ("matching","nearest","linear","small","camera","resized","returned-direct"):
        pixel = images[name]
        assert all(pixel(x,y)==direct(x,y) for x in range(14,529) for y in range(13,66)),name
    clear = tuple(map(encode,(.015,.024,.042)))
    for name in ("direct","matching","nearest","linear","small","camera","resized"):
        for x in (99,900):
            for y in range(75,540):
                check(images[name](x,y),clear)
    check(images["resized"](500,600),clear)
    assert images["resized"](500,598) != clear
    moved = sum(nearest(x,y)!=images["camera"](x,y) for x in range(240,760) for y in range(180,430))
    assert moved>10000,moved
    return dict(nearest_texel_samples=16, linear=linear_observations, alpha_overlap_expected=tuple(map(encode,mixed)),
                native_hud_pixels_per_capture=515*53, changed_camera_pixels=moved, bars_and_bottom_margin=True)

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--measure",action="store_true")
    parser.add_argument("--verify-existing",action="store_true")
    args=parser.parse_args()
    if args.verify_existing:
        print(json.dumps(pixels(args.out)))
        return
    args.out.mkdir(parents=True,exist_ok=False)
    dpi_context(c.c_void_p(-4))
    start=time.monotonic()
    original=w.POINT()
    assert get_cursor(c.byref(original))
    checks={}
    trace=args.out/"demo.log"
    command=[str(args.binary.resolve()),"--offscreen-demo","--measure" if args.measure else "--validate"]
    with trace.open("wb") as log:
        app=subprocess.Popen(command,stdout=log,stderr=subprocess.STDOUT)
        try:
            hwnd=find_window(app.pid)
            assert set_pos(hwnd,c.c_void_p(-1),24,30,0,0,0x11)
            if args.measure:
                assert app.wait(timeout=50)==0
            else:
                def window_focus():
                    focus(hwnd)
                    if foreground()!=hwnd:
                        assert post(hwnd,0x86,1,-1) and post(hwnd,0x07,0,0)
                        checks["focus"]="posted nonclient activation and focus"
                    else:
                        checks["focus"]="Windows foreground"
                window_focus()
                assert get_dpi(hwnd)==96
                client_size(hwnd,1000,600,24,30)
                def lines():
                    return trace.read_text(encoding="utf8",errors="replace").splitlines()
                def wait(pred, label):
                    for _ in range(130):
                        if app.poll() is not None:
                            raise AssertionError(f"demo exited awaiting {label}: {lines()[-12:]}")
                        if match:=pred(lines()):
                            return match
                        time.sleep(.035)
                    raise AssertionError(f"missing {label}: {lines()[-16:]}")
                def view(target, after=0, **kwargs):
                    def eligible(rows):
                        for i in range(len(rows)-1,after-1,-1):
                            if rows[i].startswith("view|"):
                                r=report(rows[i])
                                if r["target"]==target and all(r[k]==v for k,v in kwargs.items()):
                                    return (i,r)
                        return None
                    return wait(eligible,(target,kwargs))
                def key(letter):
                    scan={"1":2,"2":3,"3":4,"4":5,"N":0x31,"L":0x26,"I":0x17,"V":0x2F,"R":0x13,"C":0x2E}[letter]
                    assert post(hwnd,0x100,ord(letter),(scan<<16)|1)
                    time.sleep(.04)
                    assert post(hwnd,0x101,ord(letter),0xC0000000|(scan<<16)|1)
                def click(x,y):
                    point=w.POINT(x,y)
                    assert client_to_screen(hwnd,c.byref(point)) and set_cursor(point.x,point.y)
                    time.sleep(.035)
                    at=x | y<<16
                    for msg, wp in ((0x200,0),(0x201,1),(0x202,0)):
                        assert post(hwnd,msg,wp,at)
                observations={}
                def shot(name,row):
                    time.sleep(.14)
                    observations[name]={"window":capture(hwnd,args.out/f"{name}.png"),"report":row}
                i,direct=view([0,0],physical=[1000,600],outcome="Presented")
                shot("direct",direct)
                click(333,210)
                pick_a=wait(lambda rows:next((r for r in rows if r.startswith("pick,world,1,")),None),"direct pick")
                key("2")
                i,matching=view([800,600],i+1,outcome="Presented")
                shot("matching",matching)
                key("3")
                i,nearest=view([400,300],i+1,outcome="Presented",sampling="Nearest")
                shot("nearest",nearest)
                click(333,210)
                pick_b=wait(lambda rows:next((r for r in rows if r.startswith("pick,world,2,")),None),"fixed pick")
                assert pick_a.split(",")[3:]==pick_b.split(",")[3:]
                assert list(map(float,pick_b.split(",")[3:]))==[233.0,210.0]
                click(84,420)
                wait(lambda rows:"pick,Bar,2" in rows,"bar pick")
                key("L")
                i,linear=view([400,300],i+1,outcome="Presented",sampling="Linear")
                assert linear["allocations"]==nearest["allocations"]
                shot("linear",linear)
                key("4")
                i,small=view([200,150],i+1,outcome="Presented",sampling="Linear")
                shot("small",small)
                time.sleep(.18)
                click(930,31)
                wait(lambda rows:"menu,true,2" in rows,"native modal open")
                shot("modal",small)
                cut=len(lines())
                click(350,390)
                wait(lambda rows:"route,true,false,false" in rows[cut:],"world blocked")
                click(930,31)
                wait(lambda rows:"menu,false,2" in rows,"modal close without fallthrough")
                key("3")
                i,_=view([400,300],i+1,outcome="Presented")
                key("I")
                i,integer=view([400,300],i+1,outcome="Presented",placement="IntegerFit")
                key("C")
                moved=wait(lambda rows:next(((n,report(r)) for n,r in enumerate(rows[i+1:],i+1)
                    if r.startswith("view|Presented|[400, 300]|Nearest|IntegerFit")),None),"camera frame")
                i,camera=moved
                shot("camera",camera)
                key("R")
                i,_=view([400,300],i+1,outcome="Presented",placement="IntegerFit")
                client_size(hwnd,1001,601,24,30)
                i,resized=view([400,300],i+1,outcome="Presented",physical=[1001,601])
                assert resized["allocations"]==integer["allocations"]
                assert resized["displayed"]==[100.0,0.0,800.0,600.0]
                shot("resized",resized)

                show(hwnd,6)
                time.sleep(.18)
                show(hwnd,9)
                window_focus()
                time.sleep(.18)
                click(84,420)
                wait(lambda rows:rows.count("pick,Bar,2")>=2,"matching pick after restore")

                client_size(hwnd,360,265,24,30)
                i,small_skip=view([400,300],i+1,outcome="Skipped(TooSmall)",physical=[360,265])
                assert small_skip["displayed"] is None and small_skip["identity"]==0
                key("1")
                i,recovered=view([0,0],i+1,outcome="Presented",physical=[360,265])
                assert recovered["identity"]>resized["identity"]
                client_size(hwnd,1000,600,24,30)
                i,_=view([0,0],i+1,outcome="Presented",physical=[1000,600])
                key("3")
                i,before_v=view([400,300],i+1,outcome="Presented")
                key("V")
                i,bad=view([400,300],i+1,outcome="Skipped(IncompatibleSettings)")
                assert bad["displayed"] is None and bad["allocations"]==before_v["allocations"]
                assert bad["identity"]>=before_v["identity"]
                bad_id=bad["identity"]
                time.sleep(.10)
                assert all(report(r)["identity"]==bad_id for r in lines()[i:] if r.startswith("view|Skipped(IncompatibleSettings)"))
                key("V")
                i,good=view([400,300],i+1,outcome="Presented")
                assert good["identity"]>bad_id and good["allocations"]==bad["allocations"]

                # Each change has an observed successful native submission.
                for switch,size in [("2",[800,600]),("4",[200,150]),("1",[0,0]),("3",[400,300])]*3:
                    key(switch)
                    i,_=view(size,i+1,outcome="Presented")
                key("1")
                i,returned=view([0,0],i+1,outcome="Presented",active=0,retired=0)
                shot("returned-direct",returned)
                reports=[report(r) for r in lines() if r.startswith("view|")]
                assert all(r["active"]+r["retired"]<=BUDGET and r["peak"]<=BUDGET for r in reports)
                assert returned["retirements"]==returned["completed"]
                assert returned["retired_last_use"]==returned["completed_last_use"]>0
                assert returned["allocations"]>=12
                checks.update(dict(identical_pick=pick_b,modal_no_fallthrough=True,sampling_only_reused=True,
                    resize_reused=True,minimize_restore=True,too_small_recovered_by_key=True,
                    incompatible_recovered=True,reports=reports,observations=observations))
                checks["pixel_verification"]=pixels(args.out)
                assert post(hwnd,0x10,0,0)
                assert app.wait(timeout=5)==0
        finally:
            if not args.measure:
                set_cursor(original.x,original.y)
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
            (args.out/"execution.json").write_text(json.dumps(dict(command=command,seconds=time.monotonic()-start,exit=app.returncode),indent=2))
            if not args.measure:
                (args.out/"verification.json").write_text(json.dumps(checks,indent=2))
    print(json.dumps({k:v for k,v in checks.items() if k not in ("reports","observations")}))

if __name__=="__main__":
    main()
