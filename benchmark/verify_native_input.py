"""Collect native input validation and pinned physics replay evidence."""

from argparse import ArgumentParser
import csv
from hashlib import file_digest
import json
from pathlib import Path
import re
from statistics import median
import subprocess

from physics_parallel_execution import CANDIDATE, ROOT, distributions, run, windows_metrics, write
from validate_physics_parallel_solver import ENGINE, INTEGRATIONS, LOCKED, TARGETS

OUT = ROOT/"evidence/native-input-lifecycle"
BASELINE = ROOT/"target/native-input-lifecycle/baseline"
GATES = [
    ("format", ["fmt", "--all", "--", "--check"]),
    ("check", ["check", *LOCKED, *TARGETS, "--all-features"]),
    ("clippy-all", ["clippy", *LOCKED, *TARGETS, "--all-features", "--", "-D", "warnings"]),
    ("clippy-none", ["clippy", *LOCKED, *TARGETS, "--no-default-features", "--", "-D", "warnings"]),
    ("workspace-all", ["test", *LOCKED, "--workspace", "--all-features"]),
    ("workspace-default", ["test", *LOCKED, "--workspace"]),
    ("workspace-none", ["test", *LOCKED, "--workspace", "--no-default-features"]),
    ("engine-headless", ["test", *LOCKED, "-p", ENGINE, "--no-default-features"]),
    ("release-physics", ["test", *LOCKED, "--release", "-p", ENGINE, "--all-features",
                         *(arg for name in INTEGRATIONS for arg in ("--test", name))]),
    ("release-ccd", ["test", *LOCKED, "--release", "-p", ENGINE, "--all-features",
                     "--lib", "physics::simulation::ccd"]),
    ("release-islands", ["test", *LOCKED, "--release", "-p", ENGINE, "--all-features",
                         "--lib", "physics::simulation::islands"]),
    ("release-input", ["test", *LOCKED, "--release", "-p", ENGINE, "--all-features",
                       "--lib", "input::tests"]),
    ("release-native", ["test", *LOCKED, "--release", "-p", ENGINE, "--all-features",
                        "--lib", "application::native"]),
    ("build-debug", ["build", *LOCKED, *TARGETS, "--all-features"]),
    ("build-release", ["build", *LOCKED, *TARGETS, "--all-features", "--release"]),
]


def run_gate(args, log):
    command = ["cargo", *args]
    with log.open("wb") as out:
        out.write((" ".join(command)+"\n").encode())
        out.flush()
        code = subprocess.run(command, stdout=out, stderr=subprocess.STDOUT, cwd=ROOT).returncode
    output = log.read_text(encoding="utf-8", errors="replace")
    passed = sum(int(n) for n in re.findall(r"test result: ok\. (\d+) passed", output))
    return dict(exit=code, passed=passed)


def gates():
    dest = OUT/"gates"
    dest.mkdir(exist_ok=True)
    results = {}
    for label, args in GATES:
        results[label] = run_gate(args, dest/f"{label}.log")
        print(label, results[label], flush=True)
        (dest/"results.json").write_text(json.dumps(results, indent=2)+"\n", encoding="utf-8")
    assert all(r["exit"] == 0 for r in results.values())


def performance():
    dest = OUT/"performance"
    dest.mkdir(exist_ok=True)
    log = dest/"reducer.log"
    result = run_gate(["test", *LOCKED, "--release", "-p", ENGINE, "--all-features", "--lib",
                       "reducer_measurements", "--", "--ignored", "--nocapture"], log)
    assert result == {"exit": 0, "passed": 1}, result
    lines = [line.removeprefix("input-bench,") for line in log.read_text(encoding="utf-8").splitlines()
             if line.startswith("input-bench,")]
    assert len(lines) == 41
    (dest/"reducer.csv").write_text("\n".join(lines)+"\n", encoding="utf-8")


def replay():
    import physics_ccd_scalability as previous

    previous.BASE, previous.EVIDENCE = BASELINE, OUT
    previous.regressions(CANDIDATE, False)
    replay_dir = OUT/"replay"
    for mode in ("legacy", "causal"):
        expected = None
        for label, directory in (("baseline", BASELINE), ("candidate", CANDIDATE)):
            raw, data, metrics = run(directory/"physics_performance.exe", ["scalability", mode])
            write(replay_dir, f"scalability-{mode}-{label}", data, raw, metrics)
            replay_rows = [{k: v for k, v in row.items() if k != "step_ns"} for row in data]
            if expected is None:
                expected = replay_rows
            assert len(data) == 546 and expected == replay_rows
    for mode in ("solver", "both"):
        expected = None
        for label, directory in (("baseline", BASELINE), ("candidate", CANDIDATE)):
            raw, data, metrics = run(directory/"physics_parallel_solver.exe",
                                     ["rotors",512,1,60,16,64,8,mode])
            write(replay_dir, f"parallel-{mode}-{label}", data, raw, metrics)
            replay_rows = [tuple(r[k] for k in ("commit", "digest", "outcome", "impacts",
                                               "angular_samples", "batches", "ccd_work")) for r in data]
            if expected is None:
                expected = replay_rows
            assert expected == replay_rows


def rendering():
    dest = OUT/"presentation"
    dest.mkdir(exist_ok=True)
    both = [("baseline", BASELINE/"gamorama5000-sandbox.exe"),
            ("candidate", CANDIDATE.parent/"gamorama5000-sandbox.exe")]
    raw = []
    for trial in range(3):
        for label, executable in (both if trial % 2 == 0 else reversed(both)):
            command = [str(executable), "--presentation-lab", "--measure", "--dense",
                       "--fixed", "--separate", "--redraw-hz", "120"]
            path = dest/f"{label}-{trial}.log"
            with path.open("wb") as log:
                with subprocess.Popen(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT) as proc:
                    assert proc.wait(timeout=24) == 0, command
                    metrics = windows_metrics(proc)
            records = [line.split("|") for line in path.read_text(encoding="utf-8").splitlines()]
            measured = [x for x in records if x[0] in ("update", "render") and int(x[1]) >= 2_000_000_000]
            updates = [int(x[2]) for x in measured if x[0] == "update"]
            presented = [int(x[1]) for x in measured if x[0] == "render" and x[2] == "true"]
            assert len(updates) >= 90 and len(presented) >= 90, (command, len(updates), len(presented))
            periods = [b-a for a,b in zip(presented, presented[1:])]
            raw.append(dict(build=label, trial=trial, command=command, process=metrics,
                            updates=len(updates), presented=len(presented),
                            callback_ns=distributions(updates), present_intervals_ns=distributions(periods)))
            print(label, trial, len(presented), flush=True)
    (dest/"summary.json").write_text(json.dumps(raw, indent=2) + "\n", encoding="utf-8")


def report():
    def read(path):
        return json.loads((OUT/path).read_bytes())

    def digest(path):
        with path.open("rb") as stream:
            return file_digest(stream, "sha256").hexdigest()

    gates = read("gates/results.json")
    assert len(gates) == len(GATES) and all(r["exit"] == 0 for r in gates.values())
    baseline_data = (OUT/"baseline/binaries.csv").read_bytes()
    encoding = "utf-16" if baseline_data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    pinned = list(csv.DictReader(baseline_data.decode(encoding).splitlines()))
    assert all(r["Hash"].lower() == digest(ROOT/r["Path"]) for r in pinned)
    native = read("native/checks.json")
    assert digest(ROOT/native["command"][0]) == native["binary_sha256"]
    for name, shot in native["screenshots"].items():
        assert digest(OUT/"native"/f"{name}.png") == shot["sha256"]
    rotor = read("native/rotor-fit.json")
    assert rotor["binary_sha256"] == native["binary_sha256"]
    assert digest(OUT/"native/rotor-fit.png") == rotor["screenshot"]["sha256"]
    focus_dir = Path("focus-validation") if (OUT/"focus-validation/checks.json").is_file() else Path("native")
    focus = read(focus_dir/"checks.json")
    assert focus["binary_sha256"] == native["binary_sha256"]
    for name, shot in focus["screenshots"].items():
        assert digest(OUT/focus_dir/f"{name}.png") == shot["sha256"]
    focus_trace = (OUT/focus_dir/"input.log").read_text(encoding="utf-8")
    assert 'TextCommitted("Y")' in focus_trace
    assert focus_trace.count("utf16,malformed=1") == 2
    assert any("button: Left, pressed: false" in line and
               ("origin: CaptureLost" in line or "origin: FocusLost" in line)
               for line in focus_trace.splitlines())
    replay = read("replay/summary.json")
    assert all(record["byte_identical"] for record in replay.values())
    stress = read("native/stress.json")
    presentation = read("presentation/summary.json")
    assert len(presentation) == 6
    clipboard = None
    for label in ("private-clipboard", "interactive-clipboard"):
        evidence = OUT/"native"/f"{label}.json"
        if evidence.is_file():
            clipboard = read(evidence.relative_to(OUT))
            assert clipboard["exit"] == 0
            assert digest(ROOT/clipboard["command"][0]) == clipboard["binary_sha256"]
            break
    clipboard_summary = (
        "The native release fixture passed Unicode and empty round trips, invalid text, "
        "unsupported format, contention, survival after writer destruction, and cleanup. "
        "A second test window's clipboard write confirmed that a stale generation cannot "
        "be read, overwritten, or cleared by the original fixture."
        if clipboard else
        "Windows denied private window station creation. The live clipboard round trip "
        "awaits the owner's confirmation that the interactive clipboard is ready."
    )

    performance = {}
    with (OUT/"performance/reducer.csv").open() as stream:
        for r in csv.DictReader(stream):
            performance.setdefault(r["case"], []).append(r)
    lines = ["# Native input measurements and verification", "",
             "The input and lifecycle implementation and its Windows bridge ran in the release laboratory.", "",
             "## Input reducer", "",
             "Five release trials of 4,096 updates each. No native messages, rendering, or physics run in these loops.",
             "", "| Case | Median ns/update | Trial range ns/update | Max retained | Reserved events |",
             "| --- | ---: | ---: | ---: | ---: |"]
    for name, trials in performance.items():
        times = [int(r["loop_ns"])/int(r["updates"]) for r in trials]
        high = max(int(r["high_water"]) for r in trials)
        slots = max(int(r["reserved"]) for r in trials)
        lines.append(f"| {name} | {median(times):.1f} | {min(times):.1f}–{max(times):.1f} | {high} | {slots} |")
    lines.extend(["", "## Release native delivery", "",
        "The tool sent controlled events through the Windows message loop, with physics paused during stress phases. Trace CPU measurements include application-side formatting. The observation bound also includes sender duration, scheduling, and trace polling.",
        "", "| Phase | Inputs posted | Events retained in reporting windows | Dropped | Batch high | Max update interval ms |",
        "| --- | ---: | ---: | ---: | ---: | ---: |"])
    for phase in stress["runs"]:
        rows = [dict(x.split("=", 1) for x in line.split(",")[2:]) for line in phase["windows"]]
        count = sum(int(r["events"]) for r in rows)
        drops = sum(int(r["dropped"]) for r in rows)
        high = max(int(r["high"]) for r in rows)
        assert high <= 256 and all(int(r["capacity"]) <= 256 for r in rows)
        if phase["name"] != "idle":
            assert all(r["paused"] == "true" for r in rows)
        if phase["name"] == "wheel":
            assert count == phase["posted"] and drops == 0
        if phase["name"] == "wheel_overflow":
            assert count + drops == phase["posted"] and drops > 0
        elapsed = max(int(r["max_update_interval_ns"]) for r in rows) / 1e6
        lines.append(f"| {phase['name']} | {phase.get('posted', 0)} | {count} | {drops} | {high} | {elapsed:.3f} |")
    lines.extend(["", "Pointer input coalesces both in the native backend and in the engine's consecutive-motion batches. The regular wheel phase delivered all 128 fractional events. The queue burst and reported drops are shown above.", "",
        "## Existing rendering comparison", "",
        "Three alternating native release trials per build ran the original dense, fixed, separate-redraw fixture with a 120 Hz request. The first two seconds were excluded.",
        "", "| Build | Trial | Successful presents | Update callback median ms | Present interval P95 ms |",
        "| --- | ---: | ---: | ---: | ---: |"])
    for s in presentation:
        lines.append(f"| {s['build']} | {s['trial']} | {s['presented']} | "
                     f"{s['callback_ns']['median']/1e6:.4f} | {s['present_intervals_ns']['p95']/1e6:.3f} |")
    lines.extend(["", "## Preservation and gaps", "",
        f"All {len(gates)} Cargo gates passed, including {gates['workspace-all']['passed']} all-feature tests and doctests. "
        "The pinned reference replay laboratories matched byte for byte and both 182-case CCD matrices matched outside timing. "
        "Parallel solver fixtures matched in solver-only and combined geometry modes.",
        "", "The lab exercised separate and grouped UTF-16 units, malformed recovery, exact wheel locations, key repeat, modifiers, focus loss while a key was held, captured motion outside the client, programmatic release, activation, window resize and minimize, deferred repeated close, cancellation and graceful exit. "
        "The follow-up native run verified a released drag on focus loss and that an unmatched UTF-16 half did not carry into restored text entry. "
        "The native Rust fixtures verified actual capture theft and repeated subclass installation and removal on owned HWNDs.",
        "", clipboard_summary,
        "", "IME candidate selection, physical keyboards and trackpads, and mixed-DPI monitors require the owner smoke test."])
    (OUT/"comparison.md").write_text("\n".join(lines)+"\n", encoding="utf-8")
    verification = dict(gates=gates, baseline_binaries=len(pinned), replay=replay,
                        native_screenshots=len(native["screenshots"])+1,
                        additional_focus_screenshots=len(focus["screenshots"]) if focus_dir != Path("native") else 0,
                        native_binary_sha256=native["binary_sha256"],
                        presentation_trials=len(presentation), native_clipboard=clipboard,
                        validation_status="passed" if clipboard else "pending native clipboard round trip")
    (OUT/"verification.json").write_text(json.dumps(verification, indent=2)+"\n", encoding="utf-8")
    print(verification["validation_status"])


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("gates", "performance", "replay", "rendering", "report"))
    args = parser.parse_args()
    globals()[args.phase]()
