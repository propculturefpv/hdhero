#!/usr/bin/env python3
"""Check the generated bindings against the compiler that builds the firmware.

bindgen reads the vendor headers with clang. The closed libraries were built
with GCC. Every struct size, alignment and field offset has to agree.
"""
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
GCC = ROOT / "toolchain/bin/arm-buildroot-linux-musleabihf-gcc"
if len(sys.argv) < 3:
    for crate in (["aw-sys", "bindings.rs"], ["app", "ffi.rs"]):
        subprocess.run([sys.executable, __file__, *crate], check=True)
    sys.exit()
crate, file = sys.argv[1:]
text = (ROOT / "rust" / crate / "src" / file).read_text()
script = (ROOT / "rust" / crate / "bindings.sh").read_text()

tagged = set()
for name in set(re.findall(r'\["Size of (\w+)"\]', text)):
    if re.search(rf"\bpub type \w+ = {name};", text) or not name.startswith("_bindgen"):
        tagged.add(name)

lines = ['#include "wrapper.h"', "#include <stddef.h>"]
checked = skipped = 0
for kind, name, field, value in re.findall(
    r'\["(Size|Alignment|Offset of field:)(?: of)? (\w+)(?:::(\w+))?"\]\s*\[.*?- (\d+)usize\]', text, re.S
):
    if "_bindgen_ty" in name or (field and "_bindgen" in field):
        skipped += 1  # Anonymous in C. The outer struct's size and later offsets cover it.
        continue
    # A typedef name or a struct/union tag: let the compiler tell us which.
    spelled = f"T_{name}"
    lines.append(f"/*{name}*/")
    member = field.rstrip("_") if field in ("type_", "proc_") else field
    what = {"Size": f"sizeof({spelled})", "Alignment": f"_Alignof({spelled})"}.get(kind, f"offsetof({spelled}, {member})")
    lines.append(f'_Static_assert({what} == {value}, "{name} {field or kind}");')
    checked += 1

flags = re.search(r"-D_GNU_SOURCE[^']*", script).group(0).replace("\\\n", " ").split()
flags = [f if not f.startswith("-I") else f"-I{ROOT}/{f[2:]}" for f in flags]
base = [str(GCC), "-fsyntax-only", "-w", "-mfpu=neon", "-mfloat-abi=hard", f"-I{ROOT}/rust/{crate}", *flags, "-x", "c", "-"]


def compiles(code):
    return subprocess.run(base, input=code, text=True, capture_output=True, env={"LC_ALL": "C", "PATH": "/usr/bin:/bin"})


names = sorted({m for m in re.findall(r"T_(\w+)", "\n".join(lines))})
probe = '#include "wrapper.h"\n'
result = compiles(probe + "".join(f"typedef {n} T_{n};\n" for n in names)).stderr
unknown = set(re.findall(r"unknown type name '(\w+)'", result))
defs = []
for n in names:
    if n not in unknown:
        defs.append(f"typedef {n} T_{n};")
        continue
    kind = "union" if re.search(rf"pub union {n}\b", text) else "struct"
    defs.append(f"typedef {kind} {n} T_{n};")
result = compiles("\n".join([lines[0], lines[1], *defs, *lines[2:]]))
if result.returncode:
    print(result.stderr[-4000:])
    sys.exit(1)
# The check must be able to fail.
assert compiles("\n".join([lines[0], defs[0], f"_Static_assert(sizeof(T_{names[0]}) == 1234567, \"x\");"])).returncode
print(f"{crate}: bindings match GCC: {checked} sizes, alignments and offsets in {len(names)} types ({skipped} anonymous skipped)")
