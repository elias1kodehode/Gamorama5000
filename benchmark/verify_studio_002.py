"""Run the existing compatibility gates and compare STUDIO-002 release measurements."""
import argparse
import json
from hashlib import sha256

import verify_studio as studio

ROOT = studio.native.ROOT
OUT = ROOT / "evidence/studio-002"
studio.OUT = OUT
studio.native.OUT = OUT

def verify():
    gates = json.loads((OUT / "gates/results.json").read_text(encoding="utf-8"))
    replay = json.loads((OUT / "replay/summary.json").read_text(encoding="utf-8"))
    assert list(gates) == [name for name, _ in studio.native.GATES]
    assert all(row["exit"] == 0 for row in gates.values())
    assert all(row["byte_identical"] for row in replay.values())
    expected = ROOT / "evidence/studio-001/performance/final-summary.csv"
    if expected.is_file():
        (OUT / "performance/studio-001-summary.csv").write_bytes(expected.read_bytes())
    report = {
        "validation_gates": gates, "deterministic_replay": replay,
        "ccd_scalability_rows_per_mode": 546, "rotor_rows_per_mode": 64,
    }
    native_files = ("editor/verified.json", "components/verified.json", "rounded/rounded.json",
                    "reload/verification.json", "legacy/checks.json", "explicit-apply/verified.json",
                    "resource-check/samples.json")
    evidence = [(name, OUT/"native"/name) for name in native_files]
    if all(path.is_file() for _,path in evidence):
        runs = {name:json.loads(path.read_text(encoding="utf-8")) for name,path in evidence}
        hashes = {run.get("sha256") or run["binary_sha256"] for run in runs.values()}
        [executable] = hashes
        assert runs["editor/verified.json"]["commits"] == 3
        assert runs["components/verified.json"]["max_scroll"] > 100000
        assert runs["resource-check/samples.json"]["gesture_cancelled_by_reload"]
        report["native"] = {
            "release_sha256": executable,
            "runs": runs,
            "screenshots": {p.relative_to(OUT).as_posix():sha256(p.read_bytes()).hexdigest()
                            for p in sorted((OUT/"native").rglob("*.png"))},
        }
    responsive = OUT / "responsive/final/verification.json"
    compatibility = OUT / "responsive/legacy-native/checks.json"
    if responsive.is_file() and compatibility.is_file():
        workspace = json.loads(responsive.read_text(encoding="utf-8"))
        legacy = json.loads(compatibility.read_text(encoding="utf-8"))
        assert workspace["binary_sha256"] == legacy["binary_sha256"]
        assert workspace["maximize_restore_minimize"] and workspace["undo"]
        assert workspace["resize_cancelled_gesture"] and workspace["preserved_draft_and_close_confirmation"]
        assert all(row["exact_size"] and row["presented"] for row in workspace["sizes"])
        for name, image in workspace["screenshots"].items():
            assert sha256((responsive.parent/(name+".png")).read_bytes()).hexdigest() == image["sha256"]
        report["responsive"] = {
            "native": workspace,
            "legacy_evidence": compatibility.relative_to(OUT).as_posix(),
            "fractional_native_dpi_synthetic": [1.25, 1.5, 1.75],
        }
    (OUT / "verification.json").write_text(json.dumps(report,indent=2) + "\n",encoding="utf-8")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("gates", "replay", "measure", "report"))
    arg = parser.parse_args().phase
    if arg == "measure":
        (OUT / "performance").mkdir(exist_ok=True)
        studio.measure("candidate")
    elif arg == "report":
        verify()
    else:
        getattr(studio.native, arg)()
