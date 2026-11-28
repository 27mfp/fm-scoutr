#!/usr/bin/env python3
"""Extract the serialized data from a UnityFS bundle so its element names become readable.

Unity bundles compress their payload as LZ4 blocks (or LZMA). This walks the documented
UnityFS 8 header, decompresses the blocks-info table and then every block, and writes the
concatenated asset data. No third-party libraries.

    ./unityfs.py bundle out.bin
"""
from __future__ import annotations

import struct
import sys
from pathlib import Path


def lz4_block(src: bytes, size: int) -> bytes:
    dst = bytearray()
    i = 0
    while i < len(src):
        token = src[i]
        i += 1
        literals = token >> 4
        if literals == 15:
            while True:
                value = src[i]
                i += 1
                literals += value
                if value != 255:
                    break
        dst += src[i:i + literals]
        i += literals
        if i + 2 > len(src):
            break
        offset = src[i] | (src[i + 1] << 8)
        i += 2
        length = token & 0x0F
        if length == 15:
            while True:
                value = src[i]
                i += 1
                length += value
                if value != 255:
                    break
        length += 4
        start = len(dst) - offset
        if start < 0:
            raise ValueError("bad match offset")
        for k in range(length):
            dst.append(dst[start + k])
    return bytes(dst[:size])


def cstr(data: bytes, offset: int) -> tuple[str, int]:
    end = data.index(b"\0", offset)
    return data[offset:end].decode("utf-8", "replace"), end + 1


def unpack(path: Path) -> tuple[bytes, dict]:
    data = path.read_bytes()
    if data[:7] != b"UnityFS":
        raise SystemExit("not a UnityFS bundle")
    offset = 8
    version = struct.unpack_from(">I", data, offset)[0]
    offset += 4
    unity_version, offset = cstr(data, offset)
    revision, offset = cstr(data, offset)
    total, info_compressed, info_uncompressed, flags = struct.unpack_from(">qII I", data, offset)
    offset += 20
    compression = flags & 0x3F

    info = data[offset:offset + info_compressed]
    if compression in (2, 3):
        info = lz4_block(info, info_uncompressed)
    elif compression == 1:
        raise SystemExit("LZMA blocks-info is not implemented")
    offset += info_compressed

    blocks = struct.unpack_from(">I", info, 16)[0]
    position = 20
    table = []
    for _ in range(blocks):
        size, compressed, block_flags = struct.unpack_from(">IIH", info, position)
        position += 10
        table.append((size, compressed, block_flags & 0x3F))

    payload = bytearray()
    for size, compressed, kind in table:
        chunk = data[offset:offset + compressed]
        offset += compressed
        if kind in (2, 3):
            chunk = lz4_block(chunk, size)
        elif kind == 1:
            raise SystemExit("LZMA block is not implemented")
        payload += chunk

    return bytes(payload), {
        "version": version, "unity": unity_version, "revision": revision,
        "blocks": blocks, "compression": compression, "size": total,
    }


def main() -> None:
    payload, meta = unpack(Path(sys.argv[1]))
    Path(sys.argv[2]).write_bytes(payload)
    print(f"{sys.argv[2]}: {len(payload)} bytes from {meta}")


if __name__ == "__main__":
    main()
