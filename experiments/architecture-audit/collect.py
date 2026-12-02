"""Collect locked Cargo graphs and verify protected paths and historical evidence."""
import argparse
from hashlib import file_digest
import json
from pathlib import Path
import subprocess
from zipfile import ZipFile

from audit import csv_text, git, write_json

REVISION = "066b93c7918fcb0c0700debc991afc5e9ddd781d"
PLATFORM = "x86_64-pc-windows-msvc"
FLAGS = [(), ("audio",), ("audio-files",), ("asset-png",), ("scene-json",), ("profiling",),
         ("asset-png", "audio", "audio-files", "profiling", "scene-json")]
SEALS = ["evidence/h004/historical.sha256", "evidence/010b2/production/release-artifacts.sha256",
         "evidence/010b3/final.sha256", "evidence/010c/final.sha256",
         "evidence/010c1/stage-a.sha256", "evidence/010c1/stage-b/final.sha256"]


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def output(command, path):
    result = subprocess.run(command, capture_output=True)
    path.write_bytes(result.stdout)
    path.with_suffix(".stderr.log").write_bytes(result.stderr)
    if result.returncode:
        raise RuntimeError(f"{command!r} exited {result.returncode}. See {path}")
    return result.stdout


def cargo_graph(out):
    out.mkdir(parents=True, exist_ok=True)
    args = ["cargo", "metadata", "--offline", "--locked", "--format-version", "1", "--all-features"]
    data = json.loads(output(args, out / "metadata-all-targets.json"))
    packages = {package["id"]: package for package in data["packages"]}
    meta = []
    for item in data["resolve"]["nodes"]:
        for edge in item["deps"]:
            meta.append({"dependent": item["id"], "dependency": edge["pkg"], "name": edge["name"],
                         "kinds": edge["dep_kinds"]})
    write_json(out / "package-graph.json", {
        "scope": "Cargo metadata all features, all target predicates; package IDs disambiguate versions",
        "nodes": [{key: package[key] for key in ("id", "name", "version", "source", "license", "features")}
                  for package in sorted(packages.values(), key=lambda p: p["id"])],
        "active_features": {item["id"]: item["features"] for item in data["resolve"]["nodes"]},
        "edges": sorted(meta, key=lambda e: (e["dependent"], e["dependency"], e["name"])),
        "workspace_members": sorted(data["workspace_members"]),
    })
    tree = ["cargo", "tree", "--offline", "--locked", "-p", "gamorama5000-engine", "--no-default-features",
            "--target", PLATFORM]
    csv_rows = [["engine_features", "windows_normal_unique_including_engine", "direct_normal_packages"]]
    for flags in FLAGS:
        label = "+".join(flags) if flags else "no-default"
        flags_args = ["--features", ",".join(flags)] if flags else []
        base = tree + flags_args
        graph = (base + ["-e", "normal", "--prefix", "none", "--format", "{p}"])
        raw = output(graph, out / f"{label}-normal.txt").decode()
        direct = output(graph + ["--depth", "1"], out / f"{label}-direct.txt").decode().splitlines()[1:]
        output(base + ["-e", "features"], out / f"{label}-features.txt")
        unique = {line.removesuffix(" (*)") for line in raw.splitlines() if line}
        csv_rows.append([label, len(unique), "; ".join(direct)])
    (out / "features.csv").write_text(csv_text(csv_rows), encoding="utf-8")
    write_json(out / "commands.json", {"metadata": args, "tree_base": tree, "feature_runs": FLAGS,
                                        "tree_views": ["normal", "direct normal", "features"]})
    print(f"{len(packages)} packages in all-target Cargo metadata; {len(meta)} package dependency records.")


def protected(out):
    head = git("rev-parse", "HEAD").decode().strip()
    assert head == REVISION, head
    assert not git("diff", "--cached", "--name-only")
    assert not git("diff", "HEAD", "--name-only"), "baseline tracked paths changed"
    names = git("ls-files", "--others", "--exclude-standard", "-z").decode().split("\0")
    names = sorted(filter(None, names))
    allowed = {"docs/ARCHITECTURE_AUDIT.md", "docs/ARCHITECTURE_DEPENDENCY_POLICY.md"}
    assert all(name in allowed or name.startswith("experiments/architecture-audit/") for name in names), names
    git("diff", "--check")
    git("check-ignore", "evidence/h005/validation/manifest.json", "REVIEW.md", "target/h005-isolation/")
    regenerated = Path("evidence/h005/dependencies/DEPENDENCY_INVENTORY.csv").read_bytes().replace(b"\r\n", b"\n")
    assert regenerated == Path("docs/DEPENDENCY_INVENTORY.csv").read_bytes().replace(b"\r\n", b"\n")
    verified = {}
    for manifest in SEALS:
        count = 0
        for row in Path(manifest).read_text(encoding="utf-8-sig").splitlines():
            checksum, name = row.split("  ", 1)
            assert digest(Path(name)) == checksum, (manifest, name)
            count += 1
        verified[manifest] = count
    for seal in ("h003", "h004"):
        with ZipFile(f"evidence/{seal}.zip") as archive:
            assert archive.testzip() is None
            count = 0
            for member in archive.infolist():
                if member.is_dir():
                    continue
                name = Path(member.filename)
                if seal == "h004" and name.parts[1] == "tools":
                    expected = git("show", "HEAD:" + "/".join(name.parts[1:]))
                    assert archive.read(member).replace(b"\r\n", b"\n") == expected, name
                else:
                    assert archive.read(member) == (Path("evidence") / name).read_bytes(), name
                count += 1
            verified[f"evidence/{seal}.zip"] = count
    assert digest(Path("evidence/h004.zip")) == "748a41c75eedf8cec779304ec87a26e0b70d9677805b2b7b5b44035892609276"
    archive_integrity = {}
    for name in ("008b4.zip", "009b2b.zip"):
        path = Path("evidence") / name
        with ZipFile(path) as archive:
            assert archive.testzip() is None, name
            archive_integrity[str(path.as_posix())] = {"sha256_observed": digest(path),
                                                      "crc_entries": len(archive.infolist())}
    for name in names:
        raw = Path(name).read_text(encoding="utf-8")
        assert raw.endswith("\n") and all(line.rstrip() == line for line in raw.splitlines()), name
    result = {"head": head, "index": "unchanged", "tracked": "unchanged", "new_paths": names,
              "historical_hash_or_zip_checks": verified, "additional_zip_integrity": archive_integrity,
              "inventory": "byte-identical after newline normalization",
              "ignored": ["REVIEW.md", "evidence/h005/", "target/h005-isolation/"],
              "git_diff_check": "passed", "new_file_whitespace": "passed"}
    write_json(out / "protected.json", result)
    print(f"{len(names)} new files within scope. {sum(verified.values())} seal records checked.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=("cargo", "protected"))
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    {"cargo": cargo_graph, "protected": protected}[args.operation](args.out)


if __name__ == "__main__":
    main()
