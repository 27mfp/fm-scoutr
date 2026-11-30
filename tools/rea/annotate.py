#!/usr/bin/env python3
"""Annotate a rizin disassembly (REA json) with IL2CPP method names: annotate.py rz.json [stop_at_ret]"""
import json, os, pickle, re, sys
R = pickle.load(open(os.path.join(os.environ.get("FM_REA_DIR", "/tmp/fm-rea"), "idx2.pickle"), "rb"))
T = R["types"]
def tname(i):
    t = T[i]; n = (t["namespace"] + "." if t["namespace"] else "") + t["name"]
    return tname(t["declaring_type"]) + "+" + t["name"] if t["declaring_type"] >= 0 else n
by_rva = {}
for i, a in enumerate(R["method_addresses"]):
    if a.get("rva"):
        by_rva.setdefault(int(a["rva"], 16), []).append(i)
def name(addr):
    ms = by_rva.get(addr - 0x180000000)
    if not ms: return None
    return " | ".join(tname(R["methods"][m]["declaring_type"]) + "::" + R["methods"][m]["name"] for m in ms[:3])
d = json.load(open(sys.argv[1]))
text = max((s for s in (lambda f: f(f, d))(lambda f, o: [x for v in (o.values() if isinstance(o, dict) else o if isinstance(o, list) else []) for x in (f(f, v) if not isinstance(v, str) else [v])]) ), key=len)
for line in text.splitlines():
    m = re.search(r"(call|jmp)\s+(0x[0-9a-f]+)", line)
    extra = ""
    if m:
        n = name(int(m.group(2), 16))
        if n: extra = "   ; " + n
    print(line.rstrip()[:140] + extra)
    if len(sys.argv) > 2 and re.search(r"\bret\b", line) and "int3" not in line:
        pass
