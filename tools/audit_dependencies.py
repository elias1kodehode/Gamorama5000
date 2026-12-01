"""Generate the dependency inventory from locked Cargo metadata and Windows trees."""
import argparse
import csv
import hashlib
import json
import re
import subprocess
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


def cargo_tree(edges, enabled):
    command = ["cargo", "tree", "--offline", "--locked", "--target", WINDOWS,
               "-p", "gamorama5000-sandbox", "--no-default-features", "-e", edges,
               "--prefix", "none", "--format", "{p}|{f}"]
    if enabled:
        command.extend(["--features", "asset-png"])
    output = subprocess.check_output(command, text=True)
    features = defaultdict(set)
    for line in output.splitlines():
        package, flags = line.split("|", 1)
        name, version, *_ = package.split()
        features[name, version.removeprefix("v")].update(
            item for item in flags.removesuffix(" (*)").split(",") if item
        )
    return output, features


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="evidence output directory")
    parser.add_argument("--inventory", type=Path, default=Path("docs/DEPENDENCY_INVENTORY.csv"))
    parser.add_argument("--base", default="b928da020cb0dfcbd507e3cf091a4d55bfeb04f7")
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
        ("windows-runtime-tree", "normal,no-proc-macro", True),
        ("windows-build-tree", "normal,build", True),
        ("windows-no-png-tree", "normal,no-proc-macro", False),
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
    assert [k for k in previous if previous[k] != locked[k]] == [("gamorama5000-engine", "0.1.0")]
    new = locked.keys() - previous.keys()
    assert len(new) == 9
    assert runtime.keys() - disabled.keys() == new - {("zlib-rs", "0.6.9")}
    png_id, = [i for i, k in by_id.items() if k == ("png", "0.18.1")]
    assert not nodes[png_id]["features"]
    assert not runtime["png", "0.18.1"]
    assert ("zlib-rs", "0.6.9") not in build
    assert "rust_backend" in runtime["flate2", "1.1.11"]
    assert all(k[0] not in {"kira", "cpal", "symphonia", "image"} for k in locked)
    rows, newly_resolved = [], []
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
        row = dict(package=name, version=version, license_expression=expression,
                   status=status, permitted_option=permitted_option, terms=terms,
                   packaged_notice_files="; ".join(notice_files),
                   repository_or_source=pkg["repository"] or pkg["source"] or "workspace",
                   checksum=checksum, rust_version=pkg["rust_version"] or "",
                   resolved_edge_kinds="; ".join(sorted(roles[package_id])),
                   resolved_direct_edge_targets="; ".join(sorted(targets[package_id])),
                   resolved_features="; ".join(sorted(nodes[package_id]["features"])),
                   windows_mode=("normal" if key in runtime else
                                 "build-or-host" if key in build else "inactive"),
                   windows_enabled_features="; ".join(sorted(build.get(key, ()))),
                   windows_normal_without_asset_png=key in disabled,
                   added_in_010b1=key in new)
        if key in new:
            assert status == "permitted-alternative"
            registry = source_dir.parents[2]
            archive = registry / "cache" / source_dir.parent.name / f"{name}-{version}.crate"
            assert hashlib.sha256(archive.read_bytes()).hexdigest() == checksum, key
            newly_resolved.append(row)
        rows.append(row)

    for path, records in ((args.inventory, rows), (args.output / "png-resolved.csv", newly_resolved)):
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
        if row["status"].startswith("review"):
            print(row["package"], row["version"], row["license_expression"], row["windows_mode"])
    print("SPDX examples, exact lock scope, all nine new archive checksums and PNG feature assertions passed.")


if __name__ == "__main__":
    main()
