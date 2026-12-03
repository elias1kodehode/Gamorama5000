"""Audit the 011C.2 change set and assemble the external review archive."""

import hashlib
import json
from pathlib import Path
import re
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile


BASE = Path("evidence/011c2")
REVISION = "1724a0f30f6077630abd6520bba187e07d766346"
TRACKED = {
    "crates/engine/src/application.rs": "Samples native metrics and associates observed transitions.",
    "crates/engine/src/input.rs": "Reports actual digital transitions internally.",
    "crates/engine/src/presentation.rs": "Owns current observations, event retention and accessors.",
    "sandbox/src/viewport_demo.rs": "Draws world and overlay markers and logs button picks.",
    "docs/ARCHITECTURE.md": "Records the configured input seam.",
    "docs/DECISIONS.md": "Records bounded immutable event snapshots.",
    "docs/NATIVE_VIEWPORT_PRESENTATION.md": "Documents the contract, API and smoke test.",
    "docs/ROADMAP.md": "Records the completed direct-view implementation stage.",
}
ADDED = {
    "crates/engine/src/presentation/pointer.rs": "Defines platform-neutral observations and event records.",
    "crates/engine/src/presentation/pointer/tests.rs": "Verifies the contract without a window or device.",
    "experiments/native-viewport/picking.py": "Runs a focused Windows input and pixel probe.",
    "experiments/native-viewport/finalize_picking.py": "Verifies scope and assembles the handoff.",
}
SEALS = (
    "h004/historical.sha256", "010b2/production/release-artifacts.sha256",
    "010b3/final.sha256", "010c/final.sha256", "010c1/stage-a.sha256", "010c1/stage-b/final.sha256",
)


def read(path):
    data = path.read_bytes()
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    return data.decode(encoding).replace("\r\n", "\n")


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def dump(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def git(*args):
    return subprocess.check_output(["git", "-c", "core.safecrlf=false", *args]).decode().strip()


def scope():
    assert git("rev-parse", "HEAD") == REVISION
    assert not git("diff", "--cached", "--name-only")
    assert set(git("diff", "HEAD", "--name-only").splitlines()) == TRACKED.keys()
    assert set(git("ls-files", "--others", "--exclude-standard").splitlines()) == ADDED.keys()
    git("diff", "--check")
    git("check-ignore", "REVIEW.md", "evidence/011c2/preflight.txt")
    for name in ADDED:
        content = read(Path(name))
        assert content.endswith("\n") and all(line == line.rstrip() for line in content.splitlines()), name
    return {"revision": REVISION, "branch": git("branch", "--show-current"),
            "index": "empty", "diff_check": "passed", "modified": sorted(TRACKED), "new": sorted(ADDED)}


def historical():
    records = {}
    for assignment in ("h005", "h006", "011a", "011b", "011c1"):
        path = Path("evidence") / assignment / "external-review.zip"
        digest = sha(path)
        assert digest == read(path.with_suffix(".zip.sha256")).split()[0], path
        with ZipFile(path) as archive:
            assert archive.testzip() is None, path
            records[assignment] = {"sha256": digest, "members": len(archive.namelist())}
    count = 0
    for name in SEALS:
        for row in read(Path("evidence") / name).splitlines():
            expected, file = row.split("  ", 1)
            assert sha(Path(file)) == expected, file
            count += 1
    return {"external_review_seals": records, "historical_file_records": count}


def validate():
    logs = {path.name: read(path) for path in sorted((BASE / "checks").glob("*.log"))}
    assert {int(name.split("-")[0]) for name in logs} == set(range(17))
    for name, output in logs.items():
        if name != "16-native.log":
            assert output.splitlines()[-1] == "exit=0", name
    assert "verified 16,875 files and 3,864 directories; 459,296,312 bytes" in logs["14-h001.log"]
    assert read(BASE / "dependencies/DEPENDENCY_INVENTORY.csv") == read(Path("docs/DEPENDENCY_INVENTORY.csv"))
    tests = {}
    for name in ("01-input", "02-presentation", "03-viewport", "06-test-all", "09-test-no-default", "10-test-engine"):
        counts = re.findall(r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored", logs[name + ".log"])
        assert counts, name
        tests[name] = {label: sum(int(row[column]) for row in counts)
                       for column, label in enumerate(("passed", "ignored"))}
    baseline, candidate = (json.loads(read(BASE / name / "cycles.json"))
                           for name in ("advisory-baseline", "advisory-candidate"))
    assert baseline["subsystems"] == candidate["subsystems"]
    delta = set(map(tuple, candidate["subsystem_edges"])) - set(map(tuple, baseline["subsystem_edges"]))
    assert delta == {("Application/window", "viewport"), ("presentation", "Input")}, delta
    return {"commands": {name: {"command": output.splitlines()[0], "status": output.splitlines()[-1]}
                         for name, output in logs.items()},
            "tests": tests, "architecture": {"new_edges": sorted(delta), "cycles": candidate["subsystems"]}}


def native_results():
    root = BASE / "native"
    log = read(BASE / "checks/16-native.log")
    if log.splitlines()[-1] != "exit=0":
        return {"status": "incomplete", "detail": "See the native command log and owner smoke test."}
    result = json.loads(read(root / "verification.json"))
    assert len(result["button_presses"]) == 4
    assert set(result["overlay_pixels"]) == {"fit", "bar", "camera", "resized"}
    dump(root / "manifest.json", {
        "revision": REVISION, "sandbox_binary": read(BASE / "sandbox-binary.txt").strip(),
        "sources": {name: sha(Path(name)) for name in TRACKED | ADDED if name.endswith((".rs", "picking.py"))},
        "members": {p.name: sha(p) for p in sorted(root.iterdir()) if p.name != "manifest.json"},
    })
    return {"status": "passed", **result}


def review(record):
    rows = "\n".join(f"| {name} | {result['passed']} | {result['ignored']} |"
                     for name, result in record["tests"].items())
    changes = "\n".join(f"- {verb} `{name}`. {summary}" for verb, paths in
                        (("Modified", TRACKED), ("Added", ADDED)) for name, summary in paths.items())
    native = record["native"]
    observed = (
        "The optimized Windows demo processed four posted press/release pairs. The captured client pixels "
        "and console records verified a world click in Fit, a bar click with a usable logical point, and "
        "a click at the same logical point after translation, rotation and zoom. A 656 × 603 resize "
        "produced a new metrics generation and the expected world pick. The overlay stayed at the same "
        "pixel for the two camera snapshots. Independent expected world points and frame IDs are in "
        "`evidence/011c2/native/verification.json`. These are targeted Win32 messages, and the images are "
        "composited client captures."
        if native["status"] == "passed" else
        "The focused Windows probe did not finish verification. The trace or focus failure is recorded "
        "in the native command log. Use the interactive smoke instructions below for native confirmation."
    )
    return f"""# 011C.2 external review

## Scope and implementation

011C.1 was committed at `{REVISION}`, with a clean tree and index at entry. Configured presentation now supplies one live pointer observation and a bounded list of button transitions. A historical transition owns the last matching successfully presented mapping at event receipt. Current world picking explicitly selects a same-generation snapshot. The original input accessors and application entry points retain their signatures and behavior.

Physical cursor coordinates come from the event. Client-logical coordinates use that event's observed scale. A button can borrow the last motion available under coherent metrics. Motion and button frame IDs can differ. Resize, DPI, drawable changes, movement, focus transitions and cursor lifecycle explicitly invalidate the live observation. Historical events survive these changes with their original coordinates or original absence. A failed or skipped attempt under stable metrics preserves the last success. No new success is published after a metrics change until a present succeeds.

The frame allocates one reusable vector of 64 event slots. Each saved event owns its optional mapping by value. Newest overflow is counted and held state remains correct. The vector and loss counter clear after the update. The existing focus-loss signal supports application cancellation, while synthetic cleanup never creates an ordinary event. The normal input module remains dependency-free with respect to other engine subsystems. It reports actual transitions using a private boolean return. The presentation module alone owns the configured state.

## Validation

| Configuration | Passed | Ignored |
| --- | ---: | ---: |
{rows}

The final format, locked offline checks, strict Clippy, relevant tests and optimized sandbox build passed. The dependency and licensing inventory has 299 unchanged lock records. The existing advisory checker accepts the two new edges from Application/window to viewport and presentation to Input. The two reviewed cycles remain unchanged. The historical archive seals, H001 inventory and protected path audit passed. Earlier diagnostic logs preserve the rejected coupling of Input to presentation and a strict lint finding in a test. Final logs use the corrected source.

{observed}

Deterministic tests model input before startup presentation, unavailable positions, bars and outside points, fractional DPI, changed camera and policy across several presentations, ordered press/release positions, changed metrics, unsuccessful frame attempts, focus, departure and overflow. Native compositor timing, mixed-DPI transitions and forced acquisition failures were outside the focused native probe. See the owner smoke test below. No performance reruns were needed for viewport rendering. The assignment adds no geometry work and no history scanning or allocation per pointer event. Configured pointer handling performs fixed-size recording and samples native drawable state.

## Changed files

{changes}
- Ignored `REVIEW.md` and new evidence under `evidence/011c2/`.

## Recovery checkpoints

Preflight confirmed the clean committed baseline. Initial deterministic tests validated event behavior. The first architecture check led to placing the queue alongside the published view in PresentationFrame. The final implementation completed the demo, validation and evidence below.
"""


def assemble():
    result = {"scope": scope(), **validate(), "history": historical(), "native": native_results()}
    dump(BASE / "validation.json", result)
    sections = [review(result), read(Path("docs/NATIVE_VIEWPORT_PRESENTATION.md")),
                "## Complete changed Rust and verification source"]
    for name in sorted(TRACKED | ADDED):
        path = Path(name)
        language = {".rs": "rust", ".py": "python"}.get(path.suffix)
        if language:
            sections.append(f"### `{name}`\n\n````{language}\n{read(path).rstrip()}\n````")
    final = "\n\n".join(sections).rstrip() + "\n"
    Path("REVIEW.md").write_text(final, encoding="utf-8")
    (BASE / "final-review.md").write_text(final, encoding="utf-8")

    manifest = BASE / "manifest.json"
    bundle = BASE / "external-review.zip"
    paths = {Path("REVIEW.md"), *map(Path, TRACKED | ADDED), BASE / "preflight.txt",
             BASE / "validation.json", BASE / "sandbox-binary.txt", BASE / "advisory-first-pass.log"}
    for directory in ("checks", "dependencies"):
        paths.update(p for p in (BASE / directory).rglob("*") if p.is_file())
    for directory in ("advisory-baseline", "advisory-candidate"):
        paths.update(BASE / directory / name for name in ("checker.json", "cycles.json"))
    if result["native"]["status"] == "passed":
        paths.update(p for p in (BASE / "native").iterdir() if p.is_file())
        assert BASE / "native/manifest.json" in paths
    elif (BASE / "native/demo.log").exists():
        paths.add(BASE / "native/demo.log")
    dump(manifest, {"revision": REVISION, "members_sha256": {p.as_posix(): sha(p) for p in sorted(paths)}})
    with ZipFile(bundle, "w", ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(paths | {manifest}):
            archive.write(path, path.as_posix())
    with ZipFile(bundle) as archive:
        assert archive.testzip() is None
        assert set(archive.namelist()) == {p.as_posix() for p in paths | {manifest}}
        assert all(archive.read(p.as_posix()) == p.read_bytes() for p in paths | {manifest})
    bundle.with_suffix(".zip.sha256").write_text(f"{sha(bundle)}  {bundle.name}\n", encoding="utf-8")
    print(f"Verified protected paths, historical seals and {len(paths) + 1} archive members.")


if __name__ == "__main__":
    assemble()
