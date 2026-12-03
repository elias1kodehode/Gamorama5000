"""Identify the exact local fixture and read independent TrueType expectations."""

import hashlib
import json
from pathlib import Path
import struct
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[3]
BASE = ROOT / "evidence/011d2a1/font"
MEMBER = "NotoSans/hinted/ttf/NotoSans-Regular.ttf"
REVISION = "c4a321e123e4d4ff315f57f4e0adf294fe3a95be"
RELEASE = "https://github.com/notofonts/latin-greek-cyrillic/releases/tag/NotoSans-v2.015"


def u16(data, offset):
    return struct.unpack_from(">H", data, offset)[0]


def tables(data):
    assert data[:4] == b"\0\x01\0\0"
    directory = {}
    for index in range(u16(data, 4)):
        pos = 12 + 16 * index
        tag, _, offset, size = struct.unpack_from(">4sIII", data, pos)
        assert tag not in directory and offset + size <= len(data)
        directory[tag] = (pos, offset, size)
    return directory


def table(data, directory, tag):
    _, start, length = directory[tag]
    return data[start:start + length]


def font_names(data):
    count, store = struct.unpack_from(">HH", data, 2)
    names = {}
    for i in range(count):
        platform, _, language, identifier, length, offset = struct.unpack_from(">6H", data, 6 + i * 12)
        if platform == 3 and language == 0x409:
            names[identifier] = data[store + offset:store + offset + length].decode("utf-16-be")
    return names


def cmap_glyph(cmap, scalar):
    for i in range(u16(cmap, 2)):
        platform, _, offset = struct.unpack_from(">HHI", cmap, 4 + i * 8)
        if platform not in (0, 3):
            continue
        subtable = cmap[offset:]
        format_ = u16(subtable, 0)
        if format_ == 12:
            for j in range(struct.unpack_from(">I", subtable, 12)[0]):
                first, last, glyph = struct.unpack_from(">III", subtable, 16 + j * 12)
                if first <= scalar <= last:
                    return glyph + scalar - first
        elif format_ == 4 and scalar <= 0xffff:
            count = u16(subtable, 6) // 2
            for j in range(count):
                end = u16(subtable, 14 + 2 * j)
                start = u16(subtable, 16 + 2 * count + 2 * j)
                if not start <= scalar <= end:
                    continue
                delta = u16(subtable, 16 + 4 * count + 2 * j)
                weight = 16 + 6 * count + 2 * j
                displacement = u16(subtable, weight)
                if displacement:
                    glyph = u16(subtable, weight + displacement + 2 * (scalar - start))
                    if glyph:
                        return (glyph + delta) & 0xffff
                else:
                    return (scalar + delta) & 0xffff
    return 0


def publish(path, data):
    if path.exists() and path.read_bytes() != data:
        raise ValueError(f"Existing evidence differs: {path}")
    path.write_bytes(data)


def main():
    archive_path = BASE / "NotoSans-v2.015.zip"
    with archive_path.open("rb") as stream:
        archive_sha = hashlib.file_digest(stream, "sha256").hexdigest()
    with ZipFile(archive_path) as archive:
        assert archive.namelist().count(MEMBER) == 1
        assert 0 < archive.getinfo(MEMBER).file_size <= 8 * 1024 * 1024
        font = archive.read(MEMBER)
        ofl = archive.read("OFL.txt")
    assert b"Open Font License" in ofl and b"The Noto Project Authors" in ofl
    directory = tables(font)
    assert {b"glyf", b"loca", b"name", b"head", b"hhea", b"hmtx", b"cmap", b"maxp", b"GSUB", b"GPOS"} <= directory.keys()
    assert not {b"fvar", b"gvar", b"CFF ", b"CFF2"}.intersection(directory)
    names = font_names(table(font, directory, b"name"))
    assert names[1] == "Noto Sans" and names[2] == "Regular"
    assert names[4] == "Noto Sans Regular" and names[5].startswith("Version 2.015")
    head = table(font, directory, b"head")
    hhea = table(font, directory, b"hhea")
    hmtx = table(font, directory, b"hmtx")
    os2 = table(font, directory, b"OS/2")
    maxp = table(font, directory, b"maxp")
    cmap = table(font, directory, b"cmap")
    assert 16 <= u16(head, 18) <= 16384
    advance_metrics = u16(hhea, 34)
    nominal = {}
    for char in "AVToffi jéåæøÆØÅ\U0010ffff":
        gid = cmap_glyph(cmap, ord(char))
        position = min(gid, advance_metrics - 1) * 4
        nominal[f"U+{ord(char):04X}"] = {"glyph": gid, "advance_units": u16(hmtx, position)}
    assert nominal["U+10FFFF"]["glyph"] == 0
    assert all(n["glyph"] for key, n in nominal.items() if key != "U+10FFFF")
    record = {
        "release": RELEASE, "archive_url": RELEASE.replace("/tag/", "/download/") + "/NotoSans-v2.015.zip",
        "tag": "NotoSans-v2.015", "revision": REVISION, "archive_sha256": archive_sha,
        "archive_member": MEMBER, "sha256": hashlib.sha256(font).hexdigest(), "byte_length": len(font),
        "face_index": 0, "names": {str(i): names[i] for i in (0, 1, 2, 4, 5, 6)},
        "license": "OFL-1.1", "notice_source": "OFL.txt in the same release archive",
        "notice_sha256": hashlib.sha256(ofl).hexdigest(), "outline_format": "static TrueType glyf + loca",
        "units_per_em": u16(head, 18), "glyph_count": u16(maxp, 4),
        "hhea_ascender_descender_gap": struct.unpack_from(">hhh", hhea, 4),
        "os2_typographic_ascender_descender_gap": struct.unpack_from(">hhh", os2, 68),
        "os2_use_typographic_metrics": bool(u16(os2, 62) & 0x80),
        "nominal_cmap_and_hmtx": nominal,
    }
    publish(BASE / "NotoSans-Regular.ttf", font)
    publish(BASE / "OFL.txt", ofl)
    publish(BASE / "provenance.json", (json.dumps(record, indent=2) + "\n").encode())
    print(f"Verified static Regular face, {len(font)} bytes, SHA-256 {record['sha256']}")


if __name__ == "__main__":
    main()
