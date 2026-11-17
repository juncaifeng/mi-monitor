"""In-memory analysis jobs with SSE event streams."""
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
    PartDeltaEvent,
    TextPart,
    TextPartDelta,
)

from .model_factory import build_model
from .prompts import build_system_prompt
from .settings import load as load_settings
from .tools import TOOLS, save_report


@dataclass
class Job:
    id: str
    alert_id: str
    focus: str | None = None
    status: str = "queued"
    report: str | None = None
    error: str | None = None
    saved_file: str | None = None
    created: float = field(default_factory=time.time)
    queue: asyncio.Queue = field(default_factory=asyncio.Queue)


JOBS: dict[str, Job] = {}


def create_job(alert_id: str, focus: str | None = None) -> Job:
    _prune()
    job = Job(id=uuid.uuid4().hex[:12], alert_id=alert_id, focus=focus)
    JOBS[job.id] = job
    asyncio.create_task(run_job(job))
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


async def run_job(job: Job) -> None:
    async def emit(event: dict[str, Any]) -> None:
        await job.queue.put(event)

    try:
        settings = load_settings()
        job.status = "running"
        await emit({
            "type": "status", "status": "running",
            "provider": settings.provider, "model": settings.model,
        })
        model = build_model(settings)
        agent = Agent(model, system_prompt=build_system_prompt(), tools=TOOLS, retries=2)
        prompt = f"请深度分析这条告警：{job.alert_id}"
        if job.focus:
            prompt += f"\n重点关注：{job.focus}"
        limits = UsageLimits(request_limit=max(4, settings.max_steps))

        async with agent.run_stream_events(prompt, usage_limits=limits) as events:
            async for event in events:
                if isinstance(event, PartDeltaEvent) and isinstance(event.delta, TextPartDelta):
                    delta = event.delta.content_delta
                    if delta:
                        await emit({"type": "text", "delta": delta})
                elif isinstance(event, FunctionToolCallEvent):
                    await emit({
                        "type": "tool_call",
                        "name": event.part.tool_name,
                        "args": event.part.args,
                    })
                elif isinstance(event, FunctionToolResultEvent):
                    await emit({"type": "tool_result", "name": event.part.tool_name})
            result = events.result

        report = _extract_text(result)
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
