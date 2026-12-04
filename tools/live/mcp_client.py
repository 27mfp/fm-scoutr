#!/usr/bin/env python3
"""Reusable live-test helpers: persistent fm-mcp stdio client and short-lived TCP bridge client."""

import json
import os
from pathlib import Path
import select
import socket
import subprocess
import time


class BridgeError(RuntimeError):
    """The FmAgent TCP bridge answered ok: false or could not be reached."""


def bridge_address(env=None):
    """Resolve (host, port) from FM_BRIDGE_ADDR or FM_BRIDGE_PORT (default 127.0.0.1:27128)."""
    source = env if env is not None else os.environ
    addr = source.get("FM_BRIDGE_ADDR", "")
    if ":" in addr:
        host, port = addr.rsplit(":", 1)
        return host, int(port)
    return "127.0.0.1", int(source.get("FM_BRIDGE_PORT", "27128"))


def bridge_request(op, env=None, connect_timeout=2.0, timeout=30.0, **fields):
    """Send one request to FmAgent's TCP bridge and close the socket immediately.

    FmAgent's TcpBridge serves one TCP client at a time, so every request opens and closes its
    own short-lived connection rather than holding a socket open across calls.
    """
    host, port = bridge_address(env)
    payload = {"id": 1, "op": op, **fields}
    with socket.create_connection((host, port), timeout=connect_timeout) as sock:
        sock.settimeout(timeout)
        sock.sendall((json.dumps(payload) + "\n").encode())
        buf = b""
        while not buf.endswith(b"\n"):
            chunk = sock.recv(1 << 20)
            if not chunk:
                break
            buf += chunk
    if not buf or not buf.endswith(b"\n"):
        raise BridgeError(f"{op}: bridge closed connection before completing reply")
    try:
        reply = json.loads(buf)
    except ValueError as exc:
        raise BridgeError(f"{op}: invalid JSON from bridge: {exc}") from exc
    if not reply.get("ok"):
        raise BridgeError(f"{op}: {reply.get('error') or reply}")
    return reply.get("result", {})


class Bridge:
    """Short-lived TCP bridge client with validated op wrappers."""

    def __init__(self, env=None, connect_timeout=2.0, timeout=60.0):
        self.env = env
        self.connect_timeout = connect_timeout
        self.timeout = timeout

    def result(self, op, **fields):
        return bridge_request(
            op,
            env=self.env,
            connect_timeout=self.connect_timeout,
            timeout=self.timeout,
            **fields,
        )

    def game_state(self):
        return self.result("game_state")

    def open_panels(self):
        return self.game_state().get("open_panels", [])

    def open_tab(self, panel):
        return self.result("open_tab", panel=panel)

    def open_bound_secondary_tab(self, panel, asset_guid):
        return self.result("open_bound_secondary_tab", panel=panel, asset_guid=asset_guid)

    def ui_find(self, limit=200, **query):
        return self.result("ui_find", limit=limit, **query).get("matches", [])

    def ui_press(self, path, **extra):
        return self.result("ui_press", path=path, **extra)

    def ui_hover(self, path, **extra):
        return self.result("ui_hover", path=path, **extra)

    def ui_set_value(self, path, value):
        return self.result("ui_set_value", path=path, value=value)

    def translations(self, **fields):
        return self.result("translations", **fields)

    def event_log_start(self, ui=True, writes=False, contexts=False):
        try:
            self.result("event_log_stop")
        except BridgeError:
            pass
        fields = {}
        if ui:
            fields["ui"] = True
        if writes:
            fields["writes"] = True
        if contexts:
            fields["contexts"] = True
        return self.result("event_log_start", **fields)

    def event_log_stop_and_read(self):
        res = self.result("event_log_read")
        self.result("event_log_stop")
        return res.get("entries", [])


def load_live_env(base=None):
    """Return a copy of base environment with mcp-env.sh sourced when FM_BRIDGE_ADDR is unset."""
    env = dict(os.environ if base is None else base)
    if env.get("FM_BRIDGE_ADDR"):
        return env
    env_file = env.get("FM_LIVE_ENV")
    if not env_file:
        marker = Path("/tmp/fm-scoutr-isolated-current")
        if marker.is_file():
            env_file = str(Path(marker.read_text().strip()) / "mcp-env.sh")
    if env_file and Path(env_file).is_file():
        for line in Path(env_file).read_text().splitlines():
            line = line.strip()
            if line.startswith("export ") and "=" in line:
                key, value = line.removeprefix("export ").split("=", 1)
                env[key.strip()] = value.strip().strip('"').strip("'")
    return env


class McpSession:
    """Persistent fm-mcp stdio JSON-RPC session: warm translations cache, no per-call spawn."""

    def __init__(self, binary=None, env=None, default_timeout=240.0):
        proc_env = load_live_env(env)
        if binary is None:
            binary = proc_env.get("FM_MCP")
            if not binary:
                root = Path(__file__).resolve().parents[2]
                binary = str(root / "target/debug/fm-mcp")
        self.binary = str(binary)
        self.default_timeout = default_timeout
        self._closed = False
        # Inherit stderr (never an undrained PIPE that could block at 64 KiB).
        self.proc = subprocess.Popen(
            [self.binary],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            bufsize=1,
            env=proc_env,
        )
        self._id = 0

    def call(self, tool, arguments=None, timeout=None):
        if self._closed or self.proc.stdin is None or self.proc.stdout is None:
            raise RuntimeError("McpSession is closed")
        self._id += 1
        req = {
            "jsonrpc": "2.0",
            "id": self._id,
            "method": "tools/call",
            "params": {"name": tool, "arguments": arguments or {}},
        }
        self.proc.stdin.write(json.dumps(req) + "\n")
        self.proc.stdin.flush()
        wait_sec = self.default_timeout if timeout is None else timeout
        ready, _, _ = select.select([self.proc.stdout], [], [], wait_sec)
        if not ready:
            raise TimeoutError(f"{tool} timed out after {wait_sec}s")
        line = self.proc.stdout.readline()
        if not line:
            raise RuntimeError(f"fm-mcp exited early (rc={self.proc.poll()})")
        resp = json.loads(line)
        content = (resp.get("result") or {}).get("content") or []
        if content and isinstance(content[0], dict) and "text" in content[0]:
            text = content[0]["text"]
            try:
                return json.loads(text)
            except ValueError:
                return {"text": text}
        return resp

    def close(self):
        self._closed = True
        try:
            if self.proc.poll() is None:
                if self.proc.stdin and not self.proc.stdin.closed:
                    self.proc.stdin.close()
                try:
                    self.proc.wait(timeout=5)
                except Exception:
                    self.proc.kill()
                    self.proc.wait()
        finally:
            for stream in (self.proc.stdin, self.proc.stdout):
                if stream is not None and not stream.closed:
                    try:
                        stream.close()
                    except OSError:
                        pass

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def wait_for(fn, desc, tries=30, delay=0.4):
    for _ in range(tries):
        value = fn()
        if value:
            return value
        time.sleep(delay)
    raise RuntimeError(f"timed out waiting for {desc}")
