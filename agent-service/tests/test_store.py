import tempfile
import unittest
from pathlib import Path

from app.store import SessionStore


class StoreTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.store = SessionStore(Path(self.tmp.name) / "test.db")

    def tearDown(self):
        self.tmp.cleanup()

    def test_crud_and_messages(self):
        session = self.store.create("测试会话")
        sid = session["id"]
        self.assertEqual(self.store.list()[0]["id"], sid)

        self.store.append(sid, "user", "hi")
        self.store.append(sid, "assistant", "hello")
        data = self.store.get(sid)
        self.assertEqual([m["role"] for m in data["messages"]], ["user", "assistant"])
        self.assertEqual(data["messages"][0]["content"], "hi")

        self.store.rename(sid, "重命名")
        self.assertEqual(self.store.get(sid)["title"], "重命名")

        self.store.delete(sid)
        self.assertIsNone(self.store.get(sid))

    def test_history(self):
        sid = self.store.create()["id"]
        self.store.append(sid, "user", "q1")
        self.store.append(sid, "assistant", "a1")
        history = self.store.history(sid)
        self.assertEqual(history, [
            {"role": "user", "content": "q1", "compacted": False},
            {"role": "assistant", "content": "a1", "compacted": False},
        ])


if __name__ == "__main__":
    unittest.main()
