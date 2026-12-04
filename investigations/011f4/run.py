"""Replay 011F.3 and compare the original and production solvers in isolated exports."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
PRIOR = HERE.parent / "011f3"
ROOT = Path("evidence/011f4")
WORK = Path("target/011f4").resolve()
BASE = "c67863f2a06a8c7f1d1ad4e1ea20cd2a53928eca"
SIM = Path("crates/engine/src/physics/simulation")
PRODUCTION = [SIM / name for name in ["mod.rs", "cache.rs", "constraints.rs", "cache/tests.rs"]]


def save(path, data):
    path.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def checked(command, log, extra=None):
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            env=os.environ | (extra or {}))
    output = result.stdout.decode("utf-8", errors="replace")
    log.write_text(subprocess.list2cmdline(command) + "\n" + output +
                   f"\nexit={result.returncode}\n", encoding="utf-8")
    if result.returncode:
        print(output[-5000:], flush=True)
        result.check_returncode()
    return output


def cargo_env():
    for key, directory in [("CARGO_HOME", "cargo-home"), ("CARGO_TARGET_DIR", "build")]:
        path = Path("target/011d2a2", directory).resolve()
        assert path.is_dir(), path
        os.environ[key] = str(path)


def replace(text, old, new):
    assert text.count(old) == 1, old
    return text.replace(old, new)


def change(path, old, new):
    path.write_text(replace(path.read_text(encoding="utf-8"), old, new), encoding="utf-8")


def install_replay(sim):
    source = (PRIOR / "matrix.rs").read_text(encoding="utf-8")
    source = source[:source.index("#[test]\nfn research_performance")]
    source = replace(source, "use super::experiment_fixtures::{Fixture, PERF, SHORT};",
                     "use super::experiment_fixtures::{Fixture, GENERAL, PERF, SHORT};")
    source = replace(source, "use super::{experiment_settings, experiment_trace};", "use super::research_measure;")
    source = source.replace("use std::hint::black_box;\n", "").replace("use std::time::Instant;\n", "")
    source = replace(source, "    directory: &Path,", "    _directory: &Path,")
    source = replace(source, "    raw: bool,", "    _raw: bool,")
    start = source.index("    let output = (experiment_settings")
    end = source.index("    let cap", start)
    source = source[:start] + "    research_measure::reset();\n" + source[end:]
    source = replace(source, "        fixture.tick_input();", "        fixture.tick_input();\n        fixture.general_input(name, attempt);")
    source = replace(source, "            let sample = state_sample(state, fixture.gravity);", """            if name.ends_with("_pulse") && (8..=33).contains(&tick) {
                let contacts = research_measure::finish();
                writeln!(out, "pulse|{key}|{tick}|{:?}|{:?}|{}|{}|{:?}",
                    state.pose.position, state.velocity.linear, state.velocity.angular,
                    contacts.suppressed, contacts.last_suppression).unwrap();
            }
            let sample = state_sample(state, fixture.gravity);""")
    source = replace(source, "    let counts = experiment_trace::finish();\n    assert!(counts.min_normal >= 0.0);", "")
    start = source.index("    if experiment_settings::TRACE {")
    end = source.index("\n}\n\n#[test]", start)
    source = source[:start] + '''    let m = research_measure::finish();
    writeln!(out, "measured|{key}|{}|{}|{}|{}", m.points, m.depth_max, m.depth_sum_sq, m.suppressed).unwrap();''' + source[end:]
    init = '''    writeln!(
        out,
        "configuration|{}|{}",
        experiment_settings::MODE,
        experiment_settings::TRACE
    )
    .unwrap();
'''
    assert source.count(init) == 2
    source = source.replace(init, "")
    source = replace(source, '''    if experiment_settings::TRACE {
        for &name in PERF {
            case(&mut out, directory, name, 60, 0.0, 5, false);
        }
    }
''', "")
    source += '''
#[test]
fn research_general() {
    let Ok(path) = env::var("CONTACT_GENERAL") else { return };
    let directory = Path::new(&path);
    let mut out = BufWriter::new(File::create(directory.join("general.psv")).unwrap());
    for &(name, seconds) in GENERAL {
        case(&mut out, directory, name, 30, 0.65, seconds, false);
    }
    out.flush().unwrap();
}
'''
    (sim / "research_replay.rs").write_text(source, encoding="utf-8")
    shutil.copyfile(HERE / "measure.rs", sim / "research_measure.rs")
    change(sim / "mod.rs", "mod cache;", "mod cache;\n#[cfg(test)] mod research_measure;\n#[cfg(test)] mod research_replay;")
    change(sim / "mod.rs", "        report.velocity_work = work.velocity;", """        report.velocity_work = work.velocity;
        #[cfg(test)]
        research_measure::prepared(world);""")


def install(export, label, suite):
    sim = export / SIM
    if label != "baseline":
        for p in PRODUCTION:
            (export / p).parent.mkdir(exist_ok=True)
            shutil.copyfile(p, export / p)
    fixture = (PRIOR / "fixtures.rs").read_text(encoding="utf-8") + "\n" + (HERE / "workloads.rs").read_text(encoding="utf-8")
    fixture = replace(fixture, "        let gravity = match name {", """        let gravity = match name {
            "weak_gravity" => [0.0, -4.0],
            "diagonal_gravity" => [1.75, -14.0],""")
    fixture = replace(fixture, "        let zero = Velocity2d::default();", """        if GENERAL.iter().any(|&(id, _)| name == id) {
            self.populate_general(name, e);
            return;
        }
        let zero = Velocity2d::default();""")
    (sim / "experiment_fixtures.rs").write_text(fixture, encoding="utf-8")
    change(sim / "mod.rs", "mod cache;", "mod cache;\n#[cfg(test)] mod experiment_fixtures;")
    if suite == "replays":
        install_replay(sim)
        if label == "production":
            change(sim / "cache.rs", "                            impact.target = 0.0;", """                            #[cfg(test)]
                            super::research_measure::suppressed(closing, gravity_closing, impact.target);
                            impact.target = 0.0;""")
    else:
        if label == "retained-flag-original-matching":
            # The performance workloads have zero restitution. This control
            # keeps the new entry and refresh path with the original matching loop.
            cache = sim / "cache.rs"
            production = cache.read_text(encoding="utf-8")
            baseline = subprocess.check_output(["git", "show", f"{BASE}:{(SIM / 'cache.rs').as_posix()}"], text=True)
            start = "    pub fn match_previous("
            end = "    pub fn warm("
            matcher = baseline[baseline.index(start):baseline.index(end)]
            matcher = replace(matcher, "report: &mut StepReport)",
                              "_bodies: &Dense<Body>, _gravity: Vec2, _dt: f64, report: &mut StepReport)")
            cache.write_text(production[:production.index(start)] + matcher + production[production.index(end):],
                             encoding="utf-8")
        shutil.copyfile(HERE / "profile.rs", sim / "research_profile.rs")
        change(sim / "mod.rs", "mod cache;", "mod cache;\n#[cfg(test)] mod research_profile;")
        with (sim / "cache.rs").open("a", encoding="utf-8") as stream:
            stream.write("""
#[cfg(test)]
pub(super) fn research_entry_bytes() -> usize {
    println!("cache_offsets|key={}|stamps={}|anchors={}|normal={}|impulse={}",
        std::mem::offset_of!(Entry, key), std::mem::offset_of!(Entry, stamps),
        std::mem::offset_of!(Entry, anchors), std::mem::offset_of!(Entry, normal),
        std::mem::offset_of!(Entry, impulse));
    size_of::<Entry>()
}
""")


def build(export, label, suite, logs):
    archive = WORK / "base.zip"
    if not archive.exists():
        subprocess.run(["git", "archive", "--format=zip", f"--output={archive}", BASE], check=True)
    assert not export.exists() and export.is_relative_to(WORK)
    with ZipFile(archive) as z:
        z.extractall(export)
    install(export, label, suite)
    command = ["cargo", "test", "--manifest-path", str(export / "Cargo.toml"), "--locked", "--offline", "--release",
               "-p", "gamorama5000-engine", "--no-default-features", "--features", "profiling", "--lib", "--no-run",
               "--message-format", "json-render-diagnostics"]
    result = subprocess.run(command, capture_output=True)
    artifacts = [json.loads(line) for line in result.stdout.splitlines()]
    stdout = "".join(a["message"]["rendered"] for a in artifacts if a["reason"] == "compiler-message")
    (logs / f"{label}-build.log").write_text(subprocess.list2cmdline(command) + "\n" + stdout +
        result.stderr.decode("utf-8", errors="replace") + f"\nexit={result.returncode}\n", encoding="utf-8")
    if result.returncode:
        print(stdout, result.stderr.decode("utf-8", errors="replace"))
        result.check_returncode()
    paths = [a["executable"] for a in artifacts if a.get("profile", {}).get("test") and a.get("executable")]
    assert len(paths) == 1
    copy = export / "engine-test.exe"
    shutil.copyfile(paths[0], copy)
    return str(copy)


def cases(path, *, skip_performance=False):
    return {r[1]: r[6:] for line in path.read_text(encoding="utf-8").splitlines()
            if (r := line.split("|"))[0] == "case" and not (skip_performance and r[2].startswith("perf_"))}


def replay(binaries, logs):
    approved = json.loads(Path("evidence/011f3/trial/matrix-verification.json").read_bytes())
    verification = {}
    for label, exe in binaries.items():
        mode = "B" if label == "production" else "A"
        out = logs / label
        out.mkdir()
        for test, setting in [("research_matrix", "CONTACT_MATRIX"),
                              ("research_sensitivity_and_benchmark_counters", "CONTACT_EXTRA"),
                              ("research_general", "CONTACT_GENERAL")]:
            checked([exe, test, "--nocapture", "--test-threads=1"], out / f"{test}.log", {setting: str(out.resolve())})
        matrix = {key: [r[0], r[1], r[-1]] for key, r in cases(out / "matrix.psv").items()}
        supplement = cases(out / "supplement.psv", skip_performance=True)
        recovered = cases(Path(f"evidence/011f3/supplement/{mode}-trace/supplement.psv"), skip_performance=True)
        assert matrix == approved[mode]["plain"], [k for k in matrix if matrix[k] != approved[mode]["plain"][k]]
        assert supplement == recovered and len(supplement) == 9
        circles = [k for k in matrix if k.startswith(("circle", "threshold"))]
        assert len(circles) == 8 and all(matrix[k] == approved["A"]["plain"][k] for k in circles)
        verification[label] = {"historical_variant": mode, "primary_cases_exact": len(matrix),
                               "supplement_cases_exact": len(supplement), "circle_cases_exact_vs_original": len(circles),
                               "extended_cases_completed": sum(k.startswith("extended") and not r[-1] for k, r in matrix.items()),
                               "binary_sha256": hashlib.sha256(Path(exe).read_bytes()).hexdigest()}
        print(label, verification[label], flush=True)
    save(logs / "verification.json", verification)


def performance(binaries, logs, rounds):
    sizes = {}
    for round_no in range(rounds):
        labels = list(binaries)
        start = round_no % len(labels)
        for label in labels[start:] + labels[:start]:
            out = logs / f"{label}-{round_no + 1}.csv"
            text = checked([binaries[label], "support_profile", "--nocapture", "--test-threads=1"],
                           out.with_suffix(".log"), {"SUPPORT_PERF": str(out.resolve()), "SUPPORT_ROTATE": str(round_no % 4)})
            values = re.search(r"layout\|row=(\d+)\|group=(\d+)\|cache_entry=(\d+)", text)
            layout = dict(zip(("row", "group", "cache_entry"), map(int, values.groups())))
            offsets = re.search(r"cache_offsets\|key=(\d+)\|stamps=(\d+)\|anchors=(\d+)\|normal=(\d+)\|impulse=(\d+)", text)
            layout["cache_entry_offsets"] = dict(zip(("key", "stamps", "anchors", "normal", "impulse"), map(int, offsets.groups())))
            assert label not in sizes or sizes[label] == layout
            sizes[label] = layout
        print("Profiled round", round_no + 1, flush=True)
    save(logs / "layout.json", sizes)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=("replays", "performance", "matching"))
    parser.add_argument("--tag", default="release")
    parser.add_argument("--rounds", type=int, default=8)
    args = parser.parse_args()
    assert re.fullmatch(r"[a-z0-9_-]+", args.tag)
    cargo_env()
    workspace = WORK / f"{args.suite}-{args.tag}"
    logs = ROOT / workspace.name
    workspace.mkdir(parents=True)
    logs.mkdir(parents=True)
    labels = ["baseline", "production"]
    if args.suite == "matching":
        labels.append("retained-flag-original-matching")
    binaries = {label: build(workspace / label, label, args.suite, logs) for label in labels}
    if args.suite == "replays":
        replay(binaries, logs)
    else:
        performance(binaries, logs, args.rounds)


if __name__ == "__main__":
    main()
