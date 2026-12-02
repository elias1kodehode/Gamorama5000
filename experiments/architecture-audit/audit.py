"""Snapshot-based, lexical Rust architecture audit. Run from the repository root."""
import argparse
import csv
from dataclasses import asdict, dataclass
from functools import lru_cache
import io
import json
from pathlib import Path, PurePosixPath
import re
import subprocess

ROOT = "crates/engine/src/"
TOKEN = re.compile(
    r'(?P<ignore>//[^\n]*|/\*.*?\*/|(?:b?r)(?P<hashes>\#{0,255})".*?"(?P=hashes)|'
    r'(?:[bc])?"(?:\\.|[^"\\])*"|b?\'(?:\\.|[^\'\\])\')'
    r'|r\#[A-Za-z_]\w*|[A-Za-z_]\w*|::|[^\s]',
    re.S,
)
EPHEMERAL = {"tests", "file_tests", "observations"}
SUBSYSTEMS = {
    "application": "Application/window", "assets": "Asset paths", "audio": "Audio core",
    "drawing": "Drawing/geometry", "ecs": "ECS", "input": "Input", "physics": "Physics core",
    "profiling": "Profiling", "rendering": "Graphics/renderer", "scene": "Scene model",
    "texture": "Textures", "timing": "Timing", "transform": "Transforms/camera",
}
SPECIAL = {
    ("assets", "png"): ("PNG assets", "asset-png"),
    ("physics", "runtime"): ("Physics runtime", ""),
    ("scene", "codec"): ("Scene codecs/activation", ""),
    ("scene", "instance"): ("Scene codecs/activation", ""),
    ("scene", "physics"): ("Scene physics", ""),
    ("scene", "json"): ("Scene JSON", "scene-json"),
    ("scene", "physics", "json"): ("Scene physics", "scene-json"),
    ("audio", "native"): ("Native audio", "not(target_arch = wasm32)"),
    ("audio", "files"): ("Sound files", "audio-files"),
}
PUBLIC = {"winit", "wgpu", "kira", "cpal", "serde", "serde_json", "png", "symphonia", "pollster"}
FOUNDATION = PUBLIC | {"std", "core", "alloc"}


@dataclass(frozen=True, order=True)
class Edge:
    path: str
    line: int
    source_module: str
    target_module: str
    source: str
    target: str
    category: str
    condition: str
    reference: str
    purpose: str
    confidence: str = "lexical"


def git(*args):
    return subprocess.check_output(["git", *args])


def snapshot(revision):
    names = git("ls-tree", "-r", "--name-only", revision, "--", ROOT).decode().splitlines()
    return {name: git("show", f"{revision}:{name}").decode() for name in names if name.endswith(".rs")}


def module_of(name):
    parts = PurePosixPath(name.removeprefix(ROOT)).with_suffix("").parts
    return () if parts == ("lib",) else parts[:-1] if parts[-1] == "mod" else parts


def group(path):
    if not path:
        return "Engine facade"
    if path[0] in FOUNDATION:
        return "Rust" if path[0] in {"std", "core", "alloc"} else path[0]
    for prefix, (label, _) in sorted(SPECIAL.items(), key=lambda item: -len(item[0])):
        if path[:len(prefix)] == prefix:
            return label
    return SUBSYSTEMS.get(path[0], path[0])


def inherited(path):
    flags = [feature for prefix, (_, feature) in SPECIAL.items()
             if feature and path[:len(prefix)] == prefix]
    return ", ".join(dict.fromkeys([*([path[0]] if path and path[0] in {"audio", "profiling"} else []),
                                    *flags]))


def tokens(source):
    line = 1
    pos = 0
    for match in TOKEN.finditer(source):
        line += source.count("\n", pos, match.start())
        if not match.group().startswith(("//", "/*")):
            yield match.group().removeprefix("r#"), line
        line += match.group().count("\n")
        pos = match.end()


def import_leaves(parts, prefix=()):
    """Parse aliases and nested use groups, including a group's self name."""
    if not parts:
        return
    if "{" in parts:
        opening = parts.index("{")
        stem = prefix + tuple(x for x in parts[:opening] if x != "::")
        depth, first = 0, opening + 1
        for index in range(first, len(parts)):
            part = parts[index]
            if depth == 0 and part in {",", "}"}:
                yield from import_leaves(parts[first:index], stem)
                first = index + 1
            if part == "{":
                depth += 1
            elif part == "}":
                depth -= 1
        return
    split = parts.index("as") if "as" in parts else len(parts)
    leaf = tuple(x for x in parts[:split] if x != "::")
    path = prefix if prefix and leaf == ("self",) else prefix + leaf
    if path:
        yield path, parts[split + 1] if split < len(parts) else path[-1]


def imports(stream):
    for index, (word, line) in enumerate(stream):
        if word != "use":
            continue
        end = index + 1
        while end < len(stream) and stream[end][0] != ";":
            end += 1
        lead = stream[index - 1][0] if index else ""
        if lead in {"impl", "+", "=", "<", "(", ","}:
            continue
        visibility = "public-reexport" if lead == "pub" else "import"
        yield index, end, line, visibility, list(import_leaves([t[0] for t in stream[index + 1:end]]))


def configured_lines(stream):
    """Approximate cfg scopes from attributes and token-balanced items."""
    pending = []
    scope = []
    result = {}
    for index, (word, line) in enumerate(stream):
        if word == "#" and stream[index + 1:index + 3] and [v for v, _ in stream[index + 1:index + 3]] == ["[", "cfg"]:
            end = next((j for j in range(index + 3, len(stream)) if stream[j][0] == "]"), index)
            attribute = "".join(v for v, _ in stream[index + 4:end - 1])
            if attribute:
                pending.append((end, attribute))
        result[index] = ", ".join(dict.fromkeys([*(flag for _, flags in scope for flag in flags),
                                                *(flag for _, flag in pending)]))
        if word == "{":
            scope.append((index, [flag for _, flag in pending]))
            pending.clear()
        elif word == "}" and scope:
            scope.pop()
        elif word in {";", ","}:
            pending.clear()
    return result


def condition(*parts):
    return ", ".join(dict.fromkeys(item for part in parts for item in (part,) if item))


def analyze(sources):
    modules = {module_of(file): file for file in sources}
    parsed = {file: list(tokens(src)) for file, src in sources.items()}
    import_sets = {file: list(imports(stream)) for file, stream in parsed.items()}
    exported = {}
    root = modules.get(())
    for _, _, _, visibility, leaves in import_sets.get(root, []):
        if visibility == "public-reexport":
            for path, name in leaves:
                exported[name] = path

    def resolve(path, here):
        if path[0] in FOUNDATION:
            return path
        if path[0] == "crate":
            path = path[1:]
        elif path[0] == "self":
            return here + path[1:]
        elif path[0] == "super":
            while path and path[0] == "super":
                here, path = here[:-1], path[1:]
            return here + path
        elif here + path[:1] in modules:
            return here + path
        elif len(path) == 1 and here:
            return here + path
        if path and path[0] in exported:
            return exported[path[0]] + path[1:]
        return path

    @lru_cache(maxsize=None)
    def target(path):
        if not path:
            return None
        if path[0] in FOUNDATION:
            return path[:1]
        for length in range(len(path), 0, -1):
            if path[:length] in modules:
                return path[:length]
        return None

    edges, inventory, unresolved = set(), [], set()
    for file, stream in parsed.items():
        here = module_of(file)
        source_group = group(here)
        flags = inherited(here)
        inventory.append({
            "path": file, "module": "::".join(here) or "(root)", "subsystem": source_group,
            "inherited_condition": flags, "test_path": bool(set(here) & EPHEMERAL),
            "module_declarations": [
                {"line": line, "name": stream[i+1][0],
                 "public": i > 0 and stream[i-1][0] == "pub"}
                for i, (token, line) in enumerate(stream) if token == "mod" and i + 2 < len(stream)
                and stream[i+2][0] in {"{", ";"}],
            "declared_pub_proxy": len(re.findall(r"\bpub\s+(?:async\s+|const\s+|unsafe\s+)*(?:fn|struct|enum|trait|type|const|static)\s+",
                                                 " ".join(value for value, _ in stream))),
        })
        if set(here) & EPHEMERAL:
            continue
        attrs = configured_lines(stream)
        ranges, aliases = set(), {}
        for i, end, line, kind, leaves in import_sets[file]:
            ranges.update(range(i, end + 1))
            for leaf, alias in leaves:
                path = resolve(leaf, here)
                endpoint = target(path)
                if endpoint is None:
                    if leaf[0] in {"crate", "self", "super"}:
                        unresolved.add((file, line, "::".join(leaf)))
                    continue
                aliases[alias] = path
                if endpoint != here:
                    category = ("facade-reexport" if kind == "public-reexport" and endpoint[0] not in FOUNDATION
                                and endpoint[:len(here)] == here else kind)
                    edges.add(Edge(file, line, "::".join(here), "::".join(endpoint),
                                   source_group, group(endpoint), category, condition(flags, attrs[i]),
                                   "::".join(leaf), "name import" if kind == "import" else "name forwarded by public re-export"))
        # Public headers and public named fields are conservative candidates.
        for i, (word, line) in enumerate(stream):
            if word != "pub" or i in ranges or i + 1 == len(stream):
                continue
            lead = stream[i + 1][0]
            field = i + 2 < len(stream) and stream[i + 2][0] == ":"
            if lead not in {"fn", "type", "struct", "enum", "trait", "const", "async", "unsafe", "static"} and not field:
                continue
            for j in range(i + 1, len(stream)):
                token = stream[j][0]
                if token in {"{", ";", "}", ","} and (token != "," or field):
                    break
                path = aliases.get(token)
                endpoint = target(path or (token,))
                if endpoint and endpoint != here and (path or token in PUBLIC):
                    edges.add(Edge(file, stream[j][1], "::".join(here), "::".join(endpoint),
                                   source_group, group(endpoint), "public-header-candidate",
                                   condition(flags, attrs[i]), token, "type name mentioned in a public header"))
        for i, (word, line) in enumerate(stream):
            if i in ranges or i + 2 >= len(stream) or stream[i + 1][0] != "::":
                continue
            if i and stream[i - 1][0] == "::":
                continue
            if not (word in {"crate", "self", "super"} or word in FOUNDATION or word in aliases
                    or here + (word,) in modules):
                continue
            end = i + 1
            while end + 1 < len(stream) and stream[end][0] == "::" and stream[end + 1][0].isidentifier():
                end += 2
            parts = tuple(t[0] for t in stream[i:end:2])
            if len(parts) < 2:
                continue
            path = aliases[word] + parts[1:] if word in aliases else resolve(parts, here)
            endpoint = target(path)
            if endpoint and endpoint != here:
                edges.add(Edge(file, line, "::".join(here), "::".join(endpoint), source_group,
                               group(endpoint), "qualified-path", condition(flags, attrs[i]),
                               "::".join(parts), "qualified reference (may be type, value or macro)"))
            elif word == "crate":
                unresolved.add((file, line, "::".join(parts)))
    return sorted(edges), inventory, sorted(unresolved)


def components(nodes, links):
    """Mutual reachability on this bounded audit graph."""
    outgoing = {node: set() for node in nodes}
    for source, target in links:
        outgoing[source].add(target)
    reachable = {}
    for start in outgoing:
        seen, pending = set(), [start]
        while pending:
            node = pending.pop()
            if node not in seen:
                seen.add(node)
                pending.extend(outgoing[node] - seen)
        reachable[start] = seen
    groups = {tuple(sorted(node for node in reachable[start] if start in reachable[node]))
              for start in outgoing}
    return sorted([*group] for group in groups if len(group) > 1)


def decision(edge, policy):
    if (edge.source == edge.target or edge.category == "facade-reexport"
            or "test" in edge.condition.split(", ")):
        return None
    blocked = policy["forbidden"].get(edge.source, [])
    if edge.target in blocked or ("*" in blocked and edge.target != "Rust"):
        return "error", "proposed forbidden dependency"
    if edge.target in policy["backend_types"] and edge.category in {"public-reexport", "public-header-candidate"}:
        level = "error" if edge.category == "public-reexport" else "unresolved"
        return level, "backend type may cross public boundary"
    return None


def csv_text(rows):
    output = io.StringIO(newline="")
    writer = csv.writer(output, lineterminator="\n")
    writer.writerows(rows)
    return output.getvalue()


def write_json(path, payload):
    path.write_text(json.dumps(payload, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def report(out, revision, edges, inventory, unresolved, policy):
    out.mkdir(exist_ok=True, parents=True)
    write_json(out / "source-inventory.json", inventory)
    write_json(out / "source-edges.json", [asdict(edge) for edge in edges])
    write_json(out / "public-candidates.json", [asdict(e) for e in edges
                                             if e.category.startswith("public") or e.category == "facade-reexport"])
    source_links = [e for e in edges if e.source_module and e.target not in FOUNDATION and e.target != "Rust"
                    and e.category not in {"public-header-candidate", "facade-reexport"}
                    and "test" not in e.condition.split(", ")]
    tiers = sorted({item["subsystem"] for item in inventory if item["module"] != "(root)"})
    links = {(e.source, e.target) for e in source_links if e.source != e.target}
    modules = {(e.source_module, e.target_module) for e in source_links}
    cycle_data = {
        "revision": revision,
        "modules": components({node for link in modules for node in link}, modules),
        "subsystems": components(tiers, links),
        "subsystem_edges": sorted(links),
    }
    write_json(out / "cycles.json", cycle_data)
    metrics = [["subsystem", "fan_in_Ca", "fan_out_Ce", "instability", "declared_pub_proxy"]]
    for name in tiers:
        incoming = sum(target == name for _, target in links)
        outgoing = sum(source == name for source, _ in links)
        public = sum(i["declared_pub_proxy"] for i in inventory if i["subsystem"] == name and not i["test_path"])
        metrics.append([name, incoming, outgoing, round(outgoing / (incoming + outgoing), 4)
                        if incoming + outgoing else "N/A", public])
    (out / "metrics.csv").write_text(csv_text(metrics), encoding="utf-8")
    findings = [{"path": p, "line": n, "reference": ref, "severity": "unresolved",
                 "reason": "local path has no indexed module endpoint"} for p, n, ref in unresolved]
    for edge in edges:
        result = decision(edge, policy)
        if result:
            findings.append(dict(asdict(edge), severity=result[0], reason=result[1]))
    for cycle in cycle_data["subsystems"]:
        status = "warning" if cycle in policy["reviewed_cycles"] else "error"
        findings.append({"severity": status, "reason": "subsystem SCC", "members": cycle,
                         "references": [asdict(e) for e in source_links if e.source != e.target
                                        and e.source in cycle and e.target in cycle]})
    write_json(out / "checker.json", findings)
    print(f"{len(inventory)} Rust files, {len(edges)} edge locations, {len(links)} subsystem pairs.")
    for severity in ("error", "warning", "unresolved"):
        print(f"{severity}: {sum(f['severity'] == severity for f in findings)}")
    return any(f["severity"] == "error" for f in findings)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--revision", default="HEAD")
    parser.add_argument("--working-tree", action="store_true", help="read candidate source including new .rs files")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--strict", action="store_true", help="exit 1 on proposed-policy errors")
    args = parser.parse_args()
    revision = git("rev-parse", args.revision).decode().strip()
    if args.working_tree:
        sources = {p.as_posix(): p.read_text(encoding="utf-8") for p in Path(ROOT).rglob("*.rs")}
        revision += "+working-tree"
    else:
        sources = snapshot(revision)
    policy = json.loads(Path(__file__).with_name("policy.json").read_text(encoding="utf-8"))
    failed = report(args.out, revision, *analyze(sources), policy)
    return int(args.strict and failed)


if __name__ == "__main__":
    raise SystemExit(main())
