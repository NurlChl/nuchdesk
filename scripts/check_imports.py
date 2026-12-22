"""Fail if the exe needs a DLL that a fresh Windows does not have.

    python scripts/check_imports.py target/release/nuchdesk.exe
"""

import re
import struct
import sys

data = open(sys.argv[1], "rb").read()
u16 = lambda at: struct.unpack_from("<H", data, at)[0]
u32 = lambda at: struct.unpack_from("<I", data, at)[0]

pe = u32(60)
table = pe + 24 + u16(pe + 20)
sections = [struct.unpack_from("<8sIIII", data, table + 40 * i)[1:] for i in range(u16(pe + 6))]


def offset(rva):
    return next(rva - va + raw for size, va, raw_size, raw in sections if va <= rva < va + max(size, raw_size))


names, entry = [], offset(u32(pe + 24 + 112 + 8))
while u32(entry + 12):
    at = offset(u32(entry + 12))
    names.append(data[at:data.index(0, at)].decode())
    entry += 20
extra = [n for n in names if re.match(r"(vcruntime|msvcp|concrt|vcomp)", n, re.I)]
print(f"{len(names)} DLLs, not part of Windows: {', '.join(extra) or 'none'}")
sys.exit(bool(extra))
