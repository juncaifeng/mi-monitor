"""Context compaction: summarize older messages using the compaction skill."""
from __future__ import annotations

from typing import Any

from pydantic_ai import Agent, UsageLimits
from pydantic_ai.messages import TextPart

from .model_factory import build_model
from .prompts import load_skill
from .settings import load as load_settings
from .store import STORE


def estimate_tokens(text: str) -> int:
    cjk = sum(1 for ch in text if "一" <= ch <= "鿿")
    return int(cjk + (len(text) - cjk) / 4)


def session_tokens(sid: str, system_prompt: str = "") -> int:
    total = estimate_tokens(system_prompt)
    for message in STORE.active_messages(sid):
        total += estimate_tokens(message["content"]) + 8
    return total


def should_compact(sid: str, system_prompt: str = "") -> bool:
    settings = load_settings()
    limit = max(1000, settings.context_token_limit)
    ratio = min(max(settings.compact_ratio, 0.1), 0.95)
    messages = [m for m in STORE.active_messages(sid) if m["role"] in ("user", "assistant")]
    if len(messages) <= settings.keep_recent + 1:
        return False
    return session_tokens(sid, system_prompt) >= int(limit * ratio)


def _transcript(sid: str, cap: int = 100_000) -> str:
    lines = []
    for message in STORE.active_messages(sid):
        if message["role"] == "summary":
            continue
        lines.append(f"[{message['role']}] {message['content']}")
    text = "\n\n".join(lines)
    if len(text) > cap:
        text = text[:20_000] + "\n\n...[中间内容省略]...\n\n" + text[-(cap - 20_000):]
    return text


async def compact_session(sid: str) -> dict[str, Any]:
    settings = load_settings()
    before = session_tokens(sid)
    transcript = _transcript(sid)
    if not transcript.strip():
        return {"summary": "", "before_tokens": before,
                "after_tokens": before, "compacted": 0}

    skill = load_skill("conversation-compaction")
    model = build_model(settings, sid)
    agent = Agent(model, system_prompt=skill)
    result = await agent.run(
        "请压缩下面这段告警调查对话：\n\n" + transcript,
        usage_limits=UsageLimits(request_limit=2),
    )
    summary = "".join(
        getattr(part, "content", "")
        for part in result.response.parts
        if isinstance(part, TextPart)
    ).strip()
    if not summary:
        raise RuntimeError("压缩没有返回摘要")

    compacted = STORE.mark_compacted(sid, settings.keep_recent)
    STORE.append_summary(sid, summary)
    after = session_tokens(sid)
    return {
        "summary": summary,
        "before_tokens": before,
        "after_tokens": after,
        "compacted": compacted,
    }
