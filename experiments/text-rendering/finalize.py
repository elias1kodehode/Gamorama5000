"""Check protected paths and evidence, then assemble the 011D.1 review."""

import csv
import hashlib
import json
from pathlib import Path
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile


BASE = Path("evidence/011d1")
REVISION = "4a57269ecb4209a2615353e1ea997c10c04e1824"
FILES = {
    "docs/TEXT_RENDERING_ARCHITECTURE.md": "Ownership, layout, Unicode, atlas and renderer recommendation.",
    "docs/TEXT_RENDERING_IMPLEMENTATION_PLAN.md": "Approval gates, proposed API and 011D.2 and 011D.3 sequencing.",
    "experiments/text-rendering/README.md": "Synthetic probe reproduction, counts and interpretation.",
    "experiments/text-rendering/SOURCES.md": "Exact candidate versions, license and font provenance review.",
    "experiments/text-rendering/atlas_model.rs": "Dependency-free cache and atlas accounting with three tests.",
    "experiments/text-rendering/finalize.py": "Scope, historical integrity and archive verification.",
}
INSPECTED = (
    "Cargo.toml", "Cargo.lock", "crates/engine/Cargo.toml",
    "crates/engine/src/drawing.rs", "crates/engine/src/drawing/sprites.rs",
    "crates/engine/src/texture.rs", "crates/engine/src/assets.rs", "crates/engine/src/assets/png.rs",
    "crates/engine/src/rendering.rs", "crates/engine/src/rendering/sprites.rs",
    "crates/engine/src/shaders/sprite_2d.wgsl", "crates/engine/src/presentation.rs",
    "crates/engine/src/presentation/pointer.rs", "crates/engine/src/viewport.rs",
    "crates/engine/src/transform.rs", "docs/DEPENDENCY_LICENSING.md",
    "docs/ARCHITECTURE_DEPENDENCY_POLICY.md", "docs/VIEWPORT_RENDERING_IMPLEMENTATION_PLAN.md",
)
HISTORICAL_FILE_SEALS = (
    "h004/historical.sha256", "010b2/production/release-artifacts.sha256",
    "010b3/final.sha256", "010c/final.sha256", "010c1/stage-a.sha256", "010c1/stage-b/final.sha256",
)


def read(path):
    return path.read_text(encoding="utf-8-sig")


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def dump(path, record):
    path.write_text(json.dumps(record, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def git(*args):
    return subprocess.check_output(["git", "-c", "core.safecrlf=false", *args]).decode().strip()


def scope():
    assert git("rev-parse", "HEAD") == REVISION
    assert not git("diff", "--cached", "--name-only")
    assert not git("diff", "HEAD", "--name-only")
    assert set(git("ls-files", "--others", "--exclude-standard").splitlines()) == FILES.keys()
    git("diff", "--check")
    ignored = git("check-ignore", "REVIEW.md", "evidence/011d1/preflight.txt", "target/011d1/atlas.exe")
    for name in FILES:
        contents = read(Path(name))
        assert contents.endswith("\n") and all(line == line.rstrip() for line in contents.splitlines()), name
    return {
        "commands": ["git rev-parse HEAD", "git diff --cached --name-only", "git diff HEAD --name-only",
                     "git ls-files --others --exclude-standard", "git diff --check",
                     "git check-ignore REVIEW.md evidence/011d1/preflight.txt target/011d1/atlas.exe"],
        "revision": REVISION, "branch": git("branch", "--show-current"), "index": "empty",
        "tracked_changes": [], "new_paths": sorted(FILES), "ignored": ignored.splitlines(),
        "exit": 0, "diff_check": "passed", "new_file_whitespace": "passed",
        "inspected_git_objects": {name: git("rev-parse", f"HEAD:{name}") for name in INSPECTED},
    }


def historical():
    archives = {}
    for assignment in ("h005", "h006", "011a", "011b", "011c1", "011c2"):
        path = Path("evidence", assignment, "external-review.zip")
        digest = sha(path)
        assert digest == read(path.with_suffix(".zip.sha256")).split()[0], path
        with ZipFile(path) as archive:
            assert archive.testzip() is None, path
            archives[assignment] = {"sha256": digest, "members": len(archive.namelist())}
    files = {}
    for name in HISTORICAL_FILE_SEALS:
        rows = read(Path("evidence", name)).splitlines()
        for row in rows:
            digest, filename = row.split("  ", 1)
            assert sha(Path(filename)) == digest, filename
        files[name] = len(rows)
    return {"archives": archives, "file_records": files}


def validate():
    log_paths = sorted((BASE / "checks").glob("*.log"))
    logs = {path.stem: read(path) for path in log_paths}
    assert set(logs) == {"architecture", "dependencies", "h001"}
    assert all(log.splitlines()[-1] == "exit=0" for log in logs.values())
    assert "verified 16,875 files and 3,864 directories; 459,296,312 bytes" in logs["h001"]
    assert "299 locked records" in logs["dependencies"]
    assert read(BASE / "dependencies/DEPENDENCY_INVENTORY.csv") == read(Path("docs/DEPENDENCY_INVENTORY.csv"))
    assert "error: 0" in logs["architecture"]
    previous = json.loads(read(Path("evidence/011c2/advisory-candidate/cycles.json")))
    current = json.loads(read(BASE / "advisory/cycles.json"))
    for key in ("subsystems", "subsystem_edges"):
        assert current[key] == previous[key]
    model = BASE / "atlas-model"
    output = read(model / "validation.log")
    exits = [line for line in output.splitlines() if line.startswith("exit=")]
    assert exits == ["exit=0"] * 8 and "3 passed; 0 failed" in output
    assert "Identical CSV output on optimized repeat." in output
    counts = list(csv.DictReader(read(model / "counts.csv").splitlines()))
    assert len(counts) == 7
    assert counts[1]["hits"] == "960" and counts[1]["padded_upload_bytes"] == "0"
    assert counts[5]["rejected"] == "360" and counts[5]["allocated_r8_bytes"] == "1048576"
    assert counts[6]["hits"] == "8"
    dump(model / "manifest.json", {
        "revision": REVISION, "scope": "deterministic synthetic atlas accounting",
        "source": "experiments/text-rendering/atlas_model.rs",
        "source_sha256": sha(Path("experiments/text-rendering/atlas_model.rs")),
        "members_sha256": {p.name: sha(p) for p in sorted(model.iterdir()) if p.name != "manifest.json"},
    })
    return {
        "checks": {name: {"command": log.splitlines()[0], "exit": 0} for name, log in logs.items()},
        "model": {"passed_tests": 3, "identical_repeat": True, "stages": counts},
        "architecture_edges_unchanged": True, "dependency_inventory_identical": True,
    }


def review():
    changes = "\n".join(f"- Added `{name}`. {purpose}" for name, purpose in FILES.items())
    return f"""# 011D.1 external review

## Starting state and scope

011C.2 was committed at `{REVISION}` on main. The tree and index were clean. This assignment adds research and one standalone Rust model. Production Rust, Cargo manifests and lockfile, workspace membership, vendored dependencies and computational accounting tools match the committed baseline. Historical evidence was verified and preserved.

## Recommendation

Use private Swash 0.2.10 adapters for face access, script shaping and alpha coverage. The engine would own the immutable font catalog and layout, the ordered textured-quad path and a bounded renderer-owned R8 atlas. Keep the overlay at native client resolution and rasterize against projected physical size in either layer. Reuse the existing viewport, scissor, input coordinates, texture vertex format and source-over composition. Application texture handles keep their immutable contract.

The first scope is laid-out Latin text for UltraMegaPang, with kerning, Norwegian letters, accents and supported combining marks. One layout supplies measured advance, line baselines, ink and positions. Initial shaping is left-to-right with one explicitly registered face. Paragraph bidi, catalog fallback, broader scripts, emoji, editing and UI remain later work. The architecture gives separate CPU layout and GPU cache lifetimes, plus concrete size, work and memory limits.

## Dependency and font gate

Six library families were evaluated. The proposed Swash profile explicitly enables std and render. Its published lock gives a frozen reference graph, pending local resolution and active feature verification. Rustybuzz's archived upstream is a material adoption drawback. Glyphon allows the locked wgpu major but duplicates renderer ownership. Exact notices and Unicode-derived data provenance still need review. Use a separately approved static Noto Sans v2.015 Regular artifact with exact SHA-256 and OFL-1.1 notice. Candidate software packages and font binaries were neither downloaded nor compiled. The proposed Rust examples are illustrative.

## Evidence and validation

The x86-64 Windows synthetic model passed rustfmt, strict Clippy, three GPU-free tests and an optimized build under Rust 1.100.1. A second optimized run produced identical counts. The 120-repeat static case hit all 960 glyph requests and recorded zero modeled bytes uploaded. The 120-value timer inserted 12 shapes. A deliberately varied workload filled four pages, rejected 360 of 1,024 requests and still served the warm HUD. The four-page logical R8 payload is 1 MiB. These counts describe synthetic rectangles. Real glyph coverage, malformed font behavior, font-specific bearing and mask output, render quality and timing remain unverified. Experiments A and B are deferred to the proposed scoped 011D.2A probe.

The dependency and licensing audit regenerated the same 299-record inventory. H001 reverified 16,875 files and 3,864 directories. The H005 checker reported zero errors and unchanged dependency edges and reviewed cycles. Sealed historical review ZIPs through 011C.2 and existing historical file-hash records passed. Git diff and new-file whitespace checks passed. The exact command logs and the nested atlas manifest are in the external archive.

## Changed files

{changes}
- Replaced ignored `REVIEW.md` and added ignored `evidence/011d1/` records.

## Owner decisions

Review the engine-owned layout and ordered atlas recommendation. Approve the exact isolated Swash graph, applicable data notice or scoped license exception, and proposed font retrieval before the real-font probe. A subsequent owner decision controls production dependency adoption and font redistribution. The proposed roadmap splits the font/layout proof from native integration and states the gate for UI.

## Review material

- [Architecture and integration](docs/TEXT_RENDERING_ARCHITECTURE.md)
- [Proposed API and staged implementation](docs/TEXT_RENDERING_IMPLEMENTATION_PLAN.md)
- [Candidate sources, licensing and assets](experiments/text-rendering/SOURCES.md)
- [Synthetic model, reproduction and results](experiments/text-rendering/README.md)
- [Validation and provenance](evidence/011d1/validation.json)
"""


def main():
    result = {"scope": scope(), "history": historical(), **validate()}
    dump(BASE / "validation.json", result)
    final = review()
    Path("REVIEW.md").write_text(final, encoding="utf-8")
    (BASE / "final-review.md").write_text(final, encoding="utf-8")
    paths = {Path("REVIEW.md"), *map(Path, FILES), BASE / "preflight.txt", BASE / "validation.json",
             BASE / "advisory/checker.json", BASE / "advisory/cycles.json"}
    for directory in ("atlas-model", "checks", "dependencies"):
        paths.update(p for p in (BASE / directory).iterdir() if p.is_file())
    manifest = BASE / "manifest.json"
    assert BASE / "atlas-model/manifest.json" in paths
    dump(manifest, {"revision": REVISION, "members_sha256": {p.as_posix(): sha(p) for p in sorted(paths)}})
    paths.add(manifest)
    bundle = BASE / "external-review.zip"
    with ZipFile(bundle, "w", ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(paths):
            archive.write(path, path.as_posix())
    with ZipFile(bundle) as archive:
        assert archive.testzip() is None
        assert set(archive.namelist()) == {p.as_posix() for p in paths}
        assert all(archive.read(p.as_posix()) == p.read_bytes() for p in paths)
    bundle.with_suffix(".zip.sha256").write_text(f"{sha(bundle)}  {bundle.name}\n", encoding="utf-8")
    print(f"Verified protected paths, historical seals and {len(paths)} archive members.")


if __name__ == "__main__":
    main()
