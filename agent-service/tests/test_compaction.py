import tempfile
import unittest
from pathlib import Path

from app.compaction import estimate_tokens
from app.store import SessionStore


class CompactionTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.store = SessionStore(Path(self.tmp.name) / "test.db")

    def tearDown(self):
        self.tmp.cleanup()

    def test_token_estimate(self):
        self.assertGreater(estimate_tokens("你好世界"), 3)
        self.assertGreater(estimate_tokens("hello world"), 1)

    def test_mark_compacted_keeps_recent(self):
        sid = self.store.create()["id"]
        for i in range(10):
            self.store.append(sid, "user", f"q{i}")
            self.store.append(sid, "assistant", f"a{i}")
        compacted = self.store.mark_compacted(sid, keep_last=4)
        self.assertEqual(compacted, 16)
        active = self.store.active_messages(sid)
        self.assertEqual(len(active), 4)
        self.assertEqual(active[-1]["content"], "a9")

    def test_summary_is_active(self):
        sid = self.store.create()["id"]
        self.store.append(sid, "user", "q")
        self.store.append(sid, "assistant", "a")
        self.store.mark_compacted(sid, keep_last=0)
        self.store.append_summary(sid, "summary text")
        active = self.store.active_messages(sid)
        self.assertEqual([m["role"] for m in active], ["summary"])
        self.assertEqual(active[0]["content"], "summary text")


if __name__ == "__main__":
    unittest.main()
