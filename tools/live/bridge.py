#!/usr/bin/env python3
"""Send one JSON request line to the FmAgent bridge and print the reply."""
import json, os, socket, sys
req = json.loads(sys.argv[1]); req.setdefault("id", 1)
s = socket.create_connection(("127.0.0.1", int(os.environ.get("FM_BRIDGE_PORT", "27128"))), timeout=float(sys.argv[2]) if len(sys.argv) > 2 else 60)
s.sendall((json.dumps(req) + "\n").encode())
buf = b""
while not buf.endswith(b"\n"):
    chunk = s.recv(65536)
    if not chunk:
        break
    buf += chunk
print(buf.decode().strip())
