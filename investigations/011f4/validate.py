"""Record supported workspace checks and compare the known text-only diagnostics."""

import json
import re
import shlex
import subprocess
import sys

from run import ROOT, cargo_env, save

CHECKS = {
    "format": "cargo fmt --all -- --check",
    "diagnostic-format": "rustfmt --edition 2024 --check investigations/011f4/workloads.rs investigations/011f4/profile.rs investigations/011f4/measure.rs",
    "focused": "cargo test --locked --offline -p gamorama5000-engine --no-default-features --lib support_restitution -- --nocapture",
    "physics": "cargo test --locked --offline -p gamorama5000-engine --no-default-features --lib physics::",
    "runtime": "cargo test --locked --offline -p gamorama5000-engine --no-default-features --lib physics::runtime::",
    "lifecycle": "cargo test --locked --offline --release -p gamorama5000-sandbox --features text,profiling interpolation_demo::tests:: -- --nocapture",
    "all-check": "cargo check --locked --offline --workspace --all-features --all-targets",
    "minimal-check": "cargo check --locked --offline --workspace --no-default-features --all-targets",
    "all-tests": "cargo test --locked --offline --workspace --all-features",
    "minimal-tests": "cargo test --locked --offline --workspace --no-default-features",
    "default-tests": "cargo test --locked --offline --workspace",
    "text-tests": "cargo test --locked --offline -p gamorama5000-sandbox --no-default-features --features text",
    "all-clippy": "cargo clippy --locked --offline --workspace --all-features --all-targets -- -D warnings",
    "minimal-clippy": "cargo clippy --locked --offline --workspace --no-default-features --all-targets -- -D warnings",
    "native-clippy": "cargo clippy --locked --offline -p gamorama5000-sandbox --no-default-features --features text,profiling --all-targets -- -D warnings",
    "text-clippy": "cargo clippy --locked --offline -p gamorama5000-sandbox --no-default-features --features text --all-targets -- -D warnings",
    "diff": "git -c core.safecrlf=false diff --check",
}


def errors(text):
    return [line for line in text.splitlines() if line.startswith("error: ") and "could not compile" not in line]


def main():
    cargo_env()
    logs = ROOT / "checks"
    logs.mkdir(exist_ok=True)
    path = ROOT / "validation.json"
    results = json.loads(path.read_bytes()) if path.exists() else {}
    failed = []
    for name in sys.argv[1:] or CHECKS:
        command = CHECKS[name]
        run = subprocess.run(shlex.split(command), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        text = run.stdout.decode("utf-8", errors="replace")
        (logs / f"{name}.log").write_text(f"{command}\n{text}\nexit={run.returncode}\n", encoding="utf-8")
        counts = re.findall(r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;", text)
        result = {"command": command, "exit": run.returncode}
        for i, key in enumerate(("passed", "failed", "ignored")):
            if counts:
                result[key] = sum(int(row[i]) for row in counts)
        if name == "text-clippy":
            prior = ROOT.parent / "011f2/checks/text-clippy.log"
            known = errors(prior.read_text(encoding="utf-8"))
            result["matches_known_diagnostics"] = run.returncode != 0 and len(known) == 2 and errors(text) == known
            result["diagnostics"] = errors(text)
            if not result["matches_known_diagnostics"]:
                failed.append(name)
        elif run.returncode:
            failed.append(name)
            print(text[-4000:], flush=True)
        results[name] = result
        save(path, results)
        print(name, run.returncode, result.get("passed", ""), flush=True)
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
