"""Build isolated copies and run the matched startup-scene matrix."""

import argparse
import gzip
import hashlib
import itertools
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from zipfile import ZipFile

from instrument import prepare

CURRENT = "f3ebd084b2cc1c1a5b0bae10a49ecbfb6c49d90f"
PREVIOUS = "83984b9b71cd6f80e9d57294be3ff70b239833b3"
WORK = Path("target/011f1").resolve()
TARGET = Path("target/011d2a2/build").resolve()


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def export(base, revision):
    bundle = base.with_suffix(".zip")
    assert not base.exists() and not bundle.exists(), base
    subprocess.run(["git", "archive", "--format=zip", f"--output={bundle}", revision], check=True)
    with ZipFile(bundle) as archive:
        archive.extractall(base)


def build(base, revision, out, *, legacy=False, public=False):
    export(base, revision)
    prepare(base, legacy, instrumented=not public)
    command = ["cargo", "build", "--manifest-path", str(base / "Cargo.toml"), "--locked", "--offline",
               "--release", "-p", "gamorama5000-benchmark", "--example", "resting_diagnostic"]
    build_log = out / (base.name + "-build.log")
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False, text=True)
    build_log.write_text(subprocess.list2cmdline(command) + "\n" + result.stdout + f"exit={result.returncode}\n", encoding="utf-8")
    if result.returncode:
        print(result.stdout, file=sys.stderr)
        result.check_returncode()
    binary = base.with_suffix(".exe")
    shutil.copyfile(TARGET / "release/examples/resting_diagnostic.exe", binary)
    return binary


def replay(binary, out, cases, label, *, raw=False):
    rows = []
    for hz, e, seconds, sequence, history, warm in cases:
        name = f"{label}-{hz}hz-e{e}-{sequence}"
        args = [str(hz), str(e), str(seconds), sequence, str(history).lower(), str(warm).lower()]
        temp = WORK / (name + ".csv")
        target = str(temp) if raw else "-"
        command = [str(binary), *args, target]
        result = subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True)
        log = out / (name + ".txt")
        assert not log.exists()
        log.write_text(subprocess.list2cmdline(command) + "\n" + result.stdout + "exit=0\n", encoding="utf-8")
        print(result.stdout.splitlines()[0], flush=True)
        digest = re.search(r"\bdigest=([0-9a-f]+)", result.stdout)[1]
        rows.append({"fixture": label, "hz": hz, "restitution": e, "seconds": seconds, "admission": sequence,
                     "history": history, "warm_start": warm, "digest": digest, "log": log.name})
        if raw:
            path = out / (name + ".csv.gz")
            with temp.open("rb") as source, path.open("xb") as file:
                with gzip.GzipFile(filename="", mode="wb", compresslevel=6, mtime=0, fileobj=file) as compressed:
                    shutil.copyfileobj(source, compressed)
            rows[-1].update(trace=path.name, raw_bytes=temp.stat().st_size)
    return rows


def main():
    global WORK
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--cache", type=Path, default=Path("target/011d2a2/cargo-home"))
    parser.add_argument("--work", type=Path, default=WORK,
                        help="Disposable build inputs and copied binaries, inside target/011f1.")
    parser.add_argument("--extend", type=Path, help="Reuse the verified matrix binaries for the 60 Hz tail.")
    args = parser.parse_args()
    work = args.work.resolve()
    assert work.is_relative_to(WORK), "use a directory inside target/011f1"
    WORK = work
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    env = {"CARGO_TARGET_DIR": str(TARGET)}
    if args.cache.is_dir():
        env["CARGO_HOME"] = str(args.cache.resolve())
    os.environ.update(env)
    WORK.mkdir(parents=True, exist_ok=True)
    if args.extend:
        baseline = json.loads((args.extend / "runs.json").read_bytes())
        paths = {name: WORK / ("matrix-" + name + ".exe") for name in ("current", "previous", "public")}
        assert baseline["binaries_sha256"] == {name: sha(path) for name, path in paths.items()}
        rows = []
        for label, name, history, trace in [("long", "current", True, True),
                                             ("long-off", "current", False, False),
                                             ("long-previous", "previous", False, False),
                                             ("long-public", "public", True, False)]:
            rows.extend(replay(paths[name], out, [(60, 0.9, 1800, "native60", history, True)], label, raw=trace))
        assert len({row["digest"] for row in rows}) == 1
        (out / "runs.json").write_text(json.dumps(baseline | {"cases": rows}, indent=2) + "\n", encoding="utf-8")
        return
    binaries = {
        "current": build(WORK / "matrix-current", CURRENT, out),
        "previous": build(WORK / "matrix-previous", PREVIOUS, out, legacy=True),
        "public": build(WORK / "matrix-public", CURRENT, out, public=True),
    }
    matrix = list(itertools.product((30, 60, 120), (0.0, 0.4, 0.65, 0.9)))
    rows = []
    for name, history, raw in [("current", True, True), ("current-off", False, False),
                                ("previous", False, False), ("public", True, False)]:
        binary = binaries["current"] if name == "current-off" else binaries[name]
        rows.extend(replay(binary, out, [(hz, e, 240, "native60", history, True)
                                          for hz, e in matrix], name, raw=raw))
    for hz, e in matrix:
        group = [row for row in rows if (row["hz"], row["restitution"]) == (hz, e)]
        assert len(group) == 4 and len({row["digest"] for row in group}) == 1, group
    controls = [
        (30, 0.9, 160, sequence, True, True)
        for sequence in ("uniform", "irregular", "clamped", "budget", "recovery")
    ]
    rows.extend(replay(binaries["current"], out, controls, "failure-control", raw=True))
    rows.extend(replay(binaries["current"], out, [(30, e, 240, "native60", True, False)
                                                   for e in (0.65, 0.9)], "cold", raw=True))
    record = {
        "base_revisions": {"current": CURRENT, "previous": PREVIOUS},
        "binaries_sha256": {name: sha(path) for name, path in binaries.items()},
        "cases": rows,
    }
    (out / "runs.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
