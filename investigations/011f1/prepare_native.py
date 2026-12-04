"""Change only a disposable 011F checkout to log the native failure."""
from pathlib import Path
import sys


def replace(path, old, new):
    content = path.read_text(encoding="utf-8")
    assert content.count(old) == 1, (path, old)
    path.write_text(content.replace(old, new), encoding="utf-8")


fixture = Path(sys.argv[1]).resolve()
work = (Path(__file__).resolve().parents[2] / "target" / "011f1").resolve()
assert fixture != work and fixture.is_relative_to(work)
demo = fixture / "sandbox/src/interpolation_demo.rs"
replace(demo, "collider.material.restitution = 0.65;", "collider.material.restitution = 0.9;")
replace(demo, "        self.admitted = report.schedule.admitted;", r"""        if let Some(error) = &report.failure
            && (self.reset_reason != "failure" || self.reset_count.is_multiple_of(30))
        {
            let entity = self.shapes[1].entity;
            let body = self.runtime.physics().body(self.runtime.body_for(entity).unwrap()).unwrap();
            let shown = self.runtime.presentation_sampler(PoseSampling2d::Interpolated).pose(entity).unwrap();
            println!("failure,{},{},{},{},{},{},{},{},{},{}|{:?}|{:?}|{:?}",
                self.runtime.physics().completed_ticks(), self.collision_begins,
                report.schedule.admitted.as_nanos(), report.schedule.remainder,
                report.schedule.planned, report.schedule.completed, report.schedule.failed,
                report.schedule.unexecuted, report.schedule.discarded, self.reset_count,
                error, body, shown);
        }
        self.admitted = report.schedule.admitted;""")
validation = fixture / "sandbox/src/interpolation_demo/validation.rs"
replace(validation, "Demo::new(true)", "Demo::new(false)")
replace(validation, "Duration::from_secs(40)", "Duration::from_secs(185)")
replace(validation, '''            println!(
                "update,''', '''            if updates.is_multiple_of(30) {
            println!(
                "update,''')
replace(validation, """            ProfileControl::Continue
""", """            }
            ProfileControl::Continue
""")
replace(validation, """            let displayed = hud.draw(demo, obs, frame);
""", """            let displayed = hud.draw(demo, obs, frame);
            if !obs.update_id.is_multiple_of(60) { return; }
""")
replace(validation, """    let mut updates = 0;""", """    let mut updates = 0_u64;
    let mut frames = 0_u64;""")
replace(validation, """            ProfileEvent::Render(sample) => println!(
""", """            ProfileEvent::Render(sample) if sample.presented => {
                frames += 1;
                if frames.is_multiple_of(120) { println!(
""")
replace(validation, '''                "render,{},{},{},{},{}",''', '''                "render,{frames},{},{},{},{},{}",''')
replace(validation, """                sample.total.as_nanos(),
            ),
            _ => {}""", """                sample.total.as_nanos(),
                ); }
            }
            _ => {}""")
application = fixture / "crates/engine/src/application.rs"
replace(application, "            WindowEvent::Focused(focused) => {",
        '            WindowEvent::Focused(focused) => {\n                println!("focus,{focused}");')
