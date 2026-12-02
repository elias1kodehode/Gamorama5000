"""Verify curated anchors and build separate public/runtime graphs and the matrix."""
import argparse
from collections import defaultdict
import csv
import json
from pathlib import Path
import posixpath
import shutil

from audit import ROOT, csv_text, git, write_json


def verified(revision):
    path = Path(__file__).with_name("verified-edges.tsv")
    with path.open(encoding="utf-8", newline="") as stream:
        records = list(csv.DictReader(stream, delimiter="\t"))
    source_cache = {}
    for record in records:
        file = posixpath.normpath(ROOT + record["file"])
        if file not in source_cache:
            source_cache[file] = git("show", f"{revision}:{file}").decode().splitlines()
        matches = [(number, line.strip()) for number, line in enumerate(source_cache[file], 1)
                   if record["anchor"] in line]
        if not matches:
            raise ValueError(f"Missing anchor: {file}: {record['anchor']}")
        record["source_location"] = f"{file}:{matches[0][0]}"
        record["excerpt"] = matches[0][1]
        record["confidence"] = "manually verified anchor"
    return records


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--revision", default="HEAD")
    parser.add_argument("--graphs", type=Path, required=True)
    args = parser.parse_args()
    out = args.graphs
    revision = git("rev-parse", args.revision).decode().strip()
    cycles = json.loads((out / "cycles.json").read_text(encoding="utf-8"))
    if cycles["revision"] != revision:
        parser.error("graph revision differs from the curated anchor revision")
    records = verified(revision)
    links = defaultdict(set)
    for e in json.loads((out / "source-edges.json").read_text(encoding="utf-8")):
        if not e["source_module"] or e["source"] == e["target"] or "test" in e["condition"].split(", "):
            continue
        if e["category"] in {"facade-reexport", "public-header-candidate"}:
            continue
        pair = (e["source"], e["target"])
        category = "S" if e["target"] == "Rust" else "I"
        links[pair].add(category)
        if e["condition"]:
            links[pair].add("O")
    for entry in records:
        key = (entry["source"], entry["target"])
        category = {"public": "P", "runtime": "R", "source": "S" if entry["target"] == "Rust" else "I"}
        links[key].add(category[entry["kind"]])
        if entry["condition"] not in {"always", "mixed"}:
            links[key].add("O")
    for kind in ("public", "runtime", "source"):
        write_json(out / f"{kind}-verified.json", {"revision": revision,
                   "scope": "manually verified representative edges", "edges": [r for r in records if r["kind"] == kind]})
    rows = sorted({source for source, _ in links})
    columns = sorted({target for _, target in links} | set(rows))
    categories = [{"dependent": source, "dependency": target, "categories": sorted(flags)}
                  for (source, target), flags in sorted(links.items())]
    write_json(out / "matrix.json", {
        "revision": revision, "direction": "dependent row to dependency column", "rows": rows, "columns": columns,
        "legend": {"I": "lexical implementation signal", "S": "shared Rust foundation",
                   "O": "at least one condition-marked reference", "P": "manually verified public API",
                   "R": "manually verified runtime coordination", ".": "no evidence in this analysis"},
        "nonempty_cells": categories,
    })
    table = [["dependent / dependency", *columns]]
    for source in rows:
        table.append([source, *["".join(sorted(links.get((source, target), ()))) or "." for target in columns]])
    (out / "matrix.csv").write_text(csv_text(table), encoding="utf-8")
    diagrams = out / "diagrams"
    diagrams.mkdir(exist_ok=True)
    for diagram in Path(__file__).with_name("diagrams").glob("*.mmd"):
        shutil.copyfile(diagram, diagrams / diagram.name)
    print(f"Verified {len(records)} anchors; {len(categories)} matrix cells contain evidence.")


if __name__ == "__main__":
    main()
