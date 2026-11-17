"""In-memory analysis/chat jobs with SSE event streams."""
from __future__ import annotations

import asyncio
import time
import uuid
from dataclasses import dataclass, field
from typing import Any

from pydantic_ai import Agent, UsageLimits
from pydantic_ai.messages import (
    FunctionToolCallEvent,
    FunctionToolResultEvent,
    ModelRequest,
    ModelResponse,
    PartDeltaEvent,
    TextPart,
    TextPartDelta,
    ThinkingPartDelta,
    UserPromptPart,
)

from .compaction import compact_session, session_tokens, should_compact
from .model_factory import build_model
from .providers import resolve_context_window
from .prompts import build_system_prompt
from .settings import load as load_settings
from .store import STORE
from .tools import TOOLS, save_report


@dataclass
class Job:
    id: str
    alert_id: str = ""
    focus: str | None = None
    session_id: str | None = None
    message: str = ""
    alert_ids: list[str] = field(default_factory=list)
    skills: list[str] = field(default_factory=list)
    kind: str = "analyze"  # analyze | chat
    status: str = "queued"
    report: str | None = None
    error: str | None = None
    saved_file: str | None = None
    created: float = field(default_factory=time.time)
    queue: asyncio.Queue = field(default_factory=asyncio.Queue)


JOBS: dict[str, Job] = {}


def create_job(alert_id: str, focus: str | None = None) -> Job:
    _prune()
    job = Job(id=uuid.uuid4().hex[:12], alert_id=alert_id, focus=focus, kind="analyze")
    JOBS[job.id] = job
    asyncio.create_task(run_job(job))
    return job


def create_chat_job(session_id: str, message: str,
                    alert_ids: list[str] | None = None,
                    skills: list[str] | None = None) -> Job:
    _prune()
    job = Job(
        id=uuid.uuid4().hex[:12],
        session_id=session_id,
        message=message,
        alert_ids=list(alert_ids or []),
        skills=list(skills or []),
        kind="chat",
    )
    JOBS[job.id] = job
    asyncio.create_task(run_chat_job(job))
    return job


def _prune() -> None:
    cutoff = time.time() - 3600
    stale = [jid for jid, job in JOBS.items()
             if job.created < cutoff and job.status in ("done", "error")]
    for jid in stale:
        JOBS.pop(jid, None)


def _extract_text(result: Any) -> str:
    try:
        response = result.response
    except Exception:
        return ""
    parts = getattr(response, "parts", []) or []
    return "".join(
        getattr(part, "content", "") for part in parts if isinstance(part, TextPart)
    ).strip()


def _history(messages: list[dict[str, str]]) -> list[Any]:
    out: list[Any] = []
    for message in messages:
        role = message.get("role")
        content = message.get("content") or ""
        if not content or message.get("compacted"):
            continue
        if role == "summary":
            out.append(ModelRequest(parts=[UserPromptPart(
                content="[此前对话摘要]" + chr(10) + content)]))
        elif role == "user":
            out.append(ModelRequest(parts=[UserPromptPart(content=content)]))
        elif role == "assistant":
            out.append(ModelResponse(parts=[TextPart(content=content)]))
    return out


async def _stream(agent: Agent, job: Job, prompt: str,
                  history: list[Any] | None) -> str:
    async def emit(event: dict[str, Any]) -> None:
        await job.queue.put(event)

    settings = load_settings()
    job.status = "running"
    await emit({
        "type": "status", "status": "running",
        "provider": settings.provider, "model": settings.model,
        "session_id": job.session_id,
    })
    limits = UsageLimits(request_limit=max(4, settings.max_steps))

    async with agent.run_stream_events(
        prompt, message_history=history, usage_limits=limits
    ) as events:
        async for event in events:
            if isinstance(event, PartDeltaEvent):
                delta = event.delta
                if isinstance(delta, TextPartDelta) and delta.content_delta:
                    await emit({"type": "text", "delta": delta.content_delta})
                elif isinstance(delta, ThinkingPartDelta) and delta.content_delta:
                    await emit({"type": "thinking", "delta": delta.content_delta})
            elif isinstance(event, FunctionToolCallEvent):
                await emit({
                    "type": "tool_call",
                    "name": event.part.tool_name,
                    "args": event.part.args,
                })
            elif isinstance(event, FunctionToolResultEvent):
                await emit({"type": "tool_result", "name": event.part.tool_name})
        result = events.result

    return _extract_text(result)


async def run_job(job: Job) -> None:
    async def emit(event: dict[str, Any]) -> None:
        await job.queue.put(event)

    try:
        settings = load_settings()
        model = build_model(settings, job.id)
        agent = Agent(model, system_prompt=build_system_prompt(), tools=TOOLS, retries=2)
        prompt = f"请深度分析这条告警：{job.alert_id}"
        if job.focus:
            prompt += f"\n重点关注：{job.focus}"

        report = await _stream(agent, job, prompt, None)
        if not report:
            raise RuntimeError("模型没有返回报告内容")
        job.report = report
        await emit({"type": "report", "markdown": report})
        try:
            saved = await asyncio.to_thread(save_report, job.alert_id, report)
            job.saved_file = saved.get("file")
            await emit({"type": "saved", "file": job.saved_file})
        except Exception as exc:
            await emit({"type": "warn", "message": f"保存 memory 失败: {exc}"})
        job.status = "done"
        await emit({"type": "status", "status": "done"})
    except Exception as exc:
        job.status = "error"
        job.error = f"{type(exc).__name__}: {exc}"
        await emit({"type": "error", "message": job.error})
    finally:
        await emit({"type": "end"})


async def run_chat_job(job: Job) -> None:
    async def emit(event: dict[str, Any]) -> None:
        await job.queue.put(event)

    session_id = job.session_id or STORE.create()["id"]
    job.session_id = session_id
    try:
        settings = load_settings()
        model = build_model(settings, session_id)
        system_prompt = build_system_prompt(job.skills)

        if should_compact(session_id, system_prompt):
            await emit({"type": "compaction", "status": "start"})
            try:
                result = await compact_session(session_id)
                await emit({"type": "compaction", "status": "done", **result})
            except Exception as exc:
                await emit({"type": "compaction", "status": "error",
                            "message": f"{type(exc).__name__}: {exc}"})
        await emit({
            "type": "context",
            "tokens": session_tokens(session_id, system_prompt),
            "limit": resolve_context_window(settings),
        })

        history = _history(STORE.history(session_id))
        agent = Agent(model, system_prompt=system_prompt, tools=TOOLS, retries=2)
        STORE.append(session_id, "user", job.message,
                     {"alert_ids": job.alert_ids, "skills": job.skills})
        STORE.touch_title(session_id, job.message)

        parts: list[str] = []
        if job.alert_ids:
            parts.append("关联告警 ID：\n" + "\n".join(f"- {a}" for a in job.alert_ids))
        if job.skills:
            parts.append("使用技能：" + ", ".join(job.skills))
        parts.append("用户消息：\n" + job.message)
        prompt = "\n\n".join(parts)

        report = await _stream(agent, job, prompt, history)
        if not report:
            raise RuntimeError("模型没有返回内容")
        job.report = report
        STORE.append(session_id, "assistant", report)
        await emit({"type": "report", "markdown": report, "session_id": session_id})
        job.status = "done"
        await emit({"type": "status", "status": "done", "session_id": session_id})
    except Exception as exc:
        job.status = "error"
        job.error = f"{type(exc).__name__}: {exc}"
        await emit({"type": "error", "message": job.error, "session_id": session_id})
    finally:
        await emit({"type": "end", "session_id": session_id})
