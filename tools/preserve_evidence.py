"""Inventory, copy and verify the local H001 archive with Python 3.12+."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import tempfile

INVENTORY = Path("H001/inventory.json")
CARGO = {"debug", "release", "x86_64-pc-windows-msvc", "flycheck0",
         ".rustc_info.json", "CACHEDIR.TAG"}


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def publish(temp, dest):
    if os.name == "nt":
        os.rename(temp, dest)
    else:
        os.link(temp, dest)


def descendants(path):
    if path.is_symlink() or path.is_junction():
        raise ValueError(f"Review link before archiving: {path}")
    yield path
    if path.is_dir():
        for child in sorted(path.iterdir()):
            yield from descendants(child)


def make_inventory(dest):
    directories, files = [], []
    for entry in sorted(Path("target").iterdir()):
        if entry.name in CARGO:
            continue
        for path in descendants(entry):
            relative = (path.relative_to("target") if entry.is_dir() else
                        Path("legacy-target-root") / path.name).as_posix()
            if path.is_dir():
                directories.append(relative)
            else:
                files.append({"source": path.as_posix(), "destination": relative,
                              "bytes": path.stat().st_size, "sha256": digest(path)})
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", dir=dest.parent, encoding="utf-8",
                                     delete=False) as handle:
        temp = Path(handle.name)
        json.dump({"directories": directories, "files": files}, handle, indent=2)
    try:
        publish(temp, dest)
    finally:
        temp.unlink(missing_ok=True)


def verify(path, row):
    if not path.is_file() or path.stat().st_size != row["bytes"] or digest(path) != row["sha256"]:
        raise ValueError(f"Missing or mismatched file: {path}")


def migrate(root, data, copy, originals):
    copied = 0
    for relative in data["directories"]:
        directory = root / relative
        if copy:
            directory.mkdir(parents=True, exist_ok=True)
        if not directory.is_dir():
            raise ValueError(f"Missing directory: {directory}")
    for row in data["files"]:
        if originals:
            verify(Path(row["source"]), row)
        dest = root / row["destination"]
        if copy and not dest.exists():
            dest.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.NamedTemporaryFile(dir=dest.parent, delete=False) as handle:
                temp = Path(handle.name)
            try:
                shutil.copy2(row["source"], temp)
                verify(temp, row)
                publish(temp, dest)
                copied += 1
            finally:
                temp.unlink(missing_ok=True)
        else:
            verify(dest, row)
    print(f"Copied {copied:,}; verified {len(data['files']):,} files and "
          f"{len(data['directories']):,} directories; "
          f"{sum(row['bytes'] for row in data['files']):,} bytes.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["migrate", "verify"])
    parser.add_argument("--archive", type=Path, default=Path("evidence"))
    parser.add_argument("--originals", action="store_true", help="also check target originals")
    args = parser.parse_args()
    target = Path("target").resolve()
    archive = args.archive.resolve()
    if args.mode == "migrate" and (archive.is_relative_to(target) or target.is_relative_to(archive)):
        parser.error("the archive and target directories must be separate")
    inventory = args.archive / INVENTORY
    if args.mode == "migrate" and not inventory.exists():
        make_inventory(inventory)
    migrate(args.archive, json.loads(inventory.read_text(encoding="utf-8")),
            args.mode == "migrate", args.originals)
