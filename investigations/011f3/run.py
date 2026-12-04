"""Run isolated release builds, physics regressions, matrix and benchmarks."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
from zipfile import ZipFile

from install import install, install_legacy_driver

BASE = "e2cbceba04e75590ee71af93ac335c1ae6562103"
ROOT = Path("evidence/011f3").resolve()
TEMP = Path("target/011f3").resolve()
TARGET = Path("target/011d2a2/build").resolve()


def write(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def run(command, log, extra=None, *, required=True):
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            env=os.environ | (extra or {}))
    output = result.stdout.decode("utf-8", errors="replace")
    log.write_text(subprocess.list2cmdline(command) + "\n" + output +
                   f"\nexit={result.returncode}\n", encoding="utf-8")
    if required and result.returncode:
        print(output[-7500:], flush=True)
        result.check_returncode()
    return output, result.returncode


def extract(folder):
    archive = TEMP / "base.zip"
    if not archive.exists():
        subprocess.run(["git", "archive", "--format=zip", f"--output={archive}", BASE], check=True)
    assert not folder.exists(), folder
    with ZipFile(archive) as file:
        file.extractall(folder)


def setup(mode, trace, work, results):
    variant = work / (mode + ("-trace" if trace else "-plain"))
    extract(variant)
    install(variant, mode, trace)
    out = results / variant.name
    out.mkdir()
    cmd = ["cargo", "test", "--manifest-path", str(variant / "Cargo.toml"), "--locked", "--offline",
           "--release", "-p", "gamorama5000-engine", "--no-default-features", "--features", "profiling",
           "--lib", "--no-run", "--message-format", "json-render-diagnostics"]
    p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    diagnostics = []
    tests = []
    for line in p.stdout.decode("utf-8", errors="replace").splitlines():
        item = json.loads(line)
        if item["reason"] == "compiler-message":
            diagnostics.append(item["message"]["rendered"])
        if item["reason"] == "compiler-artifact" and item.get("profile", {}).get("test") and item.get("executable"):
            tests.append(item["executable"])
    message = p.stderr.decode("utf-8", errors="replace") + "".join(diagnostics)
    (out / "build.log").write_text(subprocess.list2cmdline(cmd) + "\n" + message +
                                   f"\nexit={p.returncode}\n", encoding="utf-8")
    if p.returncode:
        print(message, flush=True)
        p.check_returncode()
    assert len(tests) == 1, tests
    binary = work / (variant.name + ".exe")
    shutil.copyfile(tests[0], binary)
    print(f"Built {variant.name}", flush=True)
    return binary, out, variant


def digest_rows(path):
    return {cols[1]: (cols[6], cols[7], cols[-1]) for line in path.read_text().splitlines()
            if (cols := line.split("|"))[0] == "case" and not cols[2].startswith("perf_")}


def legacy(variant, out):
    install_legacy_driver(variant)
    command = ["cargo", "build", "--manifest-path", str(variant / "Cargo.toml"), "--locked",
               "--offline", "--release", "-p", "gamorama5000-benchmark", "--example", "resting_diagnostic"]
    run(command, out / "baseline-build.log")
    binary = str(TARGET / "release/examples/resting_diagnostic.exe")
    for suffix in ["headless", "headless-long"]:
        ledger = json.loads(Path(f"evidence/011f1/{suffix}/runs.json").read_bytes())
        for case in ledger["cases"]:
            if case["fixture"] not in ["public", "long-public"]:
                continue
            cmd = [binary, str(case["hz"]), str(case["restitution"]), str(case["seconds"]),
                   "native60", "true", "true", "-"]
            name = f"baseline-{case['hz']}-{case['restitution']}-{case['seconds']}.log"
            output, _ = run(cmd, out / name)
            assert re.search(r"\bdigest=([0-9a-f]+)", output).group(1) == case["digest"], case


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work", default="experiment")
    parser.add_argument("--evidence", default="campaign")
    parser.add_argument("--modes", nargs="+", choices=list("ABCDE"), default=list("ABCDE"))
    args = parser.parse_args()
    work = (TEMP / args.work).resolve()
    results = (ROOT / args.evidence).resolve()
    assert work.is_relative_to(TEMP) and results.is_relative_to(ROOT)
    work.mkdir(parents=True, exist_ok=False)
    results.mkdir(parents=True, exist_ok=False)
    os.environ["CARGO_TARGET_DIR"] = str(TARGET)
    if Path("target/011d2a2/cargo-home").exists():
        os.environ["CARGO_HOME"] = str(Path("target/011d2a2/cargo-home").resolve())
    completed = {}
    for mode in args.modes:
        data = {}
        for trace in (False, True):
            exe, out, variant = setup(mode, trace, work, results)
            run([str(exe), "research_matrix", "--nocapture", "--test-threads=1"],
                out / "matrix.log", {"CONTACT_MATRIX": str(out)})
            case_digests = digest_rows(out / "matrix.psv")
            assert len(case_digests) == 50
            data["trace" if trace else "plain"] = case_digests
            if mode == "A":
                legacy(variant, out)
            if not trace:
                output, rc = run([str(exe), "physics::", "--nocapture", "--test-threads=1"],
                                 out / "regressions.log", required=False)
                data["regression_exit"] = rc
                data["regression_summary"] = [line for line in output.splitlines() if line.startswith("test result:")]
                data["binary_sha256"] = hashlib.sha256(exe.read_bytes()).hexdigest()
        assert data["plain"] == data["trace"], [key for key in data["plain"] if data["plain"][key] != data["trace"][key]]
        completed[mode] = data
        write(results / "matrix-verification.json", completed)
        print(f"{mode} matched 50 state digests. Regression exit {data['regression_exit']}.", flush=True)
    for round_number in range(3):
        modes = args.modes[round_number:] + args.modes[:round_number]
        for mode in modes:
            out = results / (mode + "-plain")
            exe = work / (mode + "-plain.exe")
            run([str(exe), "research_performance", "--nocapture", "--test-threads=1"],
                out / f"performance-{round_number}.log",
                {"CONTACT_PERF": str(out / f"performance-{round_number}.csv")})
        print(f"Finished performance round {round_number + 1}.", flush=True)


if __name__ == "__main__":
    main()
