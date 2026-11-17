"""Agent tools: thin async wrappers over the mi-alert CLI library."""
from __future__ import annotations

import argparse
import asyncio
import functools
import json
import re
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "mi-alert"))

from mi_alert import cli as mi  # noqa: E402
from mi_alert import memory as mi_memory  # noqa: E402
from mi_alert.aliyun import Client  # noqa: E402
from mi_alert.config import load_config  # noqa: E402


def _ns(**kwargs: Any) -> argparse.Namespace:
    return argparse.Namespace(**kwargs)


def _ctx() -> tuple[Any, Client]:
    cfg = load_config()
    return cfg, Client(cfg.ak, cfg.sk)


def _dump(value: Any) -> str:
    return json.dumps(value, ensure_ascii=False, default=str)


def _safe(fn):
    """Return tool errors as JSON so the agent can continue instead of aborting."""

    @functools.wraps(fn)
    async def wrapper(*args, **kwargs):
        try:
            return await fn(*args, **kwargs)
        except Exception as exc:
            return json.dumps(
                {"error": f"{type(exc).__name__}: {exc}"}, ensure_ascii=False
            )

    return wrapper


@_safe
async def search_alerts(
    source: str = "all",
    start: str = "-24h",
    end: str = "now",
    name: str | None = None,
    instance: str | None = None,
    severity: str | None = None,
    status: str | None = None,
    limit: int = 20,
) -> str:
    """Search alerts across ARMS/CMS/SLS. source=all|arms|cms|sls.
    Time accepts -30m/-24h/-7d/now. Returns normalized alerts with stable ids."""

    def run() -> list[dict[str, Any]]:
        cfg, client = _ctx()
        alerts = mi.search_alerts(cfg, client, _ns(
            source=source, start=start, end=end, name=name, instance=instance,
            severity=severity, status=status, limit=limit, pages=2, region=None,
        ))
        return [a.to_dict() for a in alerts]

    return _dump(await asyncio.to_thread(run))


@_safe
async def alert_detail(alert_id: str) -> str:
    """Fetch one alert by id, including its raw API payload."""

    def run() -> dict[str, Any]:
        cfg, client = _ctx()
        return mi.alert_detail(cfg, client, _ns(id=alert_id, region=None))

    return _dump(await asyncio.to_thread(run))


@_safe
async def alert_rule(
    source: str,
    name: str | None = None,
    alert_id: str | None = None,
    namespace: str | None = None,
    metric: str | None = None,
    project: str | None = None,
    alert_type: str = "APPLICATION_MONITORING_ALERT_RULE",
    cluster_id: str | None = None,
) -> str:
    """Fetch the rule definition behind an alert. source=arms|cms|sls.
    For SLS pass project (or alert_id to resolve it)."""

    def run() -> Any:
        cfg, client = _ctx()
        return mi.alert_rule(cfg, client, _ns(
            source=source, name=name, id=alert_id, namespace=namespace,
            metric=metric, project=project, alert_type=alert_type,
            cluster_id=cluster_id, region=None,
        ))

    return _dump(await asyncio.to_thread(run))


@_safe
async def alert_history(alert_id: str, days: int = 7, limit: int = 300) -> str:
    """Occurrences, status/severity distribution and MTTR for the same alert rule."""

    def run() -> dict[str, Any]:
        cfg, client = _ctx()
        data = mi.alert_history(cfg, client, _ns(
            id=alert_id, days=days, limit=limit, region=None))
        if isinstance(data.get("recent"), list):
            data["recent"] = data["recent"][:10]
        return data

    return _dump(await asyncio.to_thread(run))


@_safe
async def related_alerts(alert_id: str, minutes: int = 30, limit: int = 20) -> str:
    """Other alerts near this one (same instance/name/time window), scored."""

    def run() -> list[dict[str, Any]]:
        cfg, client = _ctx()
        return mi.related_alerts(cfg, client, _ns(
            id=alert_id, minutes=minutes, limit=limit, region=None))

    return _dump(await asyncio.to_thread(run))


@_safe
async def metrics_around(
    alert_id: str | None = None,
    start: str | None = None,
    end: str | None = None,
    minutes: int = 30,
    period: int = 60,
    prom_query: str | None = None,
) -> str:
    """Metrics around the alert. CMS alerts auto-use their Namespace/MetricName;
    otherwise pass prom_query (Prometheus) or explicit start/end."""

    def run() -> dict[str, Any]:
        cfg, client = _ctx()
        data = mi.metrics_around(cfg, client, _ns(
            id=alert_id, start=start, end=end, minutes=minutes,
            period=period, prom_query=prom_query, region=None))
        if isinstance(data.get("points"), list):
            data["points"] = data["points"][:300]
        return data

    return _dump(await asyncio.to_thread(run))


@_safe
async def traces_around(
    alert_id: str | None = None,
    start: str | None = None,
    end: str | None = None,
    service: str | None = None,
    operation: str | None = None,
    min_duration: int | None = None,
    limit: int = 10,
) -> str:
    """ARMS traces around the alert window. Pass service (ARMS app name) or alert_id."""

    def run() -> dict[str, Any]:
        cfg, client = _ctx()
        data = mi.traces_around(cfg, client, _ns(
            id=alert_id, start=start, end=end, minutes=30, service=service,
            operation=operation, min_duration=min_duration, limit=limit, region=None))
        traces = data.get("traces") or []
        if isinstance(traces, list):
            keep = ("ServiceName", "OperationName", "Duration", "TraceID",
                    "Timestamp", "StatusCode", "ServiceIp")
            data["traces"] = [{k: t.get(k) for k in keep if k in t} for t in traces[:limit]]
        return data

    return _dump(await asyncio.to_thread(run))


@_safe
async def logs_around(
    alert_id: str | None = None,
    project: str | None = None,
    logstore: str | None = None,
    query: str | None = None,
    start: str = "-30m",
    end: str = "now",
    limit: int = 20,
) -> str:
    """Query SLS logs in a window. For SLS alerts alert_id auto-resolves project/logstore."""

    def run() -> dict[str, Any]:
        cfg, client = _ctx()
        data = mi.logs_around(cfg, client, _ns(
            id=alert_id, project=project, logstore=logstore, query=query,
            start=start, end=end, limit=limit, region=None))
        rows = data.get("rows") or []
        trimmed = []
        for row in rows[:limit]:
            raw = _dump(row.get("raw") or {})
            trimmed.append({"alert": row.get("alert"), "raw": raw[:1200]})
        data["rows"] = trimmed
        return data

    return _dump(await asyncio.to_thread(run))


@_safe
async def memory_search(query: str, limit: int = 10) -> str:
    """Search past investigation findings in the markdown memory store."""

    def run() -> list[dict[str, Any]]:
        return mi_memory.search(query, limit)

    return _dump(await asyncio.to_thread(run))


@_safe
async def memory_add(
    title: str,
    service: str | None = None,
    alert_id: str | None = None,
    root_cause: str | None = None,
    evidence: str | None = None,
    tags: str | None = None,
    body: str | None = None,
) -> str:
    """Append a structured finding to memory/incidents (markdown + index)."""

    def run() -> dict[str, Any]:
        return mi_memory.add(title=title, service=service, alert_id=alert_id,
                             root_cause=root_cause, evidence=evidence,
                             tags=tags, body=body)

    return _dump(await asyncio.to_thread(run))


def _section(markdown: str, names: list[str]) -> str:
    for name in names:
        match = re.search(rf"^#+\s*{re.escape(name)}\s*$", markdown, re.MULTILINE)
        if not match:
            continue
        start = match.end()
        nxt = re.search(r"^#+\s+", markdown[start:], re.MULTILINE)
        text = markdown[start:start + nxt.start()] if nxt else markdown[start:]
        return text.strip()[:800]
    return ""


def save_report(alert_id: str, report: str) -> dict[str, Any]:
    """Persist the agent report into memory/incidents (called by the service)."""
    root = _section(report, ["结论", "根因", "Root cause", "Conclusion"]) or report[:200]
    return mi_memory.add(
        title=f"告警分析 {alert_id}",
        alert_id=alert_id,
        root_cause=root,
        evidence=report,
        tags="agent",
    )


def search_alerts_raw(query: str = "", limit: int = 20) -> list[dict[str, Any]]:
    """Synchronous alert search used by the chat UI picker."""
    cfg, client = _ctx()
    alerts = mi.search_alerts(cfg, client, _ns(
        source="all", start="-24h", end="now", name=query or None,
        instance=None, severity=None, status=None, limit=limit, pages=1, region=None,
    ))
    seen: set[tuple] = set()
    out: list[dict[str, Any]] = []
    for alert in alerts:
        key = (alert.source, alert.title, alert.severity, alert.status)
        if key in seen:
            continue
        seen.add(key)
        out.append(alert.to_dict())
    return out


TOOLS = [
    search_alerts, alert_detail, alert_rule, alert_history, related_alerts,
    metrics_around, traces_around, logs_around, memory_search, memory_add,
]
