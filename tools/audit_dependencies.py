"""Generate the dependency inventory from locked Cargo metadata and Windows trees."""
import argparse
import csv
import hashlib
import json
import re
import subprocess
import tarfile
import tempfile
import tomllib
from collections import Counter, defaultdict
from pathlib import Path

WINDOWS = "x86_64-pc-windows-msvc"
PERMITTED = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib"}
TERMS = {
    "MIT": "Retain copyright and license text.",
    "Apache-2.0": "Retain license, required attributions and any applicable NOTICE. Mark modified files.",
    "BSD-2-Clause": "Retain copyright, conditions and disclaimer in required forms.",
    "BSD-3-Clause": "Retain BSD notices and observe the non-endorsement condition.",
    "ISC": "Retain copyright and permission notice.",
    "Zlib": "Retain applicable source notice and mark altered versions.",
}
TOKEN = re.compile(r"[A-Za-z0-9.:+\-]+|[()]")
ENGINE = ("gamorama5000-engine", "0.1.0")
SWASH = ("swash", "0.2.10")
TEXT_CHECKSUMS = {
    ("font-types", "0.11.3"): "5b38ad915f6dadd993ced50848a8291a543bd41ca62bc10740d5e64e2ab4cfd7",
    ("read-fonts", "0.39.2"): "c4ed38b89c2c77ff968c524145ad65fb010f38af5c7a224b53b81d47ac2daa81",
    ("skrifa", "0.42.1"): "0c34617370ae968efb7161bb2beb517d9084659aae19e24b89e3db25b46e4564",
    SWASH: "6c2499c2d826531388872b2268718aed907a39bd785ab0dcfe57fab26283f92e",
    ("yazi", "0.2.1"): "e01738255b5a16e78bbb83e7fbba0a1e7dd506905cfc53f4622d89015a03fbb5",
    ("zeno", "0.3.3"): "6df3dc4292935e51816d896edcd52aa30bc297907c26167fec31e2b0c6a32524",
}


def alternatives(expression):
    """Parse SPDX precedence. Keep WITH atoms intact and expand AND across choices."""
    tokens = TOKEN.findall(expression)
    if "".join(tokens) != re.sub(r"\s+", "", expression):
        raise ValueError("non-SPDX syntax")
    index = 0

    def take(token):
        nonlocal index
        if index < len(tokens) and tokens[index] == token:
            index += 1
            return True
        return False

    def identifier():
        nonlocal index
        if index == len(tokens) or tokens[index] in {"(", ")", "AND", "OR", "WITH"}:
            raise ValueError("expected license or exception identifier")
        word = tokens[index]
        index += 1
        return word

    def atom():
        if take("("):
            options = either()
            if not take(")"):
                raise ValueError("missing closing parenthesis")
            return options
        word = identifier()
        if take("WITH"):
            word += " WITH " + identifier()
        return [(word,)]

    def both():
        options = atom()
        while take("AND"):
            right = atom()
            options = [a + b for a in options for b in right]
        return options

    def either():
        options = both()
        while take("OR"):
            options.extend(both())
        return options

    result = either()
    if index != len(tokens):
        raise ValueError("unexpected token")
    return result


def license_status(license_expression, own):
    if own:
        return "first-party", "", "Owner-controlled source. No license chosen in this assignment."
    if not license_expression:
        return "review-missing", "", "Inspect license file and upstream provenance."
    try:
        options = alternatives(license_expression)
    except ValueError:
        return "review-non-spdx", "", "Legacy or ambiguous syntax. Confirm terms with upstream files."
    for option in options:
        if PERMITTED.issuperset(option):
            return "permitted-alternative", " AND ".join(option), " ".join(TERMS[t] for t in option)
    return "review-required", "", "No wholly permitted option. Review the full terms, exceptions and source obligations before shipping."


def validate_policy():
    assert alternatives("(MIT OR Apache-2.0) AND Unicode-3.0") == [
        ("MIT", "Unicode-3.0"), ("Apache-2.0", "Unicode-3.0")]
    assert alternatives("MIT OR Apache-2.0 AND BSD-3-Clause") == [
        ("MIT",), ("Apache-2.0", "BSD-3-Clause")]
    assert license_status("Apache-2.0 WITH LLVM-exception OR MIT", False)[1] == "MIT"
    assert license_status("MIT AND LGPL-2.1-or-later", False)[0] == "review-required"
    assert license_status("Apache-2.0 WITH LLVM-exception", False)[0] == "review-required"
    assert license_status("MIT OR GPL-3.0-only", False)[1] == "MIT"
    assert license_status("MIT/Apache-2.0", False)[0] == "review-non-spdx"
    assert license_status("", False)[0] == "review-missing"


def cargo_tree(edges, enabled, package="gamorama5000-sandbox"):
    command = ["cargo", "tree", "--offline", "--locked", "--target", WINDOWS,
               "-p", package, "--no-default-features", "-e", edges,
               "--prefix", "none", "--format", "{p}|{f}"]
    if enabled:
        command.extend(["--features", enabled])
    output = subprocess.check_output(command, text=True)
    features = defaultdict(set)
    for line in output.splitlines():
        package, flags = line.split("|", 1)
        name, version, *_ = package.split()
        features[name, version.removeprefix("v")].update(
            item for item in flags.removesuffix(" (*)").split(",") if item
        )
    return output, features


def graph(metadata):
    keys = {p["id"]: (p["name"], p["version"]) for p in metadata["packages"]}
    return {
        keys[node["id"]]: (
            sorted(node["features"]),
            sorted((keys[dep["pkg"]], dep["name"], json.dumps(dep["dep_kinds"], sort_keys=True))
                   for dep in node["deps"]),
        )
        for node in metadata["resolve"]["nodes"]
    }


def locked_packages(path):
    return {(p["name"], p["version"]): p
            for p in tomllib.loads(path.read_text(encoding="utf-8"))["package"]}


def check_adopted_kira(checkpoint, full, locked, existing_graph):
    registry = locked_packages(checkpoint / "candidate-Cargo.lock")
    kira = ("kira", "0.12.6")
    assert len(registry) == 299 and registry.keys() == locked.keys()
    assert {key for key in registry if registry[key] != locked[key]} == {kira}
    assert locked[kira] == {field: value for field, value in registry[kira].items()
                            if field not in {"checksum", "source"}}
    approved = json.loads((checkpoint / "restored-metadata-full.json").read_bytes())
    assert existing_graph == graph(approved)

    vendor = Path("third_party/kira-0.12.6").resolve()
    candidates = [p for p in full["packages"] if (p["name"], p["version"]) == kira]
    assert len(candidates) == 1 and candidates[0]["source"] is None
    assert Path(candidates[0]["manifest_path"]).resolve() == vendor / "Cargo.toml"
    archive = checkpoint / "lifecycle/kira-0.12.6.crate"
    checksum = registry[kira]["checksum"]
    assert hashlib.sha256(archive.read_bytes()).hexdigest() == checksum
    patch = Path("experiments/audio/kira-lifecycle/kira-0.12.6-lifecycle.patch")
    approved_patch = "5d176a3a1b44cf4902bed2102f1f5c68f8e8ea55c3d66cf8421fc1a6998744ea"
    patch_bytes = patch.read_bytes()
    assert hashlib.sha256(patch_bytes).hexdigest() == approved_patch
    health_folder = Path("experiments/audio/kira-health")
    health = (health_folder / "kira-0.12.6-health-candidate.patch").read_bytes()
    combined = (health_folder / "kira-0.12.6-production.patch").read_bytes()
    assert hashlib.sha256(health).hexdigest() == "e56df008a936b042af545c1345beb59433c83b8bb204bedaa8b7c8f002c14445"
    assert hashlib.sha256(combined).hexdigest() == "7cdb959c65251c6947a6393dce99c53b36a755a025092f3e393a60d1dcd3d0d3"
    omitted = {".cargo-ok", ".gitignore", "Cargo.lock", "Cargo.toml.orig"}
    notices = {"LICENSE-MIT", "LICENSE-APACHE"}
    target = Path("target").resolve()
    assert target.is_relative_to(Path.cwd())
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="audit-kira-", dir=target) as temporary:
        temporary = Path(temporary).resolve()
        assert temporary.is_relative_to(target)
        replay = temporary / "kira-0.12.6"
        single = temporary / "combined" / "kira-0.12.6"
        with tarfile.open(archive) as package:
            package.extractall(temporary, filter="data")
            package.extractall(single.parent, filter="data")
        # Replay on LF source independently of checkout settings. Preserve
        # the exact external identities of both reviewed patch files.
        for source in (replay / "src").rglob("*.rs"):
            data = source.read_bytes().replace(b"\r\n", b"\n")
            source.write_bytes(data)
            (single / source.relative_to(replay)).write_bytes(data)
        for tree, delta in ((replay, patch_bytes), (replay, health), (single, combined)):
            subprocess.run(["git", "-c", "core.autocrlf=false", "-c", "core.safecrlf=false",
                            "apply", "--directory=" + tree.relative_to(Path.cwd()).as_posix(), "-"],
                           input=delta.replace(b"\r\n", b"\n"), check=True)
        expected = {p.relative_to(replay).as_posix() for p in replay.rglob("*") if p.is_file()} - omitted
        expected = {name for name in expected if not name.startswith(".github/")}
        single_files = {p.relative_to(single).as_posix() for p in single.rglob("*") if p.is_file()} - omitted
        assert expected == {name for name in single_files if not name.startswith(".github/")}
        actual = {p.relative_to(vendor).as_posix() for p in vendor.rglob("*") if p.is_file()}
        assert actual == expected | notices
        for name in expected:
            data = (replay / name).read_bytes().replace(b"\r\n", b"\n")
            assert data == (single / name).read_bytes().replace(b"\r\n", b"\n"), name
            assert data == (vendor / name).read_bytes().replace(b"\r\n", b"\n"), name
    for name in notices:
        source = patch.parent / name
        assert (vendor / name).read_bytes().replace(b"\r\n", b"\n") == source.read_bytes().replace(b"\r\n", b"\n")
    return checksum


def before_text(full, locked, out):
    """Validate the approved extension and project the historical graph for replay."""
    assert len(locked) == 305
    for key, checksum in TEXT_CHECKSUMS.items():
        assert locked[key]["checksum"] == checksum, key
    text_free_lock = {key: dict(record) for key, record in locked.items() if key not in TEXT_CHECKSUMS}
    dependencies = text_free_lock[ENGINE]["dependencies"]
    assert dependencies.count("swash") == 1
    text_free_lock[ENGINE]["dependencies"] = [name for name in dependencies if name != "swash"]
    resolved = graph(full)
    features, edges = resolved[ENGINE]
    assert "text" in features and sum(key == SWASH for key, _, _ in edges) == 1
    resolved[ENGINE] = ([name for name in features if name != "text"],
                        [edge for edge in edges if edge[0] != SWASH])
    existing = {key: node for key, node in resolved.items() if key not in TEXT_CHECKSUMS}

    engine = "gamorama5000-engine"
    enabled_raw, enabled = cargo_tree("normal,build", "text", engine)
    disabled_raw, disabled = cargo_tree("normal,build", None, engine)
    out.joinpath("windows-engine-text-tree.txt").write_text(enabled_raw, encoding="utf-8")
    out.joinpath("windows-engine-disabled-tree.txt").write_text(disabled_raw, encoding="utf-8")
    assert TEXT_CHECKSUMS.keys().isdisjoint(disabled)
    assert enabled.keys() - disabled.keys() == TEXT_CHECKSUMS.keys()
    assert enabled[SWASH] == {"std", "scale", "render"}
    return text_free_lock, existing


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="evidence output directory")
    parser.add_argument("--inventory", type=Path, default=Path("docs/DEPENDENCY_INVENTORY.csv"))
    parser.add_argument("--base", default="b928da020cb0dfcbd507e3cf091a4d55bfeb04f7")
    parser.add_argument("--audio-checkpoint", type=Path, default=Path("evidence/010b2"))
    args = parser.parse_args()
    validate_policy()
    args.output.mkdir(parents=True, exist_ok=True)

    command = ["cargo", "metadata", "--offline", "--locked", "--all-features", "--format-version", "1"]
    metadata = subprocess.check_output(command)
    (args.output / "metadata-full.json").write_bytes(metadata)
    full = json.loads(metadata)
    nodes = {node["id"]: node for node in full["resolve"]["nodes"]}
    by_id = {pkg["id"]: (pkg["name"], pkg["version"]) for pkg in full["packages"]}
    roles, targets = defaultdict(set), defaultdict(set)
    for node in nodes.values():
        for dep in node["deps"]:
            for edge in dep["dep_kinds"]:
                kind = edge["kind"] or "normal"
                roles[dep["pkg"]].add(kind)
                targets[dep["pkg"]].add(f"{kind}:{edge['target'] or '*'}")

    for name, edges, enabled in (
        ("windows-runtime-tree", "normal,no-proc-macro", "asset-png,audio-files"),
        ("windows-build-tree", "normal,build", "asset-png,audio-files"),
        ("windows-no-png-tree", "normal,no-proc-macro", None),
    ):
        raw, features = cargo_tree(edges, enabled)
        (args.output / f"{name}.txt").write_text(raw, encoding="utf-8")
        if name == "windows-runtime-tree":
            runtime = features
        elif name == "windows-build-tree":
            build = features
        else:
            disabled = features

    locked = {(p["name"], p["version"]): p for p in
              tomllib.loads(Path("Cargo.lock").read_text(encoding="utf-8"))["package"]}
    previous = {(p["name"], p["version"]): p for p in tomllib.loads(
        subprocess.check_output(["git", "show", args.base + ":Cargo.lock"]).decode()
    )["package"]}
    assert set(by_id.values()) == set(locked)
    assert previous.keys() <= locked.keys()
    checkpoint = args.audio_checkpoint
    historical_lock, historical_graph = before_text(full, locked, args.output)
    kira_checksum = check_adopted_kira(checkpoint, full, historical_lock, historical_graph)
    # Re-run 010B.1's original assertions against its retained lock and
    # the current PNG-only target tree, independently of audio.
    png_locked = {(p["name"], p["version"]): p for p in tomllib.loads(
        subprocess.check_output(["git", "show", "41802e14928880b7a0dab45730def34564851f50:Cargo.lock"]).decode()
    )["package"]}
    assert previous.keys() <= png_locked.keys()
    assert [k for k in previous if previous[k] != png_locked[k]] == [("gamorama5000-engine", "0.1.0")]
    new = png_locked.keys() - previous.keys()
    assert len(new) == 9
    _, png_runtime = cargo_tree("normal,no-proc-macro", "asset-png")
    assert png_runtime.keys() - disabled.keys() == new - {("zlib-rs", "0.6.9")}
    png_id, = [i for i, k in by_id.items() if k == ("png", "0.18.1")]
    assert not nodes[png_id]["features"]
    assert not png_runtime["png", "0.18.1"]
    assert ("zlib-rs", "0.6.9") not in build
    assert "rust_backend" in png_runtime["flate2", "1.1.11"]
    assert all(k[0] not in {"kira", "cpal", "symphonia", "image"} for k in png_locked)
    assert all(k[0] not in {"kira", "cpal", "symphonia", "png"} for k in disabled)
    audio = historical_lock.keys() - png_locked.keys()
    assert len(audio) == 32
    legacy = {(r["package"], r["version"]): r for r in csv.DictReader(
        (checkpoint / "package-license-review.csv").open(encoding="utf-8"))}
    mpl = {(r["package"], r["version"]): r for r in csv.DictReader(
        (checkpoint / "mpl-covered-source.csv").open(encoding="utf-8"))}
    assert len(legacy) == 16 and len(mpl) == 9
    for key, record in mpl.items():
        assert record["sha256"] == locked[key]["checksum"]
        assert hashlib.sha256((checkpoint / "mpl-source" / record["archive"]).read_bytes()).hexdigest() == record["sha256"]
    rows, newly_resolved, audio_resolved, text_resolved = [], [], [], []
    for pkg in sorted(full["packages"], key=lambda p: (p["name"], p["version"])):
        package_id = pkg["id"]
        name, version = key = by_id[package_id]
        own = package_id in full["workspace_members"]
        expression = pkg["license"] or ""
        status, permitted_option, terms = license_status(expression, own)
        source_dir = Path(pkg["manifest_path"]).parent
        notice_files = sorted(p.name for p in source_dir.iterdir()
                              if not own and p.is_file() and
                              re.match(r"(?:LICEN[SC]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE|PATENTS)", p.name, re.I))
        if pkg["license_file"] and pkg["license_file"] not in notice_files:
            notice_files.append(pkg["license_file"])
        checksum = locked[key].get("checksum", "")
        if key in legacy:
            record = legacy[key]
            assert record["archive_sha256"] == checksum and record["declared"] == expression
            status, permitted_option, terms = "reviewed-exact-version", record["verified_option"], record["requirements"]
        if key in mpl:
            assert expression == "MPL-2.0"
            status, permitted_option = "approved-scoped-exception", "MPL-2.0"
            terms = "Preserve notices and make exact covered source available to executable recipients."
        if key in TEXT_CHECKSUMS or key in {("bytemuck", "1.25.2"), ("bytemuck_derive", "1.12.1")}:
            assert ("MIT",) in alternatives(expression)
            permitted_option, terms = "MIT", TERMS["MIT"]
        if key == SWASH:
            assert checksum == TEXT_CHECKSUMS[SWASH]
            status, permitted_option = "approved-scoped-exception", "MIT AND Unicode-3.0"
            terms = ("Retain Swash MIT and Unicode notices and observe name-use restrictions. "
                     "Preserve Unicode 13.0.0 data provenance and the historical Unicode-DFS-2016 reference.")
        modified = key == ("kira", "0.12.6")
        if modified:
            assert not own and not checksum
            status = "permitted-modified-third-party"
        row = dict(package=name, version=version, license_expression=expression,
                   status=status, permitted_option=permitted_option, terms=terms,
                   packaged_notice_files="; ".join(notice_files),
                   repository_or_source=pkg["repository"] or pkg["source"] or "workspace",
                   checksum=checksum, original_registry_checksum=kira_checksum if modified else "",
                   resolved_source="third_party/kira-0.12.6" if modified else pkg["source"] or "workspace",
                   rust_version=pkg["rust_version"] or "",
                   resolved_edge_kinds="; ".join(sorted(roles[package_id])),
                   resolved_direct_edge_targets="; ".join(sorted(targets[package_id])),
                   resolved_features="; ".join(sorted(nodes[package_id]["features"])),
                   windows_mode=("normal" if key in runtime else
                                 "build-or-host" if key in build else "inactive"),
                   windows_enabled_features="; ".join(sorted(build.get(key, ()))),
                   windows_normal_without_asset_png=key in disabled,
                   added_in_010b1=key in new, added_in_010b2=key in audio)
        if key in new or (key in audio and not modified) or key in TEXT_CHECKSUMS:
            assert not status.startswith("review-")
            registry = source_dir.parents[2]
            archive = registry / "cache" / source_dir.parent.name / f"{name}-{version}.crate"
            assert hashlib.sha256(archive.read_bytes()).hexdigest() == checksum, key
        if key in new:
            newly_resolved.append(row)
        if key in audio:
            audio_resolved.append(row)
        if key in TEXT_CHECKSUMS:
            text_resolved.append(row)
        rows.append(row)

    for path, records in (
        (args.inventory, rows), (args.output / "png-resolved.csv", newly_resolved),
        (args.output / "audio-resolved.csv", audio_resolved),
        (args.output / "text-resolved.csv", text_resolved),
    ):
        with path.open("w", encoding="utf-8", newline="") as output:
            writer = csv.DictWriter(output, list(rows[0]), lineterminator="\n")
            writer.writeheader()
            writer.writerows(records)
        with path.open(encoding="utf-8", newline="") as output:
            assert len(list(csv.DictReader(output))) == len(records)
    print(f"{len(rows)} locked records. Windows normal: {len(runtime)}. "
          f"Windows normal or host/build: {len(build)}. Baseline Windows normal: {len(disabled)}.")
    print("Statuses:", dict(Counter(row["status"] for row in rows)))
    for row in rows:
        if row["status"].startswith("review-"):
            print(row["package"], row["version"], row["license_expression"], row["windows_mode"])
    print("Historical PNG checks, adopted audio graph, approved Kira patch replays, and scoped text graph and license assertions passed.")


if __name__ == "__main__":
    main()
