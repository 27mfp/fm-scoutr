"""Offline checks for the career smoke-test sequence."""

import os
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import Mock, call


run_smoke = runpy.run_path(str(Path(__file__).with_name("career-smoke.py")))["run_smoke"]


class CareerSmokeTests(unittest.TestCase):
    def test_reads_offer_by_id_and_verifies_disk_write(self):
        with tempfile.TemporaryDirectory() as tmp:
            save = Path(tmp) / "scoutr-experiment-fixture.fm"
            save.touch()
            before = save.stat().st_mtime_ns

            def saved():
                after = before + 2_000_000_000
                os.utime(save, ns=(after, after))
                return {"saved": True, "updated_paths": [str(save)]}

            replies = iter([
                {"phase": "in_game", "is_live_match": False},
                {"dry_run": True},
                {"stopped": "blocked", "blocker": {"tool": "game_trade_offer", "id": "offer-42"}},
                {"kind": "loan", "actions": ["Accept Offer"]},
                {"open_panels": ["TransferOfferTool"]},
                {"matches": [{"path": "0/back", "shown": True, "enabled": True}]},
                {"pressed": True},
                {"open_panels": []},
                saved,
                {"saves": [{"path": str(save), "game_date": "2027-01-01"}]},
            ])
            mcp = Mock()

            def next_reply(*_):
                reply = next(replies)
                return reply() if callable(reply) else reply

            mcp.call.side_effect = next_reply
            run_smoke(mcp, save, 5)
            self.assertEqual(mcp.call.call_args_list, [
                call("game_state", None),
                call("game_advance", {"days_or_times": 5, "answer": "none"}),
                call("game_advance", {"days_or_times": 5, "answer": "none", "apply": True}),
                call("game_trade_offer", {"message_id": "offer-42", "action": "read"}),
                call("game_state", None),
                call("game_ui_find", {"name": "BackButton"}),
                call("game_ui_press", {"path": "0/back", "apply": True}),
                call("game_state", None),
                call("game_save", {"apply": True}),
                call("save_list", {"root": str(save.parent), "limit": 50}),
            ])

    def test_resumes_advance_after_a_busy_stop(self):
        mcp = Mock()
        mcp.call.side_effect = [
            {"phase": "in_game", "is_live_match": False},
            {"dry_run": True},
            {"stopped": "busy", "continues": 2, "is_processing": True},
            {"is_processing": True},
            {"is_processing": False},
            {"stopped": "blocked", "continues": 1, "blocker": {"tool": "game_squad_register", "title": "Registration"}},
        ]
        with self.assertRaisesRegex(RuntimeError, "Registration"):
            run_smoke(mcp, Path("scoutr-experiment-unused.fm"), 5)
        self.assertEqual(mcp.call.call_args_list[2:], [
            call("game_advance", {"days_or_times": 5, "answer": "none", "apply": True}),
            call("game_state", None),
            call("game_state", None),
            call("game_advance", {"days_or_times": 3, "answer": "none", "apply": True}),
        ])

    def test_stops_on_a_different_decision(self):
        mcp = Mock()
        mcp.call.side_effect = [
            {"phase": "in_game", "is_live_match": False},
            {"dry_run": True},
            {"stopped": "blocked", "blocker": {"tool": "game_squad_register", "title": "Registration"}},
        ]
        with self.assertRaisesRegex(RuntimeError, "Registration"):
            run_smoke(mcp, Path("scoutr-experiment-unused.fm"), 5)
        self.assertEqual(mcp.call.call_count, 3)


if __name__ == "__main__":
    unittest.main()
