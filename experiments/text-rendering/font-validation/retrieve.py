"""Retrieve only the approved registry archives and seed their isolated lock."""

import hashlib
import io
import json
import os
from pathlib import Path
import tarfile
import tomllib
from urllib.request import urlopen


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
EVIDENCE = ROOT / "evidence/011d2a1/registry"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
PRIVATE_CARGO = ROOT / "target/011d2a1/cargo-home"

# Expected active dependencies at the approved Windows target. Cargo must
# validate the pinned lock and report its actual features independently.
PINS = {
    "swash": ("0.2.10", ("skrifa", "yazi", "zeno")),
    "skrifa": ("0.42.1", ("bytemuck", "read-fonts")),
    "read-fonts": ("0.39.2", ("bytemuck", "font-types")),
    "font-types": ("0.11.3", ("bytemuck",)),
    "yazi": ("0.2.1", ()),
    "zeno": ("0.3.3", ()),
    "bytemuck": ("1.25.2", ("bytemuck_derive",)),
    "bytemuck_derive": ("1.12.1", ("proc-macro2", "quote", "syn")),
    "proc-macro2": ("1.0.107", ("unicode-ident",)),
    "quote": ("1.0.47", ("proc-macro2",)),
    "syn": ("3.0.10", ("proc-macro2", "quote", "unicode-ident")),
    "unicode-ident": ("1.0.27", ()),
}


def publish(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        if path.read_bytes() != data:
            raise ValueError(f"Conflicting existing bytes at {path}")
        return
    pending = path.with_suffix(path.suffix + ".part")
    pending.write_bytes(data)
    os.replace(pending, path)


def fetch(url, cap):
    with urlopen(url, timeout=30) as response:
        data = response.read(cap + 1)
    if len(data) > cap:
        raise ValueError(f"Response exceeds {cap} bytes: {url}")
    return data


def registry_row(name, version):
    directory = f"3/{name[0]}" if len(name) == 3 else f"{name[:2]}/{name[2:4]}"
    url = f"https://index.crates.io/{directory}/{name}"
    path = EVIDENCE / "index" / f"{name}-{version}.json"
    if path.exists():
        return url, json.loads(path.read_bytes())
    rows = map(json.loads, fetch(url, 4 * 1024 * 1024).splitlines())
    row = next(row for row in rows if row["name"] == name and row["vers"] == version)
    if row["yanked"]:
        raise ValueError(f"Approved package is yanked: {name} {version}")
    publish(path, (json.dumps(row, indent=2) + "\n").encode())
    return url, row


def metadata(name, version, data):
    prefix = f"{name}-{version}/"
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as package:
        manifest = package.extractfile(prefix + "Cargo.toml").read()
        declared = tomllib.loads(manifest.decode())["package"]
        assert (declared["name"], declared["version"]) == (name, version)
        out = EVIDENCE / "package-metadata" / f"{name}-{version}"
        publish(out / "Cargo.toml", manifest)
        notices = []
        for item in package:
            relative = item.name.removeprefix(prefix)
            leaf = relative.rsplit("/", 1)[-1].lower()
            if item.isfile() and leaf.startswith(("license", "notice", "copyright", "copying")):
                # Keep relative names as data. Archive paths do not control
                # destination paths.
                notices.append(relative)
                publish(out / f"{len(notices):02d}-{leaf}.txt", package.extractfile(item).read())
        vcs_file = package.extractfile(prefix + ".cargo_vcs_info.json")
        vcs = json.loads(vcs_file.read())
        if name == "swash":
            marker = package.extractfile(prefix + "src/text/unicode_data.rs").readline().decode().strip()
            publish(out / "unicode-data-header.txt", (marker + "\n").encode())
        return {"license": declared.get("license"), "notices": notices, "vcs": vcs}


def main():
    production = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    locked = {(p["name"], p["version"]): p for p in production["package"]}
    entries = [
        '# This pinned seed must be verified by locked Cargo metadata before compilation.',
        'version = 4',
        '',
        '[[package]]',
        'name = "gamorama5000-font-validation"',
        'version = "0.1.0"',
        'dependencies = ["swash"]',
    ]
    records = []
    for name, (version, deps) in sorted(PINS.items()):
        index_url, row = registry_row(name, version)
        if (name, version) in locked:
            assert row["cksum"] == locked[(name, version)]["checksum"], name
        archive_url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
        path = EVIDENCE / "archives" / f"{name}-{version}.crate"
        data = path.read_bytes() if path.exists() else fetch(archive_url, 16 * 1024 * 1024)
        digest = hashlib.sha256(data).hexdigest()
        if digest != row["cksum"]:
            raise ValueError(f"Registry checksum mismatch for {name} {version}")
        publish(path, data)
        records.append({
            "name": name, "version": version, "checksum": digest,
            "size": len(data), "archive_url": archive_url, "index_url": index_url,
            **metadata(name, version, data),
        })
        # Use the Cargo registry cache path only inside the isolated Cargo home.
        publish(PRIVATE_CARGO / "registry/cache/index.crates.io-1949cf8c6b5b557f" / path.name, data)
        entries += [
            "", "[[package]]", f'name = "{name}"', f'version = "{version}"',
            f'source = "{REGISTRY}"', f'checksum = "{digest}"',
        ]
        if deps:
            entries.append("dependencies = " + json.dumps(deps))
        print(f"{name} {version} checksum verified", flush=True)
    publish(EVIDENCE / "packages.json", (json.dumps(records, indent=2) + "\n").encode())
    # Cargo may require a different graph. Never resolve that discrepancy by
    # accepting unapproved versions or by dropping --locked.
    publish(HERE / "Cargo.lock", ("\n".join(entries) + "\n").encode())


if __name__ == "__main__":
    main()
