#!/usr/bin/env python3
"""Query REA il2cpp evidence.  query.py TYPE_REGEX [MEMBER_REGEX]   — methods with signature + RVA, fields with types.
   query.py --str REGEX  — string literals.   query.py --method REGEX — methods by name across all types."""
import json, re, sys, pickle, os
from collections import defaultdict

CACHE = os.path.join(os.environ.get("FM_REA_DIR", "/tmp/fm-rea"), "idx2.pickle")
if os.path.exists(CACHE):
    R = pickle.load(open(CACHE, "rb"))
else:
    R = json.load(open(os.path.join(os.environ.get("FM_REA_DIR", "/tmp/fm-rea"), "il2cpp.evidence")))
    # `--format json` writes one evidence object; older runs wrapped it in a `records` list.
    R = (R["records"][0] if "records" in R else R)["normalized_result"]
    R = {k: R[k] for k in ("types", "methods", "method_addresses", "return_types", "parameters",
                            "parameter_types", "fields", "field_types", "string_literals", "images")}
    pickle.dump(R, open(CACHE, "wb"))

T = R["types"]
def tname(i):
    t = T[i]
    n = (t["namespace"] + "." if t["namespace"] else "") + t["name"]
    if t["declaring_type"] >= 0:
        n = tname(t["declaring_type"]) + "+" + t["name"]
    return n

params = defaultdict(list)
for i, p in enumerate(R["parameters"]):
    params[p["method"]].append((R["parameter_types"][i]["name"], p["name"]))

def sig(mi):
    m = R["methods"][mi]
    a = R["method_addresses"][mi]
    ps = ", ".join(f"{t} {n}" for t, n in params[mi])
    return f"{R['return_types'][mi]['name']} {m['name']}({ps})  rva={a.get('rva')}"

args = sys.argv[1:]
if args and args[0] == "--str":
    rx = re.compile(args[1])
    for i, s in enumerate(R["string_literals"]):
        if s["value"] and rx.search(s["value"]):
            print(i, repr(s["value"])[:200])
    sys.exit()
if args and args[0] == "--method":
    rx = re.compile(args[1])
    for i, m in enumerate(R["methods"]):
        if rx.search(m["name"]):
            print(tname(m["declaring_type"]), "::", sig(i))
    sys.exit()
tre = re.compile(args[0]); mre = re.compile(args[1]) if len(args) > 1 else None
hits = [i for i in range(len(T)) if tre.search(tname(i))]
for h in hits[:30]:
    print("TYPE", tname(h))
    for fi, f in enumerate(R["fields"]):
        if f["declaring_type"] == h and (mre is None or mre.search(f["name"])):
            print("   field", R["field_types"][fi]["name"], f["name"])
    for mi, m in enumerate(R["methods"]):
        if m["declaring_type"] == h and (mre is None or mre.search(m["name"])):
            print("   ", sig(mi))
