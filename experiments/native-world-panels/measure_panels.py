"""Measure equivalent-sized CPU preparation and compact native panel workloads."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "native-presentation-lab"))
from measure import analyze, stats

CASES = {
    "direct-full": [], "direct-separate": ["--separate"],
    "world-fixed-separate": ["--fixed", "--separate"], "world-fixed-full": ["--fixed"],
}
COMMAND = "cargo test --locked --offline --release -p gamorama5000-engine --no-default-features --lib panel_preparation_cpu_comparison -- --ignored --nocapture --test-threads=1".split()
ENV = os.environ | {"CARGO_INCREMENTAL": "0", "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": "0"}


def summary(path):
    values = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if "panel_cpu|" in line:
            kind, number, explicit, operations, duration = line.split("panel_cpu|", 1)[1].split("|")
            values.setdefault(f"{kind}-{'explicit' if explicit == 'true' else 'default'}", []).append(
                dict(round=int(number), iterations=int(operations), elapsed_ns=int(duration), ns_per_attempt=int(duration) / int(operations)))
    assert len(values) == 4 and all(len(rows) == 10 for rows in values.values())
    return {mode: dict(rounds=rows, ns_per_attempt=stats(r["ns_per_attempt"] for r in rows)) for mode, rows in values.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--verify-existing", action="store_true")
    args = parser.parse_args()
    if not args.verify_existing:
        args.out.mkdir(parents=True, exist_ok=False)
    cpu = args.out / "cpu-preparation.log"
    if not args.verify_existing:
        with cpu.open("wb") as sink:
            sink.write((" ".join(COMMAND) + "\n").encode())
            sink.flush()
            result = subprocess.run(COMMAND, stdout=sink, stderr=subprocess.STDOUT, env=ENV)
            sink.write(f"\nexit={result.returncode}\n".encode())
            result.check_returncode()
    measured = {}
    for name, flags in CASES.items():
        log = args.out / (name + ".log")
        command = [str(args.binary.resolve()), "--presentation-lab", "--measure", "--redraw-hz", "120", *flags]
        if not args.verify_existing:
            with log.open("wb") as sink:
                subprocess.run(command, stdout=sink, stderr=subprocess.STDOUT, timeout=25, check=True)
        observed = analyze(log, name)
        assert observed["native_interrupts"] == 0
        extent = [515 * 4 / 3, 515] if "--separate" in flags else [760 * 4 / 3, 760]
        measured[name] = observed | dict(command=command, expected_content_px=extent, same_scene=True)
        print(name, observed["presents"], flush=True)
    (args.out / "summary.json").write_text(json.dumps(dict(preparation=summary(cpu), native=measured), indent=2) + "\n",
                                           encoding="utf-8")


if __name__ == "__main__":
    main()
