"""Re-run each release replay and the unchanged 011F.2 lifecycle tests."""

import argparse
import os
from pathlib import Path
import re

from run import ROOT, TARGET, TEMP, digest_rows, run, write


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--campaign", default="trial")
    parser.add_argument("--work", default="trial")
    parser.add_argument("--out", default="repeat")
    args = parser.parse_args()
    source = (ROOT / args.campaign).resolve()
    work = (TEMP / args.work).resolve()
    out = (ROOT / args.out).resolve()
    assert source.is_relative_to(ROOT) and work.is_relative_to(TEMP) and out.is_relative_to(ROOT)
    out.mkdir(parents=True, exist_ok=False)
    os.environ["CARGO_TARGET_DIR"] = str(TARGET)
    cargo_home = Path("target/011d2a2/cargo-home")
    if cargo_home.is_dir():
        os.environ["CARGO_HOME"] = str(cargo_home.resolve())
    ledger = {}
    for mode in "ABCDE":
        dest = out / mode
        dest.mkdir()
        exe = work / f"{mode}-plain.exe"
        run([str(exe), "research_matrix", "--nocapture", "--test-threads=1"], dest / "repeat.log",
            {"CONTACT_MATRIX": str(dest)})
        actual = digest_rows(dest / "matrix.psv")
        assert actual == digest_rows(source / f"{mode}-plain" / "matrix.psv")
        lifecycle = ["cargo", "test", "--manifest-path", str(work / f"{mode}-plain" / "Cargo.toml"),
                     "--locked", "--offline", "--release", "-p", "gamorama5000-sandbox", "--features",
                     "text", "corrected_scene_runs_240_admitted_seconds_with_and_without_history",
                     "--", "--nocapture"]
        output, rc = run(lifecycle, dest / "lifecycle.log", required=False)
        culls = re.findall(r"corrected (\d+) Hz: admitted 240s, cull at tick (\d+), committed (\d+)", output)
        ledger[mode] = {"matched_scenario_digests": len(actual), "lifecycle_exit": rc,
                        "lifecycle": [{"solver_hz": int(hz), "removed_at": int(at), "committed": int(end)}
                                      for hz, at, end in culls]}
        write(out / "verification.json", ledger)
        print(mode, ledger[mode], flush=True)


if __name__ == "__main__":
    main()
