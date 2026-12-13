"""Build the measured release under target. Restore exact source bytes on exit."""
from pathlib import Path
import subprocess,shutil
root=Path(__file__).resolve().parents[1]
files={}
def probe(name,changes):
    path=root/name
    old=path.read_bytes()
    t=old.decode().replace("\r\n","\n")
    for a,b in changes:
        assert t.count(a)==1,a
        t=t.replace(a,b)
    new=t.encode()
    files[path]=(old,new)
    path.write_bytes(new)
timer="std::time::Instant::now()"
try:
    probe("crates/engine/src/rendering.rs",[
        ("measure_stage!(profile, submit,",f"let queue_start={timer}; measure_stage!(profile, submit,"),
        ("if fixed {\n            self.offscreen.note_submitted();","let submitted=queue_start.elapsed().as_nanos(); if fixed {\n            self.offscreen.note_submitted();"),
        ("measure_stage!(profile, present, self.queue.present(frame));",f"""let present_start={timer}; measure_stage!(profile, present, self.queue.present(frame));
         println!("render,{{submitted}},{{}},{{}}",present_start.elapsed().as_nanos(),vertex_count);""")])
    probe("sandbox/src/studio/scene.rs",[
        ("self.stats.micros = start.elapsed().as_micros();",f"let solved={timer}; self.stats.micros = start.elapsed().as_micros();"),
        ("        result\n    }\n    pub fn play","""        println!("step-cost,{},{}",solved.duration_since(start).as_nanos(),solved.elapsed().as_nanos());
        result
    }
    pub fn play""")])
    probe("sandbox/src/studio/mod.rs",[
        ("        self.draw_diagnostics(&mut d);",f"""        let overlays={timer};
        self.draw_diagnostics(&mut d);
        println!("overlay-cost,{{}}",overlays.elapsed().as_nanos());"""),
        ("            for e in input.events() {",f"            let events_start={timer}; for e in input.events() {{"),
        ("            let routed = std::time::Instant::now();","""            let routed = std::time::Instant::now();
            println!("input-cost,{},{}",routed.duration_since(events_start).as_nanos(),input.events().len());""")])
    dest=root/'target/studio-004'
    dest.mkdir(exist_ok=True)
    subprocess.run("cargo build --locked --offline -p gamorama5000-sandbox --features text --release".split(),cwd=root,check=True)
    shutil.copyfile(root/'target/release/gamorama5000-sandbox.exe',dest/'probed.exe')
finally:
    for path,(old,new) in files.items():
        if path.read_bytes()==new:
            path.write_bytes(old)
        else:
            print("Concurrent edit. Check probes in",path)
