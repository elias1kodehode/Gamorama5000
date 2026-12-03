"""Exercise the production UI demo with posted Win32 messages and capture its client."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import subprocess
import runpy
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "native-viewport"))
from capture import bind, capture, client_size, client_to_screen, dpi_context, find_window, get_dpi, post, set_pos, u

activate_window = bind(u, "SetForegroundWindow", w.BOOL, w.HWND)
foreground = bind(u, "GetForegroundWindow", w.HWND)
get_cursor = bind(u, "GetCursorPos", w.BOOL, c.POINTER(w.POINT))
set_cursor = bind(u, "SetCursorPos", w.BOOL, c.c_int, c.c_int)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    dpi_context(c.c_void_p(-4))
    log_path = args.out / "demo.log"
    command = [str(args.binary.resolve()),"--ui-demo","--validate"]
    observations = {}
    checks = {}
    started = time.monotonic()
    original_cursor = w.POINT()
    assert get_cursor(c.byref(original_cursor))
    with log_path.open("wb") as log:
        app = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            hwnd = find_window(app.pid)
            assert set_pos(hwnd, c.c_void_p(-1), 30, 35, 0, 0, 0x1)
            activate_window(hwnd)
            if foreground() != hwnd:
                # Windows can deny foreground activation from a capture subprocess.
                # Drive the demo's native focus messages explicitly in that case.
                assert post(hwnd, 0x0086, 1, -1) and post(hwnd, 0x0007, 0, 0)
                checks["focus_mode"] = "posted WM_NCACTIVATE and WM_SETFOCUS"
            else:
                checks["focus_mode"] = "Windows foreground"
            dpi = get_dpi(hwnd)
            factor = dpi / 96
            assert factor > 0
            def lines():
                return log_path.read_text(encoding="utf8", errors="replace").splitlines()

            def wait(check, label):
                for _ in range(125):
                    if app.poll() is not None:
                        raise AssertionError(f"demo exited while waiting for {label}")
                    if found := check(lines()):
                        return found
                    time.sleep(.04)
                raise AssertionError(f"demo did not reach {label}; recent log: {lines()[-14:]}")

            def screen(name, after=0, scale=None):
                match = wait(lambda rows: next(((i, row) for i,row in enumerate(rows[after:],after)
                    if row.startswith(f"screen,{name},") and
                    (scale is None or float(row.split(",")[2]) == scale)),None),name)
                time.sleep(.22)
                return match

            def control(button, after):
                line = wait(lambda rows: next((row for row in reversed(rows[after:])
                    if row.startswith(f"control,{button},")), None),f"control {button}")
                _,_,x,y,width,height,enabled = line.split(",")
                x,y,width,height = map(float,(x,y,width,height))
                return round((x + width/2)*factor), round((y + height/2)*factor), enabled == "true"

            def message(code, x, y, held=False):
                if code == 0x0200:
                    point = w.POINT(x,y)
                    assert client_to_screen(hwnd,c.byref(point))
                    assert set_cursor(point.x,point.y)
                    time.sleep(.04)
                assert post(hwnd, code, int(held), (x & 65535) | ((y & 65535) << 16))

            def click(x,y):
                message(0x0200,x,y)
                message(0x0201,x,y,True)
                message(0x0202,x,y)

            def shot(name):
                time.sleep(.12)
                observations[name] = capture(hwnd,args.out/f"{name}.png")

            def occurrence(prefix):
                return sum(row.startswith(prefix) for row in lines())

            start,_ = screen("Start")
            shot("start")
            sx,sy,enabled = control(1,start)
            assert enabled
            message(0x0200,sx,sy)
            message(0x0201,sx,sy,True)
            wait(lambda rows:"route,Start,true,false" in rows,"start pressed")
            shot("start-pressed")
            message(0x0200,170,120,True)
            message(0x0202,170,120)
            wait(lambda rows:"route,Start,false,false" in rows,"release outside")
            assert occurrence("activate,1,") == 0
            checks["release_outside"] = True
            click(sx,sy)
            game, row = screen("Game",start+1)
            shot("game")
            gx,gy,enabled = control(2,game)
            assert enabled
            content_left, _, width, _ = json.loads(row[row.rfind("["):])
            assert gx/factor >= content_left+width,(gx,row)
            checks["shop_in_bar"] = True
            click(round(360*factor),round(450*factor))
            wait(lambda rows:"world,1" in rows,"world diagnostic")
            click(gx,gy)
            shop,_ = screen("Shop",game+1)
            shot("shop-disabled")
            locked_x,locked_y,enabled = control(6,shop)
            assert not enabled
            click(locked_x,locked_y)
            click(round(360*factor),round(450*factor))
            wait(lambda rows:sum(row=="route,Shop,false,false" for row in rows[shop:])>=2,"blocked modal events")
            assert occurrence("world,") == 1 and occurrence("activate,6,") == 0
            checks["modal_and_disabled"] = True
            x,y,enabled = control(5,shop)
            assert enabled
            click(x,y)
            updated,_ = screen("Shop",shop+1)
            assert not control(5,updated)[2]
            shot("shop-after-purchase")
            x,y,enabled = control(7,updated)
            assert enabled
            click(x,y)
            game2,_ = screen("Game",updated+1)
            assert occurrence("world,") == 1
            checks["closing_click_no_world"] = True
            x,y,enabled = control(4,game2)
            assert enabled
            click(x,y)
            scaled,_ = screen("Game",game2+1,1.25)
            client_size(hwnd,1080,620,30,35)
            resized,_ = wait(lambda rows: next(((i, row) for i,row in enumerate(rows[scaled+1:],scaled+1)
                if row.startswith("screen,Game,1.25,[1080, 620]")),None),"resized controls")
            time.sleep(.25)
            shot("resized-scale-125")
            assert observations["resized-scale-125"]["size"] == [1080,620]
            x,y,enabled = control(3,resized)
            assert enabled
            click(x,y)
            over,_ = screen("Over",resized+1)
            shot("game-over")
            x,y,enabled = control(8,over)
            assert enabled
            click(x,y)
            screen("Game",over+1,1.25)
            checks["resize_scaled_activation_and_restart"] = True

            samples = [list(map(int,row.split(",")[1:])) for row in lines() if row.startswith("glyphs,")]
            resident = [values for values in samples if values[1] > 0 and values[1] == values[2] and values[3:] == [0,0]]
            assert len(resident) >= 2,samples
            reader = runpy.run_path(str(Path(__file__).resolve().parents[1] / "native-text" / "validate.py"))["png"]
            normal = reader(args.out/"start.png")
            pressed = reader(args.out/"start-pressed.png")
            button_pixel = (sx-round(25*factor),sy-round(22*factor))
            before, during = normal(*button_pixel), pressed(*button_pixel)
            assert during[0] > 240 and during[2] < 115 and before[2] > before[0], (before,during)
            checks["pressed_border_rgb"] = dict(before=before,during=during)
            checks["resident_profile_samples"] = resident
            checks["native_events"] = "posted WM_MOUSEMOVE/WM_LBUTTONDOWN/WM_LBUTTONUP"
            assert post(hwnd,0x0010,0,0)
            assert app.wait(timeout=5) == 0
        finally:
            set_cursor(original_cursor.x,original_cursor.y)
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=5)
            (args.out/"execution.json").write_text(json.dumps(dict(command=command,exit=app.returncode,seconds=time.monotonic()-started),indent=2))
            (args.out/"verification.json").write_text(json.dumps(dict(checks=checks, observations=observations),indent=2))
    print(json.dumps(checks))


if __name__ == "__main__":
    main()
