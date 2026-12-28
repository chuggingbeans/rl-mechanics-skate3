#!/usr/bin/env python3
"""Losslessly re-encode the PNG textures embedded in `.s3mesh` model files (smaller packs).

Usage:
    python crates/rl_mechanics_skate3/tools/optimize_s3mesh.py FILE.s3mesh [FILE.s3mesh ...]

The `.s3mesh` format is written by `blender_export_s3mesh.py` (research/modding/PLUGINS.md):
magic "S3MSH1\\0\\0", u32 vertex_count, index_count, material_count, texture_count, then per
texture: u32 name_len, name, u32 png_len, PNG bytes; then materials, vertices, indices. The PNG
bytes are decoded with Pillow and re-saved with `optimize=True` (lossless); a texture is only
replaced when the new PNG is smaller, every other byte is copied through unchanged. Requires
Pillow (`pip install pillow`).
"""
import io
import struct
import sys
from pathlib import Path


def optimize(path: Path) -> tuple[int, int]:
    from PIL import Image

    data = path.read_bytes()
    if data[:8] != b"S3MSH1\0\0":
        raise SystemExit(f"{path}: not an .s3mesh (bad magic)")
    out = bytearray(data[:8])
    off = 8
    vertex_count, index_count, material_count, texture_count = struct.unpack_from("<IIII", data, off)
    out += data[off : off + 16]
    off += 16
    for _ in range(texture_count):
        start = off
        (name_len,) = struct.unpack_from("<I", data, off)
        off += 4 + name_len
        (png_len,) = struct.unpack_from("<I", data, off)
        png = data[off + 4 : off + 4 + png_len]
        off += 4 + png_len
        image = Image.open(io.BytesIO(png))
        image.load()
        buf = io.BytesIO()
        image.save(buf, "PNG", optimize=True)
        better = buf.getvalue()
        if len(better) < png_len:
            out += data[start : start + 4 + name_len]
            out += struct.pack("<I", len(better)) + better
        else:
            out += data[start:off]
    out += data[off:]
    if len(out) != len(data) or out != data:
        data = bytes(out)
        path.write_bytes(data)
    return len(data), len(out)


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__.strip())
        return 2
    for arg in sys.argv[1:]:
        path = Path(arg)
        before = path.stat().st_size
        _, after = optimize(path)
        print(f"{path.name}: {before} -> {after} bytes ({before - after} saved)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
