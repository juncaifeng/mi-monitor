"""SQLite-backed chat session store."""
from __future__ import annotations

import json
import os
import sqlite3
import threading
import time
import uuid
from pathlib import Path
from typing import Any

DEFAULT_DB = Path(__file__).resolve().parents[1] / "data" / "sessions.db"


class SessionStore:
    def __init__(self, path: str | Path | None = None):
        self.path = Path(path or os.environ.get("MI_AGENT_DB") or DEFAULT_DB)
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self._lock = threading.Lock()
        self._init()

    def _conn(self) -> sqlite3.Connection:
        conn = sqlite3.connect(self.path, timeout=10)
        conn.row_factory = sqlite3.Row
        return conn

    def _run(self, fn):
        conn = self._conn()
        try:
            result = fn(conn)
            conn.commit()
            return result
        finally:
            conn.close()

    def _init(self) -> None:
        def work(conn: sqlite3.Connection):
            conn.executescript(
                """
                CREATE TABLE IF NOT EXISTS sessions (
                    id TEXT PRIMARY KEY,
                    title TEXT NOT NULL,
                    created_at REAL NOT NULL,
                    updated_at REAL NOT NULL
                );
                CREATE TABLE IF NOT EXISTS messages (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    session_id TEXT NOT NULL,
                    role TEXT NOT NULL,
                    content TEXT NOT NULL,
                    meta TEXT NOT NULL DEFAULT '{}',
                    created_at REAL NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_messages_session
                    ON messages(session_id, id);
                """
            )
            cols = [row[1] for row in conn.execute("PRAGMA table_info(messages)")]
            if "compacted" not in cols:
                conn.execute(
                    "ALTER TABLE messages ADD COLUMN compacted INTEGER NOT NULL DEFAULT 0"
                )

        self._run(work)

    def create(self, title: str | None = None) -> dict[str, Any]:
        sid = "ses_" + uuid.uuid4().hex[:12]
        now = time.time()
        title = (title or "新会话").strip() or "新会话"

        def work(conn: sqlite3.Connection):
            conn.execute(
                "INSERT INTO sessions(id,title,created_at,updated_at) VALUES(?,?,?,?)",
                (sid, title, now, now),
            )

        with self._lock:
            self._run(work)
        return self.get(sid) or {"id": sid, "title": title, "messages": []}

    def list(self) -> list[dict[str, Any]]:
        def work(conn: sqlite3.Connection):
            rows = conn.execute(
                "SELECT id,title,created_at,updated_at FROM sessions ORDER BY updated_at DESC"
            ).fetchall()
            return [dict(row) for row in rows]

        return self._run(work)

    def get(self, sid: str) -> dict[str, Any] | None:
        def work(conn: sqlite3.Connection):
            row = conn.execute("SELECT * FROM sessions WHERE id=?", (sid,)).fetchone()
            if not row:
                return None
            messages = conn.execute(
                "SELECT role,content,meta,created_at,compacted FROM messages "
                "WHERE session_id=? ORDER BY id",
                (sid,),
            ).fetchall()
            data = dict(row)
            data["messages"] = [
                {**dict(m), "meta": json.loads(m["meta"] or "{}")} for m in messages
            ]
            return data

        return self._run(work)

    def history(self, sid: str) -> list[dict]:
        data = self.get(sid)
        if not data:
            return []
        return [
            {"role": m["role"], "content": m["content"],
             "compacted": bool(m.get("compacted"))}
            for m in data["messages"]
        ]

    def active_messages(self, sid: str) -> list[dict]:
        return [m for m in self.history(sid) if not m["compacted"]]

    def append_summary(self, sid: str, summary: str) -> None:
        self.append(sid, "summary", summary, {"kind": "compaction"})

    def mark_compacted(self, sid: str, keep_last: int = 6) -> int:
        """Mark all but the last N user/assistant messages as compacted."""

        def work(conn: sqlite3.Connection):
            rows = conn.execute(
                "SELECT id, role FROM messages WHERE session_id=? AND compacted=0 ORDER BY id",
                (sid,),
            ).fetchall()
            user_assistant = [r for r in rows if r["role"] in ("user", "assistant")]
            keep = user_assistant[-keep_last:] if keep_last > 0 else []
            keep_ids = {r["id"] for r in keep}
            targets = [r for r in rows if r["id"] not in keep_ids]
            for row in targets:
                conn.execute("UPDATE messages SET compacted=1 WHERE id=?", (row["id"],))
            return len(targets)

        with self._lock:
            return self._run(work) or 0

    def rename(self, sid: str, title: str) -> dict[str, Any] | None:
        def work(conn: sqlite3.Connection):
            conn.execute(
                "UPDATE sessions SET title=?, updated_at=? WHERE id=?",
                (title.strip() or "新会话", time.time(), sid),
            )

        with self._lock:
            self._run(work)
        return self.get(sid)

    def delete(self, sid: str) -> None:
        def work(conn: sqlite3.Connection):
            conn.execute("DELETE FROM messages WHERE session_id=?", (sid,))
            conn.execute("DELETE FROM sessions WHERE id=?", (sid,))

        with self._lock:
            self._run(work)

    def append(self, sid: str, role: str, content: str,
               meta: dict[str, Any] | None = None) -> None:
        now = time.time()

        def work(conn: sqlite3.Connection):
            conn.execute(
                "INSERT INTO messages(session_id,role,content,meta,created_at) "
                "VALUES(?,?,?,?,?)",
                (sid, role, content, json.dumps(meta or {}, ensure_ascii=False), now),
            )
            conn.execute(
                "UPDATE sessions SET updated_at=? WHERE id=?", (now, sid)
            )

        with self._lock:
            self._run(work)

    def touch_title(self, sid: str, first_message: str) -> None:
        """Set a readable title from the first user message if still default."""
        data = self.get(sid)
        if not data or data["title"] != "新会话":
            return
        title = " ".join(first_message.split())[:40] or "新会话"
        self.rename(sid, title)


STORE = SessionStore()
