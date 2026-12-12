"""Run the full Cargo validation matrix and preserve every command and log."""

import json
import re
import subprocess

from physics_parallel_solver import OUT, ROOT

TARGET = "target/physics-rotational-ccd/candidate-build"
LOCKED = ["--offline", "--locked", "--target-dir", TARGET]
TARGETS = ["--workspace", "--all-targets"]
ENGINE = "gamorama5000-engine"
INTEGRATIONS = ("physics_geometry_regression", "physics_stability", "physics_sensors_snapshots",
                "physics_transactions", "physics_angular_queries", "physics_ccd_scalability",
                "physics_prediction_executor")


def main():
    out = OUT / "gates"
    out.mkdir(exist_ok=True)
    gates = [
        ("format", ["fmt", "--all", "--", "--check"]),
        ("check", ["check", *LOCKED, *TARGETS, "--all-features"]),
        ("clippy-all", ["clippy", *LOCKED, *TARGETS, "--all-features", "--", "-D", "warnings"]),
        ("clippy-none", ["clippy", *LOCKED, *TARGETS, "--no-default-features", "--", "-D", "warnings"]),
        ("workspace-all", ["test", *LOCKED, "--workspace", "--all-features"]),
        ("workspace-default", ["test", *LOCKED, "--workspace"]),
        ("workspace-none", ["test", *LOCKED, "--workspace", "--no-default-features"]),
        ("engine-headless", ["test", *LOCKED, "-p", ENGINE, "--no-default-features"]),
        ("release-physics", ["test", *LOCKED, "--release", "-p", ENGINE, "--all-features",
                             *(arg for ident in INTEGRATIONS for arg in ("--test", ident))]),
        ("release-ccd", ["test", *LOCKED, "--release", "-p", ENGINE, "--all-features",
                         "--lib", "physics::simulation::ccd"]),
        ("release-islands", ["test", *LOCKED, "--release", "-p", ENGINE, "--all-features",
                             "--lib", "physics::simulation::islands"]),
        ("build-debug", ["build", *LOCKED, *TARGETS, "--all-features"]),
        ("build-release", ["build", *LOCKED, *TARGETS, "--all-features", "--release"]),
    ]
    data = {}
    for label, args in gates:
        command = ["cargo", *args]
        path = out / f"{label}.log"
        with path.open("wb") as stream:
            stream.write((" ".join(command) + "\n").encode())
            stream.flush()
            code = subprocess.run(command, stdout=stream, stderr=subprocess.STDOUT,
                                  cwd=ROOT).returncode
        passed = sum(map(int, re.findall(r"test result: ok\. (\d+) passed",
                                        path.read_text(encoding="utf-8", errors="replace"))))
        data[label] = {"exit": code, "passed": passed}
        (out/"results.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        print(label, code, passed, flush=True)
    raise SystemExit(any(r["exit"] for r in data.values()))


if __name__ == "__main__":
    main()
