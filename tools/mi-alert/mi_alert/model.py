"""Normalized alert model, time helpers and per-source parsers."""
from __future__ import annotations

import json
from dataclasses import asdict, dataclass, field
from datetime import datetime, timedelta, timezone
from typing import Any

CST = timezone(timedelta(hours=8))


@dataclass
class Alert:
    id: str
    source: str                 # arms | cms | sls
    severity: str               # P1 | P2 | P3 | P4 | info
    status: str                 # active | firing | resolved | silenced | error | pending
    title: str
    instance: str | None
    ts: int                     # unix seconds (start/fire time)
    end_ts: int | None = None
    detail: str | None = None
    raw: dict[str, Any] | None = None

    def to_dict(self, with_raw: bool = False) -> dict[str, Any]:
        data = asdict(self)
        if not with_raw:
            data.pop("raw", None)
        return data


# ---------- time helpers ----------

def now_utc() -> datetime:
    return datetime.now(timezone.utc)


def parse_time(value: str | None, now: datetime | None = None) -> datetime:
    """Parse 'now', '-30m', '-24h', '-7d', ISO or 'YYYY-MM-DD HH:MM:SS' (CST)."""
    base = now or now_utc()
    if not value or value.strip().lower() == "now":
        return base
    text = value.strip()
    if text[0] in "+-" and text[-1] in "mhdw" and text[1:-1].isdigit():
        amount = int(text[1:-1])
        sign = -1 if text[0] == "-" else 1
        unit = {"m": "minutes", "h": "hours", "d": "days", "w": "weeks"}[text[-1]]
        return base + sign * timedelta(**{unit: amount})
    try:
        dt = datetime.fromisoformat(text.replace("Z", "+00:00"))
    except ValueError:
        try:
            dt = datetime.strptime(text, "%Y-%m-%d %H:%M:%S")
        except ValueError as exc:
            raise ValueError(f"无法解析时间: {value}") from exc
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=CST)
    return dt.astimezone(timezone.utc)


def to_cst_str(dt: datetime) -> str:
    return dt.astimezone(CST).strftime("%Y-%m-%d %H:%M:%S")


def to_ms(dt: datetime) -> int:
    return int(dt.timestamp() * 1000)


def to_s(dt: datetime) -> int:
    return int(dt.timestamp())


def cst_str_to_ts(value: str) -> int:
    try:
        dt = datetime.strptime(value, "%Y-%m-%d %H:%M:%S").replace(tzinfo=CST)
        return int(dt.timestamp())
    except Exception:
        return 0


# ---------- source parsers ----------

def sls_severity(num: int) -> str:
    if 2 <= num <= 3:
        return "P1"
    if 4 <= num <= 5:
        return "P2"
    if 6 <= num <= 7:
        return "P3"
    if 8 <= num <= 9:
        return "P4"
    return "info"


def _int(value: Any, default: int = 0) -> int:
    if isinstance(value, bool):
        return default
    if isinstance(value, (int, float)):
        return int(value)
    if isinstance(value, str):
        try:
            return int(float(value))
        except ValueError:
            return default
    return default


def parse_arms_event(event: dict[str, Any]) -> Alert:
    name = event.get("AlertName") or "(未知告警)"
    severity = {
        "critical": "P1", "error": "P2", "warning": "P3", "page": "P4",
    }.get(event.get("Severity", ""), "info")
    status = {
        "Active": "active", "Silenced": "silenced", "Resolved": "resolved",
    }.get(event.get("Status", ""), str(event.get("Status", "")).lower())
    start = event.get("StartTime") or ""
    end = event.get("EndTime") or ""
    return Alert(
        id=f"arms:{name}:{start}:{severity}",
        source="arms",
        severity=severity,
        status=status,
        title=name,
        instance=event.get("IntegrationName"),
        ts=cst_str_to_ts(start),
        end_ts=cst_str_to_ts(end) if end else None,
        detail=event.get("Description"),
        raw=event,
    )


def parse_cms_log(log: dict[str, Any]) -> Alert:
    rule = (log.get("RuleName") or "").strip() or "(未命名规则)"
    instance = log.get("InstanceId") or ""
    metric = log.get("MetricName") or ""
    level = log.get("Level") or ""
    change = log.get("LevelChange") or ""
    alert_ms = _int(log.get("AlertTime"), 0)
    resolved = level == "OK" or change.endswith("->OK")
    severity = level if level in ("P1", "P2", "P3", "P4") else "info"
    title = f"{rule} [{instance}]" if instance else rule
    return Alert(
        id=f"cms:{rule}|{instance}|{metric}:{alert_ms}:{level}",
        source="cms",
        severity=severity,
        status="resolved" if resolved else "active",
        title=title,
        instance=instance or None,
        ts=alert_ms // 1000 if alert_ms else 0,
        detail=metric or None,
        raw=log,
    )


def parse_sls_row(row: dict[str, Any]) -> Alert | None:
    alert_raw = row.get("alert")
    if not alert_raw:
        return None
    try:
        alert = json.loads(alert_raw) if isinstance(alert_raw, str) else alert_raw
    except Exception:
        return None
    name = alert.get("alert_name") or "(未知告警)"
    instance_id = alert.get("alert_instance_id") or ""
    status = (alert.get("status") or "").lower()
    severity = sls_severity(_int(alert.get("severity"), 0))
    fire_t = _int(alert.get("fire_time"), 0)
    resolve_t = _int(alert.get("resolve_time"), 0)
    row_t = _int(row.get("__time__"), 0)
    ts = fire_t if fire_t > 0 else row_t
    project = alert.get("project") or ""
    region = alert.get("region") or ""
    store = alert.get("store") or ""
    detail_bits = [b for b in (project, region, store) if b]
    return Alert(
        id=f"sls:{instance_id}" if instance_id else f"sls:{name}:{ts}:{status}",
        source="sls",
        severity=severity,
        status=status or "unknown",
        title=name,
        instance=project or None,
        ts=ts,
        end_ts=resolve_t if resolve_t > 0 else None,
        detail=" / ".join(detail_bits) or None,
        raw=alert,
    )


def alert_key(alert: Alert) -> str:
    """Stable key used to group repeated occurrences of the same alert rule."""
    if alert.source == "arms":
        return alert.title
    if alert.source == "cms":
        return alert.title
    raw = alert.raw or {}
    return raw.get("alert_name") or alert.title
