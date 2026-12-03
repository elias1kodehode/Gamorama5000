"""Run the isolated release probe and preserve deterministic observations."""

import csv
import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
import time
import zlib

from fixture import BASE as FONT, ROOT, tables, u16


EVIDENCE = ROOT / "evidence/011d2a1"
TARGET = ROOT / "target/011d2a1"
EXE = TARGET / "build/release/gamorama5000-font-validation.exe"


def dump(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def relative(path):
    return path.relative_to(ROOT).as_posix()


def execute(arguments, timeout):
    cmd = [relative(EXE), *map(str, arguments)]
    at = time.monotonic()
    try:
        result = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, encoding="utf-8",
                                errors="replace", timeout=timeout)
        output = {"exit": result.returncode, "stdout": result.stdout, "stderr": result.stderr}
    except subprocess.TimeoutExpired as error:
        output = {"exit": None, "timeout_seconds": timeout,
                  "stdout": (error.stdout or b"").decode("utf-8", errors="replace"),
                  "stderr": (error.stderr or b"").decode("utf-8", errors="replace")}
    return {"command": cmd, "wall_seconds": time.monotonic() - at, **output}


def malformed(approved, scratch):
    font = approved.read_bytes()
    directory = tables(font)
    head_row, head, _ = directory[b"head"]
    glyf_row, glyf, _ = directory[b"glyf"]
    _, loca, _ = directory[b"loca"]
    bad = []

    def replaced(offset, data):
        return font[:offset] + data + font[offset + len(data):]

    def add(label, data, index=0):
        path = scratch / f"{label}.ttf"
        path.write_bytes(data)
        bad.append((label, path, index))

    add("empty", b"")
    add("truncated_header", font[:10])
    add("truncated_directory", font[:34])
    add("invalid_table_offset", replaced(head_row + 8, struct.pack(">I", len(font) + 1)))
    add("short_required_head", replaced(head_row + 12, struct.pack(">I", 18)))
    add("zero_em", replaced(head + 18, b"\0\0"))
    add("missing_glyf", replaced(glyf_row, b"zZzZ"))
    if u16(font, head + 50):
        glyph_offset = struct.unpack_from(">I", font, loca + 4 * 36)[0]
    else:
        glyph_offset = 2 * u16(font, loca + 2 * 36)
    add("bad_a_contour_count", replaced(glyf + glyph_offset, b"\x7f\xff"))
    oversized = scratch / "above_eight_mib.ttf"
    with oversized.open("wb") as stream:
        stream.truncate(8 * 1024 * 1024 + 1)
    bad.append(("above_eight_mib", oversized, 0))
    bad.append(("invalid_face_index", approved, 1))
    results = []
    for label, path, index in [("approved_reference", approved, 0), *bad]:
        record = execute(["probe", relative(path), index], 4.0)
        results.append({"case": label, "byte_count": path.stat().st_size,
                        "fixture_sha256": sha(path), "face_index": index, **record})
    assert results[0]["exit"] == 0 and "admission=accepted" in results[0]["stdout"]
    assert "backend=not_called" in results[-2]["stdout"]
    return results


def png(source, output):
    def chunk(kind, data):
        value = kind + data
        return struct.pack(">I", len(data)) + value + struct.pack(">I", zlib.crc32(value))

    magic, size, channels, pixels = source.read_bytes().split(b"\n", 3)
    w, h = map(int, size.split())
    assert magic == b"P6" and channels == b"255" and len(pixels) == 3 * w * h
    pitch = 3 * w
    scanlines = b"".join(b"\0" + pixels[i:i + pitch] for i in range(0, len(pixels), pitch))
    output.write_bytes(b"\x89PNG\r\n\x1a\n"
                       + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                       + chunk(b"IDAT", zlib.compress(scanlines, 9))
                       + chunk(b"IEND", b""))


def rows(path, delimiter="\t"):
    with path.open(encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream, delimiter=delimiter))


def verify(out, provenance):
    metrics, = rows(out / "metrics.tsv")
    assert int(metrics["units_per_em"]) == provenance["units_per_em"]
    assert int(metrics["glyph_count"]) == provenance["glyph_count"]
    key = "os2_typographic_ascender_descender_gap" if provenance["os2_use_typographic_metrics"] else "hhea_ascender_descender_gap"
    ascent, descent, gap = provenance[key]
    assert tuple(float(metrics[k]) for k in ("ascent", "descent", "line_gap")) == (ascent, -descent, gap)
    assert metrics["stable_key"] == metrics["same_bytes"] == "true"
    for row in rows(out / "nominal.tsv"):
        expected = provenance["nominal_cmap_and_hmtx"][row["scalar"]]
        assert int(row["id"]) == expected["glyph"]
        assert float(row["advance_units"]) == expected["advance_units"]
    cases = {(r["case"], r["profile"]): r for r in rows(out / "shape-cases.tsv")}
    for key in ("AV", "To"):
        assert float(cases[key, "default"]["advance"]) < float(cases[key, "no_kern"]["advance"])
    assert int(cases["missing", "default"]["missing"]) == 1
    resolution = rows(out / "resolution.tsv")
    for key in ["advance_width", "height", "baseline"]:
        assert len({r[key] for r in resolution}) == 1
    for row in rows(out / "masks.tsv"):
        assert int(row["bytes"]) == int(row["width"]) * int(row["height"])
    atlas = rows(out / "atlas.csv", ",")
    assert all(int(r["misses"]) == sum(int(r[k]) for k in ("new_masks", "new_empty", "rejected"))
               for r in atlas)
    assert all(int(r["pages"]) <= 4 and int(r["unique_keys"]) <= 4096 for r in atlas)


def main():
    results = EVIDENCE / "results"
    results.mkdir(exist_ok=False)
    scratch = TARGET / "execution"
    scratch.mkdir(exist_ok=False)
    fixture = FONT / "NotoSans-Regular.ttf"
    provenance = json.loads((FONT / "provenance.json").read_text(encoding="utf-8"))
    assert sha(fixture) == provenance["sha256"]
    executions = []
    for attempt in ("reference", "repeat"):
        trial = scratch / attempt
        executions.append(execute(["evidence", relative(fixture), relative(trial)], 30.0))
        dump(results / "execution.json", executions)
        assert executions[-1]["exit"] == 0, executions[-1]
    first, second = scratch / "reference", scratch / "repeat"
    verify(first, provenance)
    assert sorted(p.name for p in first.iterdir()) == sorted(p.name for p in second.iterdir())
    for path in sorted(first.iterdir()):
        assert sha(path) == sha(second / path.name), path.name
        if path.suffix == ".ppm":
            png(path, results / path.with_suffix(".png").name)
        else:
            shutil.copyfile(path, results / path.name)
    synthetic = scratch / "malformed"
    synthetic.mkdir()
    dump(results / "malformed.json", malformed(fixture, synthetic))
    executions.append(execute(["bench", relative(fixture), relative(results / "timings.csv")], 40.0))
    dump(results / "execution.json", executions)
    assert executions[-1]["exit"] == 0, executions[-1]
    dump(results / "binary.json", {"sha256": sha(EXE), "path": relative(EXE),
                                   "font_sha256": provenance["sha256"], "identical_result_files": len(list(first.iterdir()))})
    print("Independent sfnt checks passed. Deterministic outputs matched on repeat. Malformed probes and CPU timings recorded.")


if __name__ == "__main__":
    main()
