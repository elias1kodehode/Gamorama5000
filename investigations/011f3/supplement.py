"""Run fixed startup perturbations, long 30 Hz and fallback dispatch checks."""

import argparse
import os
from pathlib import Path

from run import ROOT, TARGET, TEMP, run, setup, write


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--work", default="supplement")
    ap.add_argument("--evidence", default="supplement")
    args = ap.parse_args()
    work = (TEMP / args.work).resolve()
    evidence = (ROOT / args.evidence).resolve()
    assert work.is_relative_to(TEMP) and evidence.is_relative_to(ROOT)
    work.mkdir(parents=True, exist_ok=False)
    evidence.mkdir(parents=True, exist_ok=False)
    os.environ["CARGO_TARGET_DIR"] = str(TARGET)
    cache = Path("target/011d2a2/cargo-home")
    if cache.is_dir():
        os.environ["CARGO_HOME"] = str(cache.resolve())
    results = {}
    for mode in "ABCDE":
        exe, out, _ = setup(mode, True, work, evidence)
        run([str(exe), "research_sensitivity_and_benchmark_counters", "--nocapture", "--test-threads=1"],
            out / "supplement.log", {"CONTACT_EXTRA": str(out)})
        if mode in "CD":
            output, _ = run([str(exe), "forced_reject_dispatches", "--nocapture", "--test-threads=1"],
                            out / "fallback-dispatch.log")
            assert "1 passed" in output
        results[mode] = {"exit": 0, "fallback_dispatch_checked": mode in "CD"}
    write(evidence / "checks.json", results)


if __name__ == "__main__":
    main()
