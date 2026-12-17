"""Negative checks for the desktop PNG reader. No display or third-party tools."""
from pathlib import Path
import struct
import sys
import tempfile
import zlib

from cases import Display
from frames import compare


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def fixture(*, change=False, blank=False, transparent=False):
    header = struct.pack(">IIBBBBB", 8, 4, 8, 6, 0, 0, 0)
    data = bytearray()
    for y in range(4):
        data.append(0)
        for x in range(8):
            highlighted = change and (x, y) == (5, 2)
            data += bytes([0 if blank else x, 0 if blank else y, 255 * highlighted,
                           0 if transparent else 255])
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) +
            chunk(b"IDAT", zlib.compress(data)) + chunk(b"IEND", b""))


def check(binary):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        before, after, diff = [root / (name + ".png") for name in ("before", "after", "diff")]
        before.write_bytes(fixture())
        after.write_bytes(fixture())
        display = Display(8, 4, 1, ())
        if compare(binary, display, before, after, diff) != {"pixels": 0} or diff.exists():
            raise AssertionError("identical frames reported as different")
        after.write_bytes(fixture(change=True))
        if compare(binary, display, before, after, diff) != {"pixels": 1, "bounds": [5, 2, 6, 3]}:
            raise AssertionError("lost the single changed pixel or its exact location")
        compare(binary, display, None, diff, root / "unused.png")
        for label, data, size in (
            ("blank", fixture(blank=True), display),
            ("invisible", fixture(transparent=True), display),
            ("truncated", fixture()[:45], display),
            ("missing final byte", fixture()[:-1], display),
            ("invalid image data", fixture()[:48] + b"bad" + fixture()[51:], display),
            ("not a PNG", b"invalid", display),
            ("wrong viewport", fixture(), Display(7, 4, 1, ())),
        ):
            after.write_bytes(data)
            try:
                compare(binary, size, None, after, diff)
            except ValueError:
                continue
            raise AssertionError(f"accepted {label} frame")
    print("PNG validation and one-pixel comparison passed")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True))
