"""Run the 011G laboratory and workspace regression matrix with one target tree."""

import csv
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path("evidence/011g")
BASE = "e0b430d2123a6ed2df34b6c454eebaf115d6c062"
ENV = os.environ | {"CARGO_INCREMENTAL": "0", "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": "0"}
LOCKED = "--locked --offline"
SANDBOX = "-p gamorama5000-sandbox --no-default-features"
ENGINE = "-p gamorama5000-engine --lib"
STRICT = "--all-targets -- -D warnings"
CHECKS = {
    "format": "cargo fmt --all -- --check",
    "focused": f"cargo test {LOCKED} {SANDBOX} --features text,profiling presentation_lab::",
    "physics": f"cargo test {LOCKED} {ENGINE} physics::",
    "runtime": f"cargo test {LOCKED} {ENGINE} physics::runtime::",
    "presentation": f"cargo test {LOCKED} {ENGINE} --features text,profiling presentation::",
    "viewport": f"cargo test {LOCKED} {ENGINE} viewport::",
    "text": f"cargo test {LOCKED} {ENGINE} --features text,profiling text::",
    "ui": f"cargo test {LOCKED} {ENGINE} --features text ui::",
    "workspace-default": f"cargo test {LOCKED} --workspace",
    "workspace-minimal": f"cargo test {LOCKED} --workspace --no-default-features",
    "workspace-all": f"cargo test {LOCKED} --workspace --all-features",
    "text-only-tests": f"cargo test {LOCKED} {SANDBOX} --features text",
    "text-profile-tests": f"cargo test {LOCKED} {SANDBOX} --features text,profiling",
    "check-minimal": f"cargo check {LOCKED} --workspace --no-default-features --all-targets",
    "check-all": f"cargo check {LOCKED} --workspace --all-features --all-targets",
    "clippy-default": f"cargo clippy {LOCKED} --workspace {STRICT}",
    "clippy-all": f"cargo clippy {LOCKED} --workspace --all-features {STRICT}",
    "clippy-minimal": f"cargo clippy {LOCKED} --workspace --no-default-features {STRICT}",
    "clippy-text-only": f"cargo clippy {LOCKED} {SANDBOX} --features text {STRICT}",
    "clippy-text-profile": f"cargo clippy {LOCKED} {SANDBOX} --features text,profiling {STRICT}",
    "diff": "git -c core.safecrlf=false diff --check",
}


def save(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def verify_dependencies():
    protected = ["Cargo.toml", "Cargo.lock", "**/Cargo.toml", ".gitignore", "third_party",
                 "docs/DEPENDENCY_INVENTORY.csv", "docs/DEPENDENCY_LICENSING.md"]
    diff = ["git", "diff", "--exit-code", BASE, "--", *protected]
    subprocess.run(diff, check=True)
    earlier = json.loads(Path("evidence/011f/final-dependencies.json").read_bytes())
    for name, field in [("Cargo.lock", "lock_sha256"), ("docs/DEPENDENCY_INVENTORY.csv", "inventory_sha256")]:
        assert hashlib.sha256(Path(name).read_bytes()).hexdigest() == earlier[field]
    with Path("docs/DEPENDENCY_INVENTORY.csv").open(encoding="utf-8", newline="") as f:
        assert len(list(csv.DictReader(f))) == earlier["records"] == 305
    data = json.loads(subprocess.check_output(earlier["command"], env=ENV))
    reviewed = json.loads(Path("evidence/011d2a2/licensing/metadata-full.json").read_bytes())
    sandbox = next(n for n in data["resolve"]["nodes"] if "#gamorama5000-sandbox@" in n["id"] or
                   n["id"].endswith("/sandbox#0.1.0"))
    sandbox["features"].remove("text")
    assert data["resolve"] == reviewed["resolve"]
    identity = lambda p: (p["id"], p["name"], p["version"], p["source"], p["license"])
    assert list(map(identity, data["packages"])) == list(map(identity, reviewed["packages"]))
    save(ROOT / "dependencies.json", {"baseline": BASE, "metadata_command": earlier["command"],
         "protected_diff_command": diff, "inventory_sha256": earlier["inventory_sha256"], "lock_sha256": earlier["lock_sha256"],
         "inventory_entries": 305, "matches_reviewed_resolution_and_package_records": True})


def main():
    logs = ROOT / "checks"
    logs.mkdir(parents=True, exist_ok=True)
    path = ROOT / "validation.json"
    results = json.loads(path.read_bytes()) if path.exists() else {}
    names = sys.argv[1:] or [*CHECKS, "dependencies"]
    failures = []
    for name in names:
        if name == "dependencies":
            verify_dependencies()
            print("dependencies 0", flush=True)
            continue
        command = CHECKS[name]
        result = subprocess.run(command.split(), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV)
        out = result.stdout.decode("utf-8", errors="replace")
        (logs / f"{name}.log").write_text(f"{command}\n{out}\nexit={result.returncode}\n", encoding="utf-8")
        counts = re.findall(r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;", out)
        row = {"command": command, "exit": result.returncode}
        if counts:
            row.update({label: sum(int(c[index]) for c in counts) for index, label in enumerate(("passed", "failed", "ignored"))})
        results[name] = row
        save(path, results)
        print(name, result.returncode, row.get("passed", ""), flush=True)
        if result.returncode:
            print(out[-3500:], flush=True)
            failures.append(name)
    sys.exit(bool(failures))


if __name__ == "__main__":
    main()
