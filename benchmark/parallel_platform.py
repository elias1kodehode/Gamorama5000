"""Record processor topology and available memory for the Windows benchmark host."""

import ctypes as c
from ctypes import wintypes as w
import json
import os
import struct
from collections import Counter

kernel = c.WinDLL("kernel32", use_last_error=True)
sets = kernel.GetSystemCpuSetInformation
sets.argtypes = (c.c_void_p, w.ULONG, c.POINTER(w.ULONG), w.HANDLE, w.ULONG)
sets.restype = w.BOOL
needed = w.ULONG()
sets(None, 0, c.byref(needed), None, 0)
data = c.create_string_buffer(needed.value)
if not sets(data, needed.value, c.byref(needed), None, 0):
    raise c.WinError(c.get_last_error())

result = []
offset = 0
while offset < needed.value:
    size, kind = struct.unpack_from("<II", data, offset)
    assert size >= 8 and offset + size <= needed.value
    if kind == 0:
        ident, group, logical, core, cache, numa, efficiency, flags = struct.unpack_from(
            "<IHBBBBBB", data, offset + 8)
        result.append(dict(id=ident, group=group, logical=logical, core=core,
                           efficiency=efficiency, cache=cache, numa=numa, flags=flags))
    offset += size

class Memory(c.Structure):
    _fields_ = [("length", w.DWORD), ("load", w.DWORD), ("physical", c.c_uint64),
                ("physical_free", c.c_uint64), ("page_file", c.c_uint64),
                ("page_file_free", c.c_uint64), ("virtual", c.c_uint64),
                ("virtual_free", c.c_uint64), ("extended_free", c.c_uint64)]

memory = Memory(c.sizeof(Memory))
if not kernel.GlobalMemoryStatusEx(c.byref(memory)):
    raise c.WinError(c.get_last_error())

print(json.dumps(dict(
    logical_os=os.cpu_count(), physical_cores=len({(r["group"], r["core"]) for r in result}),
    logical_by_efficiency=Counter(r["efficiency"] for r in result),
    cores_by_efficiency=Counter(c for _, _, c in {(r["group"], r["core"], r["efficiency"]) for r in result}),
    physical_memory=memory.physical, available_memory=memory.physical_free, cpu_sets=result,
), indent=2))

