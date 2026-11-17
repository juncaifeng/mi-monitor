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
from .jobs import JOBS, Job, create_job
from .providers import public_providers
from .settings import Settings, load, public, save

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


class AnalyzeIn(BaseModel):
    alert_id: str
    focus: str | None = None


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
    save(settings)
    return public(settings)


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
