#!/usr/bin/env python3
"""Offline unit tests for tools/live/experiment-session.py and tools/live/mcp_client.py."""

import importlib.util
import json
import os
from pathlib import Path
import socket
import sys
import tempfile
import threading
import unittest
from unittest import mock

LIVE_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(LIVE_DIR))

import mcp_client  # noqa: E402

_spec = importlib.util.spec_from_file_location("experiment_session", LIVE_DIR / "experiment-session.py")
assert _spec is not None and _spec.loader is not None
es = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(es)


class ParseLanguagesTests(unittest.TestCase):
    def test_single_and_default(self):
        self.assertEqual(es.parse_languages(None, None), [None])
        self.assertEqual(es.parse_languages("english", None), ["english"])
        self.assertEqual(es.parse_languages("portuguese", None), ["portuguese"])

    def test_multi_language_order_and_dedupe(self):
        self.assertEqual(es.parse_languages(None, "english,portuguese"), ["english", "portuguese"])
        self.assertEqual(es.parse_languages(None, "Portuguese, english, portuguese"), ["portuguese", "english"])

    def test_rejects_both_and_invalid(self):
        with self.assertRaises(ValueError):
            es.parse_languages("english", "portuguese")
        with self.assertRaises(ValueError):
            es.parse_languages(None, "spanish")
        with self.assertRaises(ValueError):
            es.parse_languages(None, " , ")


class BackupAndRecordTests(unittest.TestCase):
    def test_single_and_multi_line_records(self):
        with tempfile.TemporaryDirectory() as tmp:
            state = Path(tmp)
            p1 = state / "scoutr-experiment-aaaa1111bbbb.fm"
            p2 = state / "scoutr-experiment-cccc2222dddd.fm"
            es.record_experiment_save(state, p1)
            es.record_experiment_save(state, p2)
            self.assertEqual(es.recorded_experiment_saves(state), [p1, p2])

    def test_unrecovered_backup_refusal(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            es.ensure_no_unrecovered_backups(root)
            backup = root / "experiment-abc123" / "backup"
            backup.mkdir(parents=True)
            (backup / "manifest.json").write_text("{}")
            with self.assertRaisesRegex(RuntimeError, "--recover"):
                es.ensure_no_unrecovered_backups(root)

    def test_kept_files_refuses_restore_while_session_processes_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            state = root / "experiment-live"
            (state / "session").mkdir(parents=True)
            (state / "session" / "mcp-env.sh").write_text(
                "export HYPRLAND_INSTANCE_SIGNATURE=test-sig\n"
            )
            target = root / "current_language.xml"
            target.write_text("original")
            with mock.patch.object(es, "matching_processes", return_value=[99999]):
                with self.assertRaisesRegex(RuntimeError, "still running"):
                    with es.kept_files([target], state):
                        target.write_text("mutated")
            # Originals stay preserved in backup; target was not restored while processes ran.
            self.assertEqual(target.read_text(), "mutated")
            self.assertTrue((state / "backup" / "manifest.json").is_file())


class OrphanShmCleanupTests(unittest.TestCase):
    def test_unlinks_only_unmapped_and_unopened_owned_steam_shm(self):
        uid = os.getuid()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shm = root / "shm"
            proc = root / "proc"
            shm.mkdir()
            (proc / "12345" / "fd").mkdir(parents=True)

            mapped_name = f"u{uid}-Shm_mapped1"
            fd_open_name = f"u{uid}-Shm_fdopen1"
            orphan_name = f"u{uid}-Shm_orphan1"
            ipc_name = f"u{uid}-ValveIPCSharedObj-Steam"
            other_name = "unrelated-app-shm"

            for n in (mapped_name, fd_open_name, orphan_name, ipc_name, other_name):
                (shm / n).write_bytes(b"x")
            (proc / "12345" / "maps").write_text(
                f"7f000000-7f001000 rw-s 00000000 00:1a 1 /dev/shm/{mapped_name}\n"
            )
            os.symlink(f"/dev/shm/{fd_open_name}", proc / "12345" / "fd" / "3")

            removed = es.cleanup_orphan_shm(shm_dir=shm, proc_root=proc, uid=uid)
            self.assertEqual(removed, 2)
            self.assertTrue((shm / mapped_name).exists())
            self.assertTrue((shm / fd_open_name).exists())
            self.assertTrue((shm / other_name).exists())
            self.assertFalse((shm / orphan_name).exists())
            self.assertFalse((shm / ipc_name).exists())


class BridgeAndMcpClientTests(unittest.TestCase):
    def test_bridge_request_closes_socket_and_rejects_truncated_json(self):
        srv = socket.socket()
        srv.bind(("127.0.0.1", 0))
        port = srv.getsockname()[1]
        srv.listen(4)
        seen = []

        def serve():
            for _ in range(3):
                conn, _ = srv.accept()
                data = conn.recv(4096).decode()
                req = json.loads(data)
                op = req["op"]
                seen.append(op)
                if op == "fail_op":
                    conn.sendall((json.dumps({"id": req["id"], "ok": False, "error": "boom"}) + "\n").encode())
                elif op == "trunc_op":
                    conn.sendall(b'{"id": 1, "ok": tru')
                    conn.close()
                    continue
                else:
                    conn.sendall((json.dumps({"id": req["id"], "ok": True, "result": {"phase": "main_menu"}}) + "\n").encode())
                self.assertEqual(conn.recv(16), b"")
                conn.close()

        t = threading.Thread(target=serve)
        t.start()
        try:
            env = {"FM_BRIDGE_ADDR": f"127.0.0.1:{port}"}
            res = mcp_client.bridge_request("game_state", env=env)
            self.assertEqual(res["phase"], "main_menu")
            with self.assertRaises(mcp_client.BridgeError):
                mcp_client.bridge_request("fail_op", env=env)
            with self.assertRaises(mcp_client.BridgeError):
                mcp_client.bridge_request("trunc_op", env=env)
        finally:
            t.join(timeout=5)
            srv.close()
        self.assertEqual(seen, ["game_state", "fail_op", "trunc_op"])

    def test_mcp_session_persistent_multi_call_and_closed_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            mock_bin = Path(tmp) / "mock-mcp"
            mock_bin.write_text(
                "#!/usr/bin/env python3\n"
                "import json, sys\n"
                "count = 0\n"
                "for line in sys.stdin:\n"
                "    req = json.loads(line)\n"
                "    count += 1\n"
                "    payload = json.dumps({'tool': req['params']['name'], 'count': count})\n"
                "    print(json.dumps({'jsonrpc': '2.0', 'id': req['id'], 'result': {'content': [{'type': 'text', 'text': payload}]}}), flush=True)\n"
            )
            mock_bin.chmod(0o755)
            sess = mcp_client.McpSession(binary=mock_bin, env={"FM_BRIDGE_ADDR": "127.0.0.1:27128"})
            with sess:
                self.assertEqual(sess.call("server_status"), {"tool": "server_status", "count": 1})
                self.assertEqual(sess.call("game_state"), {"tool": "game_state", "count": 2})
            with self.assertRaisesRegex(RuntimeError, "closed"):
                sess.call("game_state")


if __name__ == "__main__":
    unittest.main()
