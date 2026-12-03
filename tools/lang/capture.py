#!/usr/bin/env python3
"""capture.py OUT.json — union of ui_find texts on the current screen (several substring queries)."""
import json,socket,sys
def call(req,t=60):
    s=socket.create_connection(("127.0.0.1",27128),timeout=t); req["id"]=1
    s.sendall((json.dumps(req)+"\n").encode()); b=b""
    while not b.endswith(b"\n"):
        c=s.recv(1<<22)
        if not c: break
        b+=c
    return json.loads(b)
seen={}
for q in [":","a","e","o","i","u","A","E","O","I","U","r","s","n","t","1","2","0"]:
    try: r=call({"op":"ui_find","text":q,"limit":200})
    except Exception as e: continue
    for m in (r.get("result") or {}).get("matches",[]):
        if m.get("text"): seen[m["path"]]={"name":m.get("name"),"text":m["text"],"tid":m.get("tid"),"ancestors":m.get("ancestors",[])[-4:]}
json.dump(seen,open(sys.argv[1],"w"),ensure_ascii=False)
print(len(seen))
