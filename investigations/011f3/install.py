"""Generate a solver variant in an exported copy under target/011f3."""

from pathlib import Path
import shutil

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
WORK = (REPO / "target/011f3").resolve()


def replace(path, old, new):
    text = path.read_text(encoding="utf-8")
    assert text.count(old) == 1, (path.name, old)
    path.write_text(text.replace(old, new), encoding="utf-8")


def install(export, mode, trace):
    export = export.resolve()
    assert export != WORK and export.is_relative_to(WORK)
    sim = export / "crates/engine/src/physics/simulation"
    traced = str(trace).lower()
    support = mode in "BD"
    coupled = mode in "CD"
    ordered = coupled or mode == "E"
    block = "block_step(group, rows, [a, b])" if coupled else "false"
    (sim / "experiment_settings.rs").write_text(
        f'pub(super) const MODE: &str = "{mode}";\npub(super) const TRACE: bool = {traced};\n',
        encoding="utf-8",
    )
    shutil.copyfile(HERE / "block.rs", sim / "experiment_block.rs")
    shutil.copyfile(HERE / "fixtures.rs", sim / "experiment_fixtures.rs")
    shutil.copyfile(HERE / "matrix.rs", sim / "experiment_matrix.rs")
    instrumentation = (HERE / "trace.rs").read_text(encoding="utf-8").replace(
        "ELIGIBLE", "group.block.is_some()" if coupled else "false")
    (sim / "experiment_trace.rs").write_text(instrumentation, encoding="utf-8")
    stage = "if experiment_settings::TRACE {"
    mod = sim / "mod.rs"
    replace(mod, "mod cache;", """mod cache;
#[allow(dead_code)]
mod experiment_block;
mod experiment_settings;
#[allow(dead_code)]
mod experiment_trace;
#[cfg(test)]
mod experiment_fixtures;
#[cfg(test)]
mod experiment_matrix;""")
    replace(mod, """        let dt = report.interval_seconds;
        let t = profile.then(Instant::now);""", f"""        let dt = report.interval_seconds;
        {stage} experiment_trace::phase(world, report.tick, 0); }}
        let t = profile.then(Instant::now);""")
    replace(mod, "        timings.forces = elapsed(t);",
            f"        timings.forces = elapsed(t);\n        {stage} experiment_trace::phase(world, report.tick, 1); }}")
    snippet = """        let work = self.constraints.prepare(world, self.config, budget)?;"""
    classify = """
        if self.config.warm_start {
            self.cache.classify_support(&mut self.constraints, self.config.gravity.into(), dt);
        }""" if support else ""
    replace(mod, snippet, snippet + classify +
            f"\n        {stage} experiment_trace::prepared(&self.constraints, world); }}")
    replace(mod, """            timings.warm_start = elapsed(t);
        }
        let t = profile.then(Instant::now);""",
            f"""            timings.warm_start = elapsed(t);
        }}
        {stage} experiment_trace::rows(&self.constraints, world, false); }}
        let t = profile.then(Instant::now);""")
    replace(mod, "        timings.velocity = elapsed(t);",
            f"""        timings.velocity = elapsed(t);
        {stage}
            experiment_trace::rows(&self.constraints, world, true);
            experiment_trace::phase(world, report.tick, 2);
        }}""")
    for name, index in [("integration", 3), ("position", 4)]:
        line = f"        timings.{name} = elapsed(t);"
        replace(mod, line, line + f"\n        {stage} experiment_trace::phase(world, report.tick, {index}); }}")
    replace(mod, "        self.tick = tick;",
            f"        self.tick = tick;\n        {stage} experiment_trace::committed(&report); }}")
    replace(mod, """        if let Err(error) = result {
            for (body, &(pose, velocity))""",
            f"""        if let Err(error) = result {{
            {stage} experiment_trace::rollback(tick, &error); }}
            for (body, &(pose, velocity))""")
    cache = sim / "cache.rs"
    replace(cache, "constraints::apply([a, b], g.inverse, row.arms, impulse);",
            "constraints::apply_stage([a, b], g.inverse, row.arms, impulse, 2);")
    if support:
        replace(cache, "    impulse: Impulse,\n}", "    impulse: Impulse,\n    support: bool,\n}")
        replace(cache, "                    impulse: row.impulse,", "                    impulse: row.impulse,\n                    support: row.target == 0.0,")
        replace(cache, "impl Cache {", "impl Cache {\n" + (HERE / "restitution.rs").read_text(encoding="utf-8"))
    constraints = sim / "constraints.rs"
    replace(constraints, "use super::{StepConfig2d, reserve};",
            "use super::{StepConfig2d, experiment_settings, experiment_trace, reserve};")
    replace(constraints, "fn relative(", "pub(super) fn relative(")
    if support:
        replace(constraints, "    pub target: f64,", "    pub target: f64,\n    pub closing: f64,")
        replace(constraints, "                    target,", "                    target,\n                    closing,")
    if coupled:
        replace(constraints, "    pub len: usize,", "    pub len: usize,\n    pub block: Option<super::experiment_block::Matrix>,")
        replace(constraints, "            self.groups.push(Group {",
                """            let block = if m.points().len() == 2 {
                let mass = inverse.map(|v| v.mass);
                let inertia = inverse.map(|v| v.inertia);
                let levers = std::array::from_fn(|i| self.rows[first + i].arms.map(|arm| arm.cross(normal)));
                super::experiment_block::Matrix::from_levers(mass, inertia, levers)
            } else { None };
            self.groups.push(Group {""")
        replace(constraints, "                len: m.points().len(),", "                len: m.points().len(),\n                block,")
    original = constraints.read_text(encoding="utf-8")
    start = original.index("    pub fn sweep(")
    end = original.index("    pub fn bytes", start)
    body = f"""    pub fn sweep(&mut self, bodies: &mut Dense<Body>) -> Result<(), PhysicsError> {{
        for group in &self.groups {{
            let [a, b] = endpoints(bodies, group.indices)?;
            let rows = &mut self.rows[group.first..group.first + group.len];
            if {str(ordered).lower()} && rows.len() == 2 {{
                if !({block}) {{
                    for row in &mut *rows {{ normal_step(group, row, [a, b])?; }}
                }}
                for row in rows {{ tangent_step(group, row, [a, b])?; }}
            }} else {{
                for row in rows {{
                    normal_step(group, row, [a, b])?;
                    tangent_step(group, row, [a, b])?;
                }}
            }}
        }}
        Ok(())
    }}

    #[cfg(test)]
    pub(super) fn bench_component(&mut self, bodies: &mut Dense<Body>, normal: bool) -> Result<(), PhysicsError> {{
        for group in &self.groups {{
            let [a, b] = endpoints(bodies, group.indices)?;
            let rows = &mut self.rows[group.first..group.first + group.len];
            if normal {{
                if !(rows.len() == 2 && {block}) {{
                    for row in rows {{ normal_step(group, row, [a, b])?; }}
                }}
            }} else {{
                for row in rows {{ tangent_step(group, row, [a, b])?; }}
            }}
        }}
        Ok(())
    }}

"""
    result = original[:start] + body + original[end:] + "\n" + (HERE / "sweep.rs").read_text(encoding="utf-8")
    if coupled:
        result += "\n" + (HERE / "block_apply.rs").read_text(encoding="utf-8")
    constraints.write_text(result, encoding="utf-8")


def install_legacy_driver(export):
    """Use the exact reviewed fixture and hash driver, with no additional API."""
    text = (REPO / "investigations/011f1/startup.rs").read_text(encoding="utf-8")
    text = text.replace("// @enable-history", "runtime.set_pose_history_enabled(history).unwrap();")
    for name in ("history_collapses", "alphas_sampled", "pose_hash"):
        text = text.replace("let mut " + name, "let " + name)
    path = export / "benchmark/examples/resting_diagnostic.rs"
    path.write_text(text, encoding="utf-8")
