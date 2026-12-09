#!/usr/bin/env python3
# SPDX-License-Identifier: CC0-1.0
# SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

"""Generate sample.hts: python3 sample.py sample.hts"""

import struct, zlib, sys
def px(n): return bytes((i * 37 + 11) & 0xff for i in range(n))
entries = [
    (0x0000000011223344, 3, 2, 0x8058, px(3*2*4)),
    (0x00000000a1b2c3d4, 2, 2, 0x1907, px(2*2*2)),
    (0x0000000055667788, 2, 3, 0x8056 | 0x80000000, zlib.compress(px(2*3*2))),
    (0xdeadbeef01020304, 3, 1, 0x8057, px(3*1*2)),
    (0x00000000cafebabe, 5, 4, 0x8058 | 0x80000000, zlib.compress(px(5*4*4))),
]
b = struct.pack('<IQ', 0x00100000 | 0x00400000 | 0x0201, 0)
index = b''
for chk, w, h, f, d in entries:
    index += struct.pack('<QQ', chk, len(b))
    b += struct.pack('<IIIHHBI', w, h, f, 0x1908, 0x1401, 0, len(d)) + d
b = b[:4] + struct.pack('<Q', len(b)) + b[12:]
b += struct.pack('<I', len(entries)) + index
open(sys.argv[1], 'wb').write(b)
