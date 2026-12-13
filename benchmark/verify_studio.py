"""Release Studio experiments and established engine regression gates."""
import argparse
import csv
import json
import os
from statistics import median, quantiles
import subprocess

import verify_native_input as native

OUT = native.ROOT/"evidence/studio-001"
native.OUT = OUT

def measure(name):
    dest = OUT/"performance"
    dest.mkdir(exist_ok=True)
    command = ["cargo","test",*native.LOCKED,"--release","-p",native.ENGINE,"--all-features","--lib","style_and_layout_release_measurements","--","--nocapture"]
    proc = subprocess.run(command,cwd=native.ROOT,env=dict(os.environ,GAMORAMA_UI_MEASURE="1"),stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
    (dest/f"{name}.log").write_bytes(proc.stdout)
    proc.check_returncode()
    groups={}
    with (dest/f"{name}.csv").open("w",newline="") as file:
        writer=csv.writer(file)
        writer.writerow(["count","stage","trial","nanoseconds"])
        for line in proc.stdout.decode("utf8").splitlines():
            if line.startswith("ui-bench,"):
                _,n,stage,trial,ns=line.split(",")
                writer.writerow([n,stage,trial,ns])
                groups.setdefault((n,stage),[]).append(int(ns))
    assert groups
    with (dest/f"{name}-summary.csv").open("w",newline="") as file:
        writer=csv.writer(file)
        writer.writerow(["count","stage","samples","median_ns","p95_ns","p99_ns","worst_ns"])
        for (n,stage),values in groups.items():
            q=quantiles(values,n=100,method="inclusive") if len(values)>1 else values*99
            writer.writerow([n,stage,len(values),median(values),q[94],q[98],max(values)])


def read_csv(path):
    with path.open(newline="", encoding="utf-8") as stream:
        return list(csv.DictReader(stream))


def report():
    gates = json.loads((OUT/"gates/results.json").read_text(encoding="utf-8"))
    assert list(gates) == [name for name, _ in native.GATES]
    assert all(gate["exit"] == 0 for gate in gates.values())
    replay = OUT/"replay"
    summary = json.loads((replay/"summary.json").read_text(encoding="utf-8"))
    assert all(fixture["byte_identical"] for fixture in summary.values())
    for name, fixture in summary.items():
        if name != "standard":
            assert (replay/f"{name}-baseline.csv").read_bytes() == (replay/f"{name}-candidate.csv").read_bytes()
    for mode in ("legacy", "causal"):
        baseline, candidate = (read_csv(replay/f"scalability-{mode}-{build}.csv") for build in ("baseline","candidate"))
        assert len(baseline) == len(candidate) == 546
        assert [{key: val for key, val in row.items() if key != "step_ns"} for row in baseline] == [
            {key: val for key, val in row.items() if key != "step_ns"} for row in candidate
        ]
    for mode in ("solver","both"):
        keys = ("commit", "digest", "outcome", "impacts", "angular_samples", "batches", "ccd_work")
        baseline, candidate = (read_csv(replay/f"parallel-{mode}-{build}.csv") for build in ("baseline","candidate"))
        assert len(baseline) == len(candidate) == 64
        assert [tuple(row[key] for key in keys) for row in baseline] == [
            tuple(row[key] for key in keys) for row in candidate
        ]

    evidence_files = ("verified-editor/verified.json","verified-tools/verification.json","verified-legacy/checks.json")
    editor, lab, legacy = [json.loads((OUT/file).read_text(encoding="utf-8")) for file in evidence_files]
    assert editor["binary_sha256"] == lab["binary_sha256"] == legacy["binary_sha256"]
    assert editor["graceful_exit"] and lab["exits"] == [0, 0]
    fields = ("ticks", "interval_ns", "input_and_preparation_ns", "prediction_poll_and_submit_ns",
              "physics_and_trace_ns", "label_and_layout_ns", "draw_recording_ns")
    perf = OUT/"performance"
    distributions = []
    for name, log in (("editor", "verified-editor/editor.log"), ("watch", "verified-tools/reload.log")):
        raw = [tuple(map(int,line.split(",")[1:])) for line in (OUT/log).read_text(encoding="utf-8").splitlines()
               if line.startswith("studio-time,")]
        with (perf/f"{name}-callback.csv").open("w",newline="",encoding="utf-8") as stream:
            csv.writer(stream).writerows([fields,*raw])
        for workload, samples in (("running", [r for r in raw[1:] if r[0] > 0]),
                                  ("paused", [r for r in raw[1:] if r[0] == 0])):
            if len(samples)<2:
                continue
            for field, values in zip(fields[1:],list(zip(*samples))[1:]):
                q = quantiles(values,n=100,method="inclusive")
                distributions.append((name,workload,field,len(values),median(values),q[94],q[98],max(values)))
    with (perf/"native-callback-summary.csv").open("w",newline="",encoding="utf-8") as stream:
        csv.writer(stream).writerows([
            ("application","workload","stage","samples","median_ns","p95_ns","p99_ns","worst_ns"),
            *distributions,
        ])
    report = dict(gates=gates,replay=summary,ccd_scalability_rows_per_mode=546,
                  rotor_rows_per_mode=64,native_evidence=evidence_files,
                  native_binary_sha256=editor["binary_sha256"],schedule=editor["schedule"])
    (OUT/"verification.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print("all-feature tests and doctests",gates["workspace-all"]["passed"])


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase",choices=("gates","replay","candidate","report"))
    parser.add_argument("--label", default="final", choices=("final", "repeat"),
                        help="name for fresh microbenchmarks in the evidence directory")
    args=parser.parse_args()
    phase=args.phase
    if phase in ("gates","replay"):
        getattr(native,phase)()
    elif phase=="report":
        report()
    else:
        measure(args.label)
