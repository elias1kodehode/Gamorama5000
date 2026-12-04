"""Install a read-only diagnostic harness into an isolated committed export."""

import argparse
from pathlib import Path
import re
import shutil

SOURCE = Path(__file__).resolve().parent
ALLOW_ROOT = (SOURCE.parents[1] / "target" / "011f1").resolve()


def replace(path, old, new):
    value = path.read_text(encoding="utf-8")
    assert value.count(old) == 1, (path, old)
    path.write_text(value.replace(old, new), encoding="utf-8")


def prepare(fixture, legacy, instrumented=True):
    fixture = fixture.resolve()
    assert fixture.is_relative_to(ALLOW_ROOT) and fixture != ALLOW_ROOT
    bench = fixture / "benchmark/examples/resting_diagnostic.rs"
    src = (SOURCE / "startup.rs").read_text(encoding="utf-8")
    if instrumented:
        hooks = fixture / "crates/engine/src/physics"
        shutil.copyfile(SOURCE / "diagnostics.rs", hooks / "diagnostic_011f1.rs")
        mod = hooks / "mod.rs"
        # Keep module-level documentation in its original position.
        with mod.open("a", encoding="utf-8") as handle:
            handle.write("\n#[doc(hidden)]\npub mod diagnostic_011f1;\n")
        sim = hooks / "simulation/mod.rs"
        replace(sim, "        let bodies = world.body_count();",
                """        super::diagnostic_011f1::begin(tick);
        let bodies = world.body_count();""")
        replace(sim, """        if let Err(error) = result {
            for (body, &(pose, velocity))""",
                """        if let Err(error) = result {
            super::diagnostic_011f1::row("rollback", format_args!("{error:?}"));
            for (body, &(pose, velocity))""")
        replace(sim, """        self.tick = tick;
        timings.publication""", """        self.tick = tick;
        for (id, body) in world.bodies.iter() {
            super::diagnostic_011f1::body("commit", id.slot(), body);
        }
        super::diagnostic_011f1::row("cache_report", format_args!("{}|{}|{}|{}|{}|{}|{}",
            report.prepared_points, report.cache_hits, report.cache_misses, report.cache_rejected,
            report.cache_invalidated, report.position_geometry_checks, report.correction_points));
        timings.publication""")
        replace(sim, """        timings.forces = elapsed(t);""",
                """        timings.forces = elapsed(t);
        for (id, body) in world.bodies.iter() {
            super::diagnostic_011f1::body("forces", id.slot(), body);
        }""")
        replace(sim, """        for _ in 0..self.config.velocity_iterations {""",
                """        for g in &self.constraints.groups {
            for row in &self.constraints.rows[g.first..g.first + g.len] {
                super::diagnostic_011f1::row("warm", format_args!("{}|{}|{:?}|{}|{}|{}",
                    g.ids[0].slot(), g.ids[1].slot(), row.features,
                    row.matched, row.impulse.normal, row.impulse.tangent));
            }
        }
        for _ in 0..self.config.velocity_iterations {""")
        replace(sim, """        timings.velocity = elapsed(t);""",
                """        timings.velocity = elapsed(t);
        for (id, body) in world.bodies.iter() {
            super::diagnostic_011f1::body("solved_velocity", id.slot(), body);
        }
        for g in &self.constraints.groups {
            for row in &self.constraints.rows[g.first..g.first + g.len] {
                super::diagnostic_011f1::row("solved_impulse", format_args!("{}|{}|{:?}|{}|{}",
                    g.ids[0].slot(), g.ids[1].slot(), row.features,
                    row.impulse.normal, row.impulse.tangent));
            }
        }""")
        replace(sim, """        validate_pose(body.pose)?;
    }
    Ok(())
}

fn wrap_angle""", """        if let Err(error) = validate_pose(body.pose) {
            super::diagnostic_011f1::row("invalid_integrated_pose",
                format_args!("{:?}|{:?}", body.pose, body.velocity));
            return Err(error);
        }
    }
    Ok(())
}

fn wrap_angle""")
        constraints = hooks / "simulation/constraints.rs"
        replace(constraints, """                self.rows.push(Row {""",
                """                super::super::diagnostic_011f1::row("prepared", format_args!(
                    "{}|{}|{:?}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                    ids[0].slot(), ids[1].slot(), point.features,
                    point.witness_a[0], point.witness_a[1], point.witness_b[0], point.witness_b[1],
                    -point.separation, normal.x, normal.y, closing, target, kn, kt));
                self.rows.push(Row {""")
        src = src.replace("// @start-trace", "gamorama5000_engine::physics::diagnostic_011f1::start(trace);")
        src = src.replace("// @finish-trace", "gamorama5000_engine::physics::diagnostic_011f1::finish();")
        src = src.replace("// @log-admission", """gamorama5000_engine::physics::diagnostic_011f1::row("admit",
            format_args!("{call}|{tick}|{}|{}|{}|{}|{}|{}|{}",
                sched.admitted.as_nanos(), sched.remainder, sched.planned, sched.completed,
                sched.failed, sched.unexecuted, sched.discarded));""")
    if legacy or not instrumented:
        src = src.replace("// @enable-history", "assert!(!history);" if legacy else "runtime.set_pose_history_enabled(history).unwrap();")
        if legacy:
            for name in ["history_collapses", "alphas_sampled", "pose_hash"]:
                src = re.sub(rf"let mut {name}", f"let {name}", src)
    if not legacy:
        src = src.replace("// @enable-history", "runtime.set_pose_history_enabled(history).unwrap();")
        src = src.replace("// @history-failure-check", """if history {
                let i = runtime.presentation_sampler(gamorama5000_engine::physics::runtime::PoseSampling2d::Interpolated);
                let l = runtime.presentation_sampler(gamorama5000_engine::physics::runtime::PoseSampling2d::Latest);
                assert_eq!(i.alpha(), Some(f64::from(sched.remainder) / 1e9));
                assert!(ids.iter().all(|&(e, _)| i.pose(e) == l.pose(e)));
                history_collapses += 1;
            }""")
        src = src.replace("// @sample-history", """let mode = if history {
            gamorama5000_engine::physics::runtime::PoseSampling2d::Interpolated
        } else {
            gamorama5000_engine::physics::runtime::PoseSampling2d::Latest
        };
        let sampler = runtime.presentation_sampler(mode);
        for (entity, _) in ids {
            let visual = sampler.pose(entity).unwrap();
            assert_eq!(sampler.pose(entity), Some(visual));
            for value in visual.position().into_iter().chain([visual.angle()]) {
                mix(&mut pose_hash, value.to_bits());
            }
        }
        alphas_sampled += u64::from(sampler.alpha().is_some());""")
    bench.write_text(src, encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("isolated_export", type=Path)
    parser.add_argument("--legacy", action="store_true")
    parser.add_argument("--public-only", action="store_true")
    args = parser.parse_args()
    prepare(args.isolated_export, args.legacy, not args.public_only)
