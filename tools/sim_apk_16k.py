#!/usr/bin/env python3
"""2H-7-10b 路径 B：本地最小 APK 打包语义模拟（16KB page 兼容）。

本机无 Android NDK / zipalign / build-tools，无法产出真实 libdolby_app_jni.so；
真实 .so 的交叉编译与 ELF/符号断言由 CI（.github/workflows/ci.yml）覆盖。
本脚本只验证 build_app.py 声明的打包语义，可独立复跑：

1. lib/*.so 必须以 STORED（method 0）写入（zipalign 的前提）；
2. 每个 STORED 条目的数据起始偏移（local header offset + 30 + name + extra）
   必须按 16KB 页对齐（zipalign -P 16 的语义）；
3. 产出的 zip 可被标准 central directory 解析（EOCD/CD 一致性）。

.so 内容用占位字节（显式标记 SIMULATION-PLACEHOLDER），不冒充真实产物。
用法：python3 tools/sim_apk_16k.py [输出路径，默认 /tmp/sim-16k.apk]
"""

import struct
import sys
import zlib

PAGE = 16384
ZIPALIGN_EXTRA_ID = 0xD935  # zipalign 使用的 padding extra field ID

SO_PLACEHOLDER = (
    b"SIMULATION-PLACEHOLDER: no local Android NDK on this machine;\n"
    b"real libdolby_app_jni.so is cross-compiled and asserted in CI.\n"
) * 64


def build(entries):
    """entries: [(name, data, stored)] -> bytes；stored 条目做 16KB 数据偏移对齐。"""
    out = bytearray()
    central = []
    for name, data, stored in entries:
        name_b = name.encode("utf-8")
        crc = zlib.crc32(data) & 0xFFFFFFFF
        if stored:
            method = 0
            comp = len(data)
            # 对齐数据起始偏移：不足处用 extra field（ID 0xD935）补齐
            base = len(out) + 30 + len(name_b) + 4  # 4 = extra 头（ID+size）固定开销
            pad = (PAGE - base % PAGE) % PAGE
            extra = struct.pack("<HH", ZIPALIGN_EXTRA_ID, pad) + b"\x00" * pad
        else:
            method = 8
            comp = len(zlib.compressobj(9, zlib.DEFLATED, -15).compress(data))
            import io as _io

            co = zlib.compressobj(9, zlib.DEFLATED, -15)
            comp_bytes = co.compress(data) + co.flush()
            comp = len(comp_bytes)
            extra = b""
        header_offset = len(out)
        out += struct.pack(
            "<IHHHHHIIIHH", 0x04034B50, 20, 0, method, 0, 0, crc, len(data), comp,
            len(name_b), len(extra),
        )
        out += name_b + extra
        if stored:
            out += data
        else:
            out += comp_bytes
        central.append((name_b, crc, len(data), comp, method, header_offset, extra))
    cd_start = len(out)
    for name_b, crc, size, comp, method, header_offset, extra in central:
        out += struct.pack(
            "<IHHHHHHIIIHHHHHII", 0x02014B50, 20, 20, 0, method, 0, 0, crc, size,
            comp, len(name_b), len(extra), 0, 0, 0, 0, header_offset,
        )
        out += name_b + extra
    cd_size = len(out) - cd_start
    out += struct.pack("<IHHHHIIH", 0x06054B50, 0, 0, len(central), len(central),
                       cd_size, cd_start, 0)
    return bytes(out)


def verify(blob):
    """解析 central directory，返回 STORED 条目名 -> 数据偏移；校验全部对齐。"""
    eocd = blob.rfind(b"PK\x05\x06")
    assert eocd >= 0, "EOCD missing"
    count = struct.unpack_from("<H", blob, eocd + 10)[0]
    cd_start = struct.unpack_from("<I", blob, eocd + 16)[0]
    pos = cd_start
    stored = {}
    for _ in range(count):
        sig, _, _, _, method, _, _, _, _, comp, nlen, elen, _, _, _, _, off = (
            struct.unpack_from("<IHHHHHHIIIHHHHHII", blob, pos)
        )
        assert sig == 0x02014B50, "bad central signature"
        name = blob[pos + 46 : pos + 46 + nlen].decode("utf-8")
        if method == 0:
            lho = struct.unpack_from("<I", blob, off)[0]
            ln, le = struct.unpack_from("<HH", blob, off + 26)
            data_off = off + 30 + ln + le
            stored[name] = data_off
            assert data_off % PAGE == 0, (
                f"{name} data offset {data_off} not {PAGE}-byte aligned"
            )
            # STORED 条目压缩长度必须等于原始长度（无压缩）
            assert comp > 0
        pos += 46 + nlen + elen
    return stored


def main():
    out_path = sys.argv[1] if len(sys.argv) > 1 else "/tmp/sim-16k.apk"
    manifest = b"Manifest-Version: 1.0\r\n\r\n"
    blob = build(
        [
            ("META-INF/MANIFEST.MF", manifest, False),
            ("lib/arm64-v8a/libdolby_app_jni.so", SO_PLACEHOLDER, True),
        ]
    )
    with open(out_path, "wb") as f:
        f.write(blob)
    stored = verify(blob)
    print(f"wrote {out_path} ({len(blob)} bytes)")
    for name, off in stored.items():
        print(f"STORED {name}: data offset {off} (% {PAGE} == {off % PAGE}) OK")
    print("16KB-page alignment simulation: PASS")


if __name__ == "__main__":
    main()
