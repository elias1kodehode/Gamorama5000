"""Freeze and run sequential, recoverable solver observations on Windows."""
import hashlib
import json
import msvcrt
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

SOURCE = Path("investigations/physics-solver")
PHASES = ("analytical", "stability", "confirmation", "performance")
MAX_BYTES = 128 * 1024 * 1024
SECONDS = {
    "circle-floor":30, "flat-box":30, "rotated-box":15, "slide":3,
    "incline-stick":10, "incline-slip":3, "bounce":8, "stack2":30,
    "stack5":30, "stack10":30, "stack20":30, "pyramid":15,
    "heavy-on-light":15, "light-on-heavy":15, "ratio10":10, "ratio100":10,
    "ratio500k":10, "platform":10, "churn":12, "features":10,
    "overlap-circles":6, "overlap-boxes":6, "network":10, "tunnel":1,
    "tiny":10, "large":10, "thin":10, "near-center":3, "large-coordinate":10,
}
COMPARISONS = {
    "flat-box": ("warm4", "cold8", "warm8-one", "warm16"),
    "rotated-box": ("cold8", "warm8-one"),
    "stack2": ("warm4", "cold8", "warm8-one"),
    "stack5": ("warm1", "warm4", "cold8", "warm8-pos0", "warm8-pos1",
               "warm8-one", "warm16", "reverse8", "permuted8"),
    "stack10": ("warm1", "warm4", "cold8", "warm8-one", "warm16"),
    "stack20": ("warm4", "cold8", "warm16"),
    "overlap-circles": ("warm8-pos0", "warm8-pos1"),
    "overlap-boxes": ("warm8-pos0", "warm8-pos1"),
    "heavy-on-light": ("cold8", "warm16"),
    "ratio100": ("warm16",),
}

def plan():
    cases = []

    def add(phase, ident, args, expected="complete"):
        cases.append(dict(phase=phase, id=ident, args=[str(x) for x in args], expected=expected))

    def simulate(phase, fixture, variant, hz=60, seconds=None, seed=1729):
        seconds = SECONDS[fixture] if seconds is None else seconds
        add(phase, f"{fixture}-{variant}-{hz}hz",
            ["simulate", fixture, variant, hz, seconds, seed])

    add("analytical", "equations", ["analytical"])
    add("analytical", "invalid-rate", ["simulate", "flat-box", "warm8", 600, 2, 1729], "invalid")
    add("analytical", "invalid-duration", ["simulate", "flat-box", "warm8", 60, 100000, 1729], "invalid")
    for fixture in SECONDS:
        simulate("stability", fixture, "warm8")
        for variant in COMPARISONS.get(fixture, ()):
            simulate("stability", fixture, variant)
    for fixture in ("circle-floor", "flat-box", "stack5", "bounce"):
        for hz in (30, 120):
            simulate("stability", fixture, "warm8", hz=hz)
    for fixture, seconds, variants in (
        ("mixed-holdout", 12, ("warm8", "cold8")),
        ("stagger-holdout", 30, ("warm8", "warm16")),
    ):
        for variant in variants:
            simulate("confirmation", fixture, variant, seconds=seconds, seed=20813)

    performance = [
        (layout, n, "warm8") for n in (100, 1000, 10000) for layout in ("pairs", "chain")
    ] + [("chain",1000,"warm8-one"), ("pairs",1000,"cold8"), ("chain",1000,"warm4"),
         ("step",0,"warm8"), ("step",0,"warm8-one")]
    for rep in range(3):
        for layout, points, variant in performance[rep:] + performance[:rep]:
            add("performance", f"{layout}-{points}-{variant}-r{rep+1}",
                ["performance", layout, points, variant])
    assert len({c["id"] for c in cases}) == len(cases)
    estimate = sum(int(c["args"][3]) * int(c["args"][4]) * 1_150 + 120_000
                   for c in cases if c["args"][0] == "simulate" and c["expected"] == "complete")
    if estimate > MAX_BYTES:
        raise RuntimeError(f"Conservative trace evidence estimate {estimate} exceeds the limit")
    return cases, estimate

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def load(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))

def write(path, value):
    pending = path.with_suffix(".pending")
    pending.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")
    pending.replace(path)

def utc():
    return datetime.now(timezone.utc).isoformat()

def freeze(root, exe, environment):
    path = root / "manifest.json"
    if path.exists():
        raise RuntimeError("Manifest already sealed")
    cases, estimate = plan()
    write(path, dict(
        created_utc=utc(), revision=subprocess.check_output(["git","rev-parse","HEAD"], text=True).strip(),
        source={p.as_posix():sha(p) for p in sorted(SOURCE.iterdir()) if p.is_file()},
        protected_hashes_sha256=sha(root/"protected-sha256.txt"),
        contract_sha256=sha(root/"contract-a.md"), executable=exe.as_posix(), executable_sha256=sha(exe),
        environment=environment, cases=cases, estimate_raw_bytes=estimate, max_raw_bytes=MAX_BYTES,
        build_flags=["--edition","2024","-C","opt-level=3","-D","warnings"],
        policy="Sequential sealed identity, terminal complete or failed attempts retained; only interrupted attempts may be replayed. Independent confirmation follows stability.",
    ))
    (root/"manifest.sha256").write_text(sha(path)+"\n", encoding="ascii")
    print(f"Sealed {len(cases)} launches. Estimated simulation storage {estimate} bytes.")

def validate(root, exe, environment):
    path = root / "manifest.json"
    m = load(path)
    if sha(path) != (root/"manifest.sha256").read_text(encoding="ascii").strip():
        raise RuntimeError("Manifest changed")
    for name, expected in m["source"].items():
        if sha(Path(name)) != expected:
            raise RuntimeError(f"Sealed source changed: {name}")
    if (sha(exe) != m["executable_sha256"] or exe.as_posix() != m["executable"]
        or sha(root/"contract-a.md") != m["contract_sha256"]
        or sha(root/"protected-sha256.txt") != m["protected_hashes_sha256"]):
        raise RuntimeError("Frozen executable, contract or protected inventory changed")
    for key in ("cpu", "os_build", "mask", "child_mask", "power", "rustc", "clock_hz"):
        if environment[key] != m["environment"][key]:
            raise RuntimeError(f"Recorded environment changed: {key}")
    return m

def process_exists(pid):
    query = subprocess.check_output(["tasklist","/FI",f"PID eq {pid}","/FO","CSV","/NH"], text=True)
    return f'"{pid}"' in query

def launch(root, exe, case):
    case_id = case["id"]
    attempts = sorted((root/"attempts").glob(f"{case_id}.*.json"))
    if attempts:
        record = load(attempts[-1])
        if record["status"] == "running":
            if record.get("pid") is not None and process_exists(record["pid"]):
                raise RuntimeError(f"Interrupted process still running, PID {record['pid']}")
            raw = root / record["raw"]
            contents = raw.read_bytes() if raw.exists() else b""
            terminal = success(contents) and b"status=incomplete" not in contents
            record.update(status="complete" if terminal else "interrupted",
                          recovered_utc=utc(), raw_sha256=sha(raw) if raw.exists() else None)
            write(attempts[-1],record)
        if record["status"] != "interrupted":
            return record
    n = len(attempts)+1
    path = root/"attempts"/f"{case_id}.{n:03}.json"
    raw = root/"raw"/f"{case_id}.{n:03}.txt"
    args = [exe.as_posix(), *case["args"]]
    record = dict(case, attempt=n, started_utc=utc(), raw=raw.relative_to(root).as_posix(),
                  invocation=args, status="running")
    write(path,record)
    timeout = False
    with raw.open("xb") as file:
        try:
            process = subprocess.Popen(args, stdout=file, stderr=subprocess.STDOUT)
        except OSError as error:
            record.update(status="launch-failure", reason=str(error), raw_sha256=sha(raw))
            write(path,record)
            return record
        record["pid"] = process.pid
        write(path,record)
        try:
            code = process.wait(timeout=30)
        except subprocess.TimeoutExpired:
            process.kill()
            code = process.wait()
            timeout = True
    raw_bytes = raw.read_bytes()
    if timeout: status = "deadline"
    elif code == 0 and success(raw_bytes) and case["expected"] == "complete": status = "complete"
    elif code != 0 and case["expected"] == "invalid" and b"status=incomplete" in raw_bytes: status = "expected-rejection"
    else: status = "incomplete"
    record.update(status=status, ended_utc=utc(), exit_code=code, raw_sha256=sha(raw), raw_bytes=len(raw_bytes))
    write(path,record)
    return record

def success(raw):
    lines = raw.splitlines()
    return bool(lines and lines[-1].startswith((b"complete,", b"performance_complete,", b"analytical_complete")))

def execute(root, exe, manifest, phase):
    index = PHASES.index(phase)
    for before in PHASES[:index]:
        if not (root/f"checkpoint-{before}.json").exists():
            raise RuntimeError(f"Complete {before} before {phase}")
    counts = {}
    ids = []
    for case in (c for c in manifest["cases"] if c["phase"] == phase):
        record = launch(root,exe,case)
        status = record["status"]
        print(case["id"],status,flush=True)
        counts[status] = counts.get(status,0)+1
        ids.append(case["id"])
        if sum(p.stat().st_size for p in (root/"raw").glob("*.txt")) > MAX_BYTES:
            raise RuntimeError("Raw observation evidence limit reached")
    write(root/f"checkpoint-{phase}.json",dict(phase=phase,utc=utc(), ids=ids, counts=counts,
                                               manifest_sha256=sha(root/"manifest.json")))

def main():
    action, path, executable, env, phase = sys.argv[1:]
    root = Path(path)
    exe = Path(executable)
    environment = load(Path(env))
    for directory in ("raw","attempts"):
        (root/directory).mkdir(parents=True,exist_ok=True)
    with (root/"scheduler.lock").open("a+b") as lock:
        msvcrt.locking(lock.fileno(),msvcrt.LK_NBLCK,1)
        if action == "freeze":
            freeze(root,exe,environment)
        elif action == "run":
            execute(root,exe,validate(root,exe,environment),phase)
        else:
            raise RuntimeError(f"Unknown action {action}")

if __name__ == "__main__":
    main()
