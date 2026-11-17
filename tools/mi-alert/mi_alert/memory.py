"""Markdown memory store: search and append investigation findings."""
from __future__ import annotations

import re
from datetime import date
from pathlib import Path
from typing import Any

from .config import _repo_root

MEMORY_DIR = "memory"
INCIDENTS = "incidents"
INDEX = "INDEX.md"


def memory_root() -> Path:
    return _repo_root() / MEMORY_DIR


def _iter_markdown() -> list[Path]:
    root = memory_root()
    if not root.exists():
        return []
    return sorted(p for p in root.rglob("*.md") if p.name != INDEX)


def _frontmatter(text: str) -> dict[str, str]:
    if not text.startswith("---"):
        return {}
    end = text.find("\n---", 3)
    if end < 0:
        return {}
    out: dict[str, str] = {}
    for line in text[3:end].strip().splitlines():
        if ":" in line:
            k, v = line.split(":", 1)
            out[k.strip()] = v.strip().strip('"')
    return out


def search(query: str, limit: int = 20) -> list[dict[str, Any]]:
    needle = query.lower()
    hits: list[dict[str, Any]] = []
    for path in _iter_markdown():
        text = path.read_text(encoding="utf-8", errors="replace")
        meta = _frontmatter(text)
        lines = text.splitlines()
        for idx, line in enumerate(lines, 1):
            if needle in line.lower():
                start = max(0, idx - 2)
                snippet = "\n".join(lines[start:idx + 1])
                hits.append({
                    "file": str(path.relative_to(_repo_root())),
                    "line": idx,
                    "title": meta.get("title") or path.stem,
                    "service": meta.get("service"),
                    "snippet": snippet,
                })
                break
        if len(hits) >= limit:
            break
    return hits


def list_entries() -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []
    for path in _iter_markdown():
        meta = _frontmatter(path.read_text(encoding="utf-8", errors="replace"))
        out.append({
            "file": str(path.relative_to(_repo_root())),
            "title": meta.get("title") or path.stem,
            "service": meta.get("service"),
            "date": meta.get("date"),
            "alert_id": meta.get("alert_id"),
            "tags": meta.get("tags"),
        })
    return out


def _slug(text: str) -> str:
    slug = re.sub(r"[^a-zA-Z0-9一-鿿]+", "-", text).strip("-").lower()
    return slug[:60] or "finding"


def add(title: str, service: str | None = None, alert_id: str | None = None,
        root_cause: str | None = None, evidence: str | None = None,
        tags: str | None = None, body: str | None = None) -> dict[str, Any]:
    root = memory_root()
    incidents = root / INCIDENTS
    incidents.mkdir(parents=True, exist_ok=True)
    today = date.today().isoformat()
    path = incidents / f"{today}-{_slug(title)}.md"
    if path.exists():
        path = incidents / f"{today}-{_slug(title)}-{int(date.today().strftime('%H%M%S'))}.md"

    lines = [
        "---",
        f"title: {title}",
        f"service: {service or ''}",
        f"alert_id: {alert_id or ''}",
        f"root_cause: {(root_cause or '').replace(chr(10), ' ')}",
        f"tags: {tags or ''}",
        f"date: {today}",
        "---",
        "",
        f"# {title}",
        "",
        "## 结论",
        "",
        root_cause or "(待补充)",
        "",
        "## 证据",
        "",
        evidence or "(待补充)",
        "",
    ]
    if body:
        lines += ["## 详情", "", body, ""]
    path.write_text("\n".join(lines), encoding="utf-8")

    index = root / INDEX
    index.parent.mkdir(parents=True, exist_ok=True)
    entry = f"- [{today}] [{title}]({INCIDENTS}/{path.name}) — {service or '-'} {tags or ''}".rstrip()
    with index.open("a", encoding="utf-8") as fh:
        fh.write(entry + "\n")
    return {"file": str(path.relative_to(_repo_root())), "title": title}
