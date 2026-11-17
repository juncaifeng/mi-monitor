"""FastAPI entrypoint for the mi-monitor alert investigation agent."""
from __future__ import annotations

import asyncio
import json
from typing import Any

from fastapi import Depends, FastAPI, HTTPException, Request
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import StreamingResponse
from pydantic import BaseModel

from . import __version__
from .compaction import compact_session, session_tokens
from .jobs import JOBS, Job, create_chat_job, create_job
from .prompts import list_skills
from .providers import public_providers, resolve_context_window
from .settings import Settings, load, public, save
from .store import STORE
from .tools import (
    logs_around,
    metrics_around,
    search_alerts_raw,
    traces_around,
)

app = FastAPI(title="mi-monitor agent", version=__version__)
app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_methods=["*"],
    allow_headers=["*"],
)


def require_auth(request: Request) -> None:
    token = load().service_token
    if not token:
        return
    header = request.headers.get("authorization", "")
    if header != f"Bearer {token}":
        raise HTTPException(status_code=401, detail="invalid service token")


class SettingsIn(BaseModel):
    provider: str
    model: str
    base_url: str = ""
    api_key: str | None = None
    temperature: float = 0.2
    max_steps: int = 20
    context_token_limit: int = 32000
    context_window_override: int = 0
    compact_ratio: float = 0.7
    keep_recent: int = 6


class AnalyzeIn(BaseModel):
    alert_id: str
    focus: str | None = None


class SessionIn(BaseModel):
    title: str | None = None


class ChatIn(BaseModel):
    session_id: str | None = None
    message: str
    alert_ids: list[str] = []
    skills: list[str] = []


@app.get("/api/health")
def health() -> dict[str, Any]:
    return {"ok": True, "service": "mi-monitor-agent", "version": __version__}


@app.get("/api/providers", dependencies=[Depends(require_auth)])
def providers() -> dict[str, Any]:
    return {"providers": public_providers()}


@app.get("/api/settings", dependencies=[Depends(require_auth)])
def get_settings() -> dict[str, Any]:
    return public(load())


@app.put("/api/settings", dependencies=[Depends(require_auth)])
def put_settings(body: SettingsIn) -> dict[str, Any]:
    settings: Settings = load()
    settings.provider = body.provider
    settings.model = body.model
    settings.base_url = body.base_url
    if body.api_key is not None:
        settings.api_key = body.api_key
    settings.temperature = body.temperature
    settings.max_steps = body.max_steps
    settings.context_token_limit = body.context_token_limit
    settings.context_window_override = body.context_window_override
    settings.compact_ratio = body.compact_ratio
    settings.keep_recent = body.keep_recent
    save(settings)
    return public(settings)


@app.get("/api/skills", dependencies=[Depends(require_auth)])
def skills() -> dict[str, Any]:
    return {"skills": list_skills()}


@app.get("/api/alerts/search", dependencies=[Depends(require_auth)])
async def alert_search(q: str = "", limit: int = 20) -> dict[str, Any]:
    alerts = await asyncio.to_thread(search_alerts_raw, q, min(max(limit, 1), 50))
    return {"alerts": alerts}


@app.get("/api/observability/logs", dependencies=[Depends(require_auth)])
async def observability_logs(alert_id: str, start: str = "-30m",
                             end: str = "now", limit: int = 50,
                             project: str = "", logstore: str = "",
                             query: str = "") -> Any:
    raw = await logs_around(
        alert_id=alert_id,
        project=project or None,
        logstore=logstore or None,
        query=query or None,
        start=start,
        end=end,
        limit=min(max(limit, 1), 100),
    )
    data = json.loads(raw)
    if isinstance(data, dict) and data.get("error"):
        data.setdefault(
            "hint",
            "该告警没有关联的日志库：请填写 SLS project / logstore / query",
        )
    return data


@app.get("/api/observability/metrics", dependencies=[Depends(require_auth)])
async def observability_metrics(alert_id: str, minutes: int = 30,
                                prom_query: str = "") -> Any:
    raw = await metrics_around(
        alert_id=alert_id,
        minutes=min(max(minutes, 1), 1440),
        prom_query=prom_query or None,
    )
    return json.loads(raw)


@app.get("/api/observability/traces", dependencies=[Depends(require_auth)])
async def observability_traces(alert_id: str, minutes: int = 30,
                               service: str = "", limit: int = 20) -> Any:
    window = min(max(minutes, 1), 1440)
    raw = await traces_around(
        alert_id=alert_id,
        start=f"-{window}m",
        end="now",
        service=service or None,
        limit=min(max(limit, 1), 50),
    )
    return json.loads(raw)


@app.get("/api/sessions", dependencies=[Depends(require_auth)])
def sessions() -> dict[str, Any]:
    return {"sessions": STORE.list()}


@app.post("/api/sessions", dependencies=[Depends(require_auth)])
def create_session(body: SessionIn | None = None) -> dict[str, Any]:
    return STORE.create(body.title if body else None)


@app.get("/api/sessions/{session_id}", dependencies=[Depends(require_auth)])
def get_session(session_id: str) -> dict[str, Any]:
    data = STORE.get(session_id)
    if not data:
        raise HTTPException(status_code=404, detail="session not found")
    settings = load()
    data["tokens"] = session_tokens(session_id)
    data["context_limit"] = resolve_context_window(settings)
    data["compacted_count"] = sum(1 for m in data["messages"] if m.get("compacted"))
    return data


@app.patch("/api/sessions/{session_id}", dependencies=[Depends(require_auth)])
def rename_session(session_id: str, body: SessionIn) -> dict[str, Any]:
    data = STORE.rename(session_id, body.title or "新会话")
    if not data:
        raise HTTPException(status_code=404, detail="session not found")
    return data


@app.post("/api/sessions/{session_id}/compact", dependencies=[Depends(require_auth)])
async def compact(session_id: str) -> dict[str, Any]:
    if not STORE.get(session_id):
        raise HTTPException(status_code=404, detail="session not found")
    return await compact_session(session_id)


@app.delete("/api/sessions/{session_id}", dependencies=[Depends(require_auth)])
def delete_session(session_id: str) -> dict[str, Any]:
    STORE.delete(session_id)
    return {"ok": True}


@app.post("/api/chat", dependencies=[Depends(require_auth)])
async def chat(body: ChatIn) -> dict[str, Any]:
    if not body.message.strip():
        raise HTTPException(status_code=400, detail="message is required")
    session_id = body.session_id
    if not session_id:
        session_id = STORE.create()["id"]
    elif not STORE.get(session_id):
        raise HTTPException(status_code=404, detail="session not found")
    job: Job = create_chat_job(session_id, body.message.strip(),
                               body.alert_ids, body.skills)
    return {"job_id": job.id, "session_id": session_id}


@app.post("/api/analyze", dependencies=[Depends(require_auth)])
async def analyze(body: AnalyzeIn) -> dict[str, Any]:
    if not body.alert_id.strip():
        raise HTTPException(status_code=400, detail="alert_id is required")
    job: Job = create_job(body.alert_id.strip(), body.focus)
    return {"job_id": job.id}


@app.get("/api/jobs/{job_id}", dependencies=[Depends(require_auth)])
def get_job(job_id: str) -> dict[str, Any]:
    job = JOBS.get(job_id)
    if not job:
        raise HTTPException(status_code=404, detail="job not found")
    return {
        "id": job.id,
        "kind": job.kind,
        "session_id": job.session_id,
        "status": job.status,
        "report": job.report,
        "error": job.error,
        "saved_file": job.saved_file,
    }


@app.get("/api/jobs/{job_id}/events", dependencies=[Depends(require_auth)])
async def job_events(job_id: str) -> StreamingResponse:
    job = JOBS.get(job_id)
    if not job:
        raise HTTPException(status_code=404, detail="job not found")

    async def stream():
        try:
            while True:
                event = await job.queue.get()
                yield f"data: {json.dumps(event, ensure_ascii=False)}\n\n"
                if event.get("type") == "end":
                    break
        except asyncio.CancelledError:
            return

    return StreamingResponse(
        stream(),
        media_type="text/event-stream",
        headers={"Cache-Control": "no-cache", "X-Accel-Buffering": "no"},
    )
