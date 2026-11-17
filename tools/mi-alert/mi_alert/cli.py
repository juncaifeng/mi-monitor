"""mi-alert CLI: read-only tools for investigating a single alert."""
from __future__ import annotations

import argparse
import json
import re
import sys
from datetime import datetime, timedelta, timezone
from typing import Any

from . import __version__
from .aliyun import (
    AliyunError, Client, list_projects_region, pick_alert_project,
)
from .config import Config, load_config, require_credentials
from .memory import add as memory_add
from .memory import list_entries, search as memory_search
from .model import (
    Alert, alert_key, now_utc, parse_arms_event, parse_cms_log, parse_sls_row,
    parse_time, sls_severity, to_cst_str, to_ms, to_s,
)

SLS_ALERT_LOGSTORE = "internal-alert-center-log"


def emit(data: Any, pretty: bool = False, ok: bool = True) -> None:
    payload = {"ok": ok, "data": data} if ok else {"ok": False, "error": str(data)}
    print(json.dumps(payload, ensure_ascii=False, indent=2 if pretty else None,
                     default=str))


def _client(cfg: Config) -> Client:
    return Client(cfg.ak, cfg.sk)


def _severity_match(value: str, wanted: str | None) -> bool:
    if not wanted:
        return True
    if wanted == "P3+":
        return value in ("P3", "P4")
    return value == wanted


def _status_match(value: str, wanted: str | None) -> bool:
    return not wanted or value == wanted


def _q(value: str) -> str:
    return "'" + value + "'"


def _sls_query(name: str | None, status: str | None) -> str:
    parts = []
    if status:
        parts.append('"alert.status": ' + _q(status))
    else:
        # The alert-center logstore records every evaluation; drop the noisy
        # "inactive" rows unless the caller explicitly asks for them.
        parts.append('not "alert.status": ' + _q("inactive"))
    if name:
        parts.append('"alert.alert_name": ' + _q(name))
    return " and ".join(parts)


_SLS_CACHE: dict[str, tuple[str, str]] = {}


def _find_sls_project(cfg: Config, client: Client, region_hint: str) -> tuple[str, str]:
    """Find the sls-alert-* project, scanning common regions if needed."""
    key = cfg.ak
    if key in _SLS_CACHE:
        return _SLS_CACHE[key]
    candidates = [region_hint, cfg.region, "cn-hangzhou", "cn-shanghai",
                  "cn-beijing", "cn-shenzhen", "cn-chengdu"]
    seen: set[str] = set()
    for region in candidates:
        if not region or region in seen:
            continue
        seen.add(region)
        try:
            projects = list_projects_region(region, client)
        except Exception:
            continue
        project = pick_alert_project(projects, region)
        if project:
            _SLS_CACHE[key] = (project, region)
            return project, region
    raise AliyunError("未找到 sls-alert-* 告警中心 project（已扫描常见区域）")


def search_alerts(cfg: Config, client: Client, args: argparse.Namespace) -> list[Alert]:
    region = args.region or cfg.region
    start = parse_time(args.start)
    end = parse_time(args.end)
    if end <= start:
        raise ValueError("--end 必须晚于 --start")
    sources = ["arms", "cms", "sls"] if args.source == "all" else [args.source]
    alerts: list[Alert] = []

    if "arms" in sources:
        # ARMS only serves the last ~6 days and rejects the exact 7-day
        # boundary; clamp the start and use 3-day chunks.
        chunk = timedelta(days=3)
        cursor = max(start, end - timedelta(days=6))
        while cursor < end:
            chunk_end = min(cursor + chunk, end)
            for page in range(1, args.pages + 1):
                data = client.arms_alert_events(
                    region, to_cst_str(cursor), to_cst_str(chunk_end), page=page,
                    size=100, name=args.name,
                )
                events = (data.get("PageBean") or {}).get("Events") or []
                alerts += [parse_arms_event(e) for e in events]
                if len(events) < 100:
                    break
            cursor = chunk_end

    if "cms" in sources:
        # CMS allows at most 15 days per query.
        chunk = timedelta(days=15)
        cursor = start
        while cursor < end:
            chunk_end = min(cursor + chunk, end)
            for page in range(1, args.pages + 1):
                data = client.cms_alert_logs(
                    region, to_ms(cursor), to_ms(chunk_end), page=page,
                    size=100, rule=args.name, instance=args.instance,
                )
                logs = data.get("AlertLogList") or []
                alerts += [parse_cms_log(x) for x in logs]
                if len(logs) < 100:
                    break
            cursor = chunk_end

    if "sls" in sources:
        project, sls_region = _find_sls_project(cfg, client, region)
        query = _sls_query(args.name, args.status)
        for offset in range(0, min(max(args.limit, 100), 500), 100):
            data = client.sls_get_logs(
                project, SLS_ALERT_LOGSTORE, sls_region, to_s(start), to_s(end),
                query=query, line=100, offset=offset, reverse=True,
            )
            rows = data.get("data") or []
            for row in rows:
                alert = parse_sls_row(row)
                if alert:
                    alerts.append(alert)
            if len(rows) < 100:
                break

    if args.name:
        alerts = [a for a in alerts if args.name.lower() in a.title.lower()]
    if args.instance:
        alerts = [a for a in alerts
                  if a.instance and args.instance.lower() in a.instance.lower()]
    if args.severity:
        alerts = [a for a in alerts if _severity_match(a.severity, args.severity)]
    if args.status:
        alerts = [a for a in alerts if _status_match(a.status, args.status)]

    seen: set[str] = set()
    unique: list[Alert] = []
    for alert in sorted(alerts, key=lambda a: a.ts, reverse=True):
        if alert.id in seen:
            continue
        seen.add(alert.id)
        unique.append(alert)
    return unique[:args.limit]


def _detail_window(alert_id: str) -> tuple[str, datetime, datetime, str]:
    """Return (source, start, end, needle) used to re-fetch a single alert."""
    if alert_id.startswith("arms:"):
        match = re.match(r"^arms:(.*):(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}):(\S+)$", alert_id)
        if match:
            name, start_str = match.group(1), match.group(2)
        else:
            rest = alert_id.split(":", 1)[1]
            name, start_str, _sev = rest.rsplit(":", 2)
        try:
            ts = datetime.strptime(start_str, "%Y-%m-%d %H:%M:%S").replace(
                tzinfo=timezone(timedelta(hours=8)))
        except ValueError:
            ts = now_utc() - timedelta(hours=1)
        return "arms", ts - timedelta(hours=2), ts + timedelta(hours=2), name
    if alert_id.startswith("cms:"):
        alert_ms = int(alert_id.rsplit(":", 2)[-2])
        ts = datetime.fromtimestamp(alert_ms / 1000, tz=timezone.utc)
        return "cms", ts - timedelta(days=1), ts + timedelta(days=1), alert_id
    if alert_id.startswith("sls:"):
        body = alert_id.split(":", 1)[1]
        name = body.split(":", 1)[0] if ":" in body else ""
        return "sls", now_utc() - timedelta(hours=24), now_utc(), name
    raise ValueError(f"无法识别的告警 ID: {alert_id}")


def alert_detail(cfg: Config, client: Client, args: argparse.Namespace) -> dict[str, Any]:
    source, start, end, needle = _detail_window(args.id)
    search_args = argparse.Namespace(
        source=source, start=start.isoformat(), end=end.isoformat(),
        name=None, instance=None, severity=None, status=None,
        limit=500, pages=3, region=args.region,
    )
    alerts = search_alerts(cfg, client, search_args)
    for alert in alerts:
        if alert.id == args.id:
            return alert.to_dict(with_raw=True)
    # SLS IDs may shift; fall back to name match.
    for alert in alerts:
        if needle and needle.lower() in alert.title.lower():
            return alert.to_dict(with_raw=True)
    raise LookupError(f"未找到告警 {args.id}（已查询 {source} 近端窗口）")


def alert_rule(cfg: Config, client: Client, args: argparse.Namespace) -> dict[str, Any]:
    region = args.region or cfg.region
    if args.source == "cms":
        return client.cms_metric_rules(region, rule_name=args.name,
                                       namespace=args.namespace,
                                       metric_name=args.metric)
    if args.source == "arms":
        names = [args.name] if args.name else None
        ids = [args.id] if args.id else None
        return client.arms_alert_rules(
            region, names=names, ids=ids,
            alert_type=getattr(args, "alert_type", None),
            cluster_id=getattr(args, "cluster_id", None),
        )
    if args.source == "sls":
        project = args.project
        alert_name = args.name
        if args.id:
            detail = alert_detail(cfg, client, argparse.Namespace(id=args.id, region=region))
            raw = detail.get("raw") or {}
            project = project or raw.get("project")
            alert_name = alert_name or raw.get("alert_name")
        if not project or not alert_name:
            raise ValueError("SLS 规则查询需要 --project 和 --name（或用 --id 反查）")
        return client.sls_get_alert(project, alert_name, region)
    raise ValueError(f"未知 source: {args.source}")


def alert_history(cfg: Config, client: Client, args: argparse.Namespace) -> dict[str, Any]:
    region = args.region or cfg.region
    detail = alert_detail(cfg, client, argparse.Namespace(id=args.id, region=region))
    alert = Alert(**{k: v for k, v in detail.items() if k != "raw"},
                  raw=detail.get("raw"))
    end = now_utc()
    start = end - timedelta(days=args.days)
    search_args = argparse.Namespace(
        source=alert.source, start=start.isoformat(), end=end.isoformat(),
        name=alert_key(alert) if alert.source in ("arms", "sls") else None,
        instance=alert.instance if alert.source == "cms" else None,
        severity=None, status=None, limit=args.limit, pages=5, region=region,
    )
    events = search_alerts(cfg, client, search_args)
    key = alert_key(alert)
    events = [e for e in events if alert_key(e) == key]

    status_counts: dict[str, int] = {}
    severity_counts: dict[str, int] = {}
    for event in events:
        status_counts[event.status] = status_counts.get(event.status, 0) + 1
        severity_counts[event.severity] = severity_counts.get(event.severity, 0) + 1

    # MTTR: pair trigger events with the following resolve event.
    durations: list[int] = []
    open_ts: int | None = None
    for event in sorted(events, key=lambda e: e.ts):
        if event.status in ("active", "firing"):
            open_ts = event.ts
        elif event.status == "resolved":
            if event.end_ts and event.ts and event.end_ts > event.ts:
                durations.append(event.end_ts - event.ts)
            elif open_ts and event.ts > open_ts:
                durations.append(event.ts - open_ts)
            open_ts = None

    return {
        "alert_id": args.id,
        "key": key,
        "source": alert.source,
        "window_days": args.days,
        "occurrences": len(events),
        "distinct_days": len({datetime.fromtimestamp(e.ts, tz=timezone.utc).date()
                              for e in events if e.ts}),
        "first_ts": min((e.ts for e in events if e.ts), default=None),
        "last_ts": max((e.ts for e in events if e.ts), default=None),
        "status_counts": status_counts,
        "severity_counts": severity_counts,
        "mttr_seconds_avg": round(sum(durations) / len(durations)) if durations else None,
        "mttr_samples": len(durations),
        "recent": [e.to_dict() for e in sorted(events, key=lambda x: x.ts, reverse=True)[:20]],
    }


def related_alerts(cfg: Config, client: Client, args: argparse.Namespace) -> list[dict[str, Any]]:
    region = args.region or cfg.region
    detail = alert_detail(cfg, client, argparse.Namespace(id=args.id, region=region))
    alert = Alert(**{k: v for k, v in detail.items() if k != "raw"},
                  raw=detail.get("raw"))
    center = alert.ts or int(now_utc().timestamp())
    start = datetime.fromtimestamp(center - args.minutes * 60, tz=timezone.utc)
    end = datetime.fromtimestamp(center + args.minutes * 60, tz=timezone.utc)
    search_args = argparse.Namespace(
        source="all", start=start.isoformat(), end=end.isoformat(),
        name=None, instance=None, severity=None, status=None,
        limit=args.limit, pages=2, region=region,
    )
    candidates = search_alerts(cfg, client, search_args)
    scored: list[tuple[int, Alert]] = []
    for candidate in candidates:
        if candidate.id == alert.id:
            continue
        score = 0
        if candidate.title == alert.title:
            score += 3
        if alert.instance and candidate.instance == alert.instance:
            score += 2
        if candidate.source == alert.source:
            score += 1
        if abs(candidate.ts - center) <= 300:
            score += 1
        scored.append((score, candidate))
    scored.sort(key=lambda pair: (pair[0], pair[1].ts), reverse=True)
    return [{"score": score, **candidate.to_dict()} for score, candidate in scored[:args.limit]]


def _cms_dimensions(raw: dict[str, Any]) -> dict[str, str]:
    dims: dict[str, str] = {}
    for item in raw.get("Dimensions") or []:
        key = item.get("Key") or item.get("key")
        value = item.get("Value") or item.get("value")
        if key and value:
            dims[key] = value
    if not dims and raw.get("InstanceId"):
        dims["instanceId"] = raw["InstanceId"]
    return dims


def _parse_datapoints(value: Any) -> list[dict[str, Any]]:
    if isinstance(value, str):
        try:
            value = json.loads(value)
        except Exception:
            return []
    if isinstance(value, list):
        return value
    return []


def metrics_around(cfg: Config, client: Client, args: argparse.Namespace) -> dict[str, Any]:
    region = args.region or cfg.region
    start = parse_time(args.start) if args.start else None
    end = parse_time(args.end) if args.end else None
    raw: dict[str, Any] = {}
    source = None

    if args.id:
        detail = alert_detail(cfg, client, argparse.Namespace(id=args.id, region=region))
        raw = detail.get("raw") or {}
        source = detail.get("source")
        if not start or not end:
            center = detail.get("ts") or int(now_utc().timestamp())
            start = datetime.fromtimestamp(center - args.minutes * 60, tz=timezone.utc)
            end = datetime.fromtimestamp(center + args.minutes * 60, tz=timezone.utc)

    if source == "cms" and raw.get("Namespace") and raw.get("MetricName"):
        dims = _cms_dimensions(raw)
        data = client.cms_metric_list(
            region, raw["Namespace"], raw["MetricName"], to_ms(start), to_ms(end),
            period=args.period, dimensions=dims,
        )
        return {
            "source": "cms",
            "namespace": raw["Namespace"],
            "metric": raw["MetricName"],
            "dimensions": dims,
            "period": args.period,
            "points": _parse_datapoints(data.get("Datapoints")),
        }

    if args.prom_query or (cfg.prom_instance_id and cfg.prom_uid):
        query = args.prom_query or cfg.prom_query
        token = client.prom_token(cfg.prom_region)
        data = client.prom_query(
            cfg.prom_region, cfg.prom_instance_id, cfg.prom_uid, cfg.prom_product,
            token, query, start=to_s(start), end=to_s(end), step=args.period,
        )
        return {
            "source": "prometheus",
            "query": query,
            "instance": cfg.prom_instance_id,
            "start": to_s(start),
            "end": to_s(end),
            "step": args.period,
            "result": data.get("data", {}).get("result", []),
        }

    raise ValueError("该告警没有可直接关联的指标：请传 --prom-query，"
                     "或使用 CMS 来源的告警（自动按 Namespace/MetricName 查询）")


def traces_around(cfg: Config, client: Client, args: argparse.Namespace) -> dict[str, Any]:
    region = args.region or cfg.region
    start = parse_time(args.start) if args.start else None
    end = parse_time(args.end) if args.end else None
    if args.id and (not start or not end):
        detail = alert_detail(cfg, client, argparse.Namespace(id=args.id, region=region))
        center = detail.get("ts") or int(now_utc().timestamp())
        start = datetime.fromtimestamp(center - args.minutes * 60, tz=timezone.utc)
        end = datetime.fromtimestamp(center + args.minutes * 60, tz=timezone.utc)
    if not start or not end:
        raise ValueError("需要 --start/--end 或 --id")
    data = client.arms_search_traces(
        region, to_ms(start), to_ms(end), service=args.service,
        operation=args.operation, min_duration=args.min_duration,
    )
    traces = data.get("TraceInfos") or data.get("Traces") or data.get("Data") or []
    return {
        "start": to_ms(start),
        "end": to_ms(end),
        "service": args.service,
        "count": len(traces) if isinstance(traces, list) else None,
        "traces": traces[:args.limit] if isinstance(traces, list) else traces,
    }


def trace_detail(cfg: Config, client: Client, args: argparse.Namespace) -> dict[str, Any]:
    region = args.region or cfg.region
    start = to_ms(parse_time(args.start)) if args.start else None
    end = to_ms(parse_time(args.end)) if args.end else None
    return client.arms_get_trace(region, args.trace_id, start, end)


def logs_around(cfg: Config, client: Client, args: argparse.Namespace) -> dict[str, Any]:
    region = args.region or cfg.region
    start = parse_time(args.start)
    end = parse_time(args.end)
    project = args.project
    logstore = args.logstore
    query = args.query

    if args.id:
        detail = alert_detail(cfg, client, argparse.Namespace(id=args.id, region=region))
        raw = detail.get("raw") or {}
        if detail.get("source") == "sls":
            project = project or raw.get("project")
            region = raw.get("region") or region
            logstore = logstore or raw.get("store")
            query = query or "*"
            if not project or not logstore:
                raise ValueError(
                    "该 SLS 告警没有关联的业务日志库（store 为空），"
                    "请手动指定 project/logstore/query"
                )

    if not project or not logstore or not query:
        raise ValueError("需要 --project/--logstore/--query，或对 SLS 告警使用 --id")

    data = client.sls_get_logs(project, logstore, region, to_s(start), to_s(end),
                               query=query, line=args.limit, reverse=True)
    rows = data.get("data") or []
    parsed = []
    for row in rows:
        alert = parse_sls_row(row)
        parsed.append({"alert": alert.to_dict() if alert else None, "raw": row})
    return {
        "project": project,
        "logstore": logstore,
        "query": query,
        "count": len(rows),
        "rows": parsed,
    }


def build_parser() -> argparse.ArgumentParser:
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--pretty", action="store_true", help="indent JSON output")

    parser = argparse.ArgumentParser(
        prog="mi-alert",
        description="Read-only alert investigation tools for mi-monitor.",
        parents=[common],
    )
    parser.add_argument("--version", action="version", version=__version__)
    sub = parser.add_subparsers(dest="command", required=True)

    def add(name: str, help_text: str) -> argparse.ArgumentParser:
        return sub.add_parser(name, help=help_text, parents=[common])

    s = add("search-alerts", "search alerts across ARMS/CMS/SLS")
    s.add_argument("--source", choices=["all", "arms", "cms", "sls"], default="all")
    s.add_argument("--start", default="-24h")
    s.add_argument("--end", default="now")
    s.add_argument("--name", help="alert/rule name substring")
    s.add_argument("--instance", help="instance/project substring")
    s.add_argument("--severity", help="P1 | P2 | P3 | P4 | P3+ | info")
    s.add_argument("--status", help="active | firing | resolved | silenced | error | pending")
    s.add_argument("--limit", type=int, default=50)
    s.add_argument("--pages", type=int, default=3)
    s.add_argument("--region")
    s.add_argument("--with-raw", action="store_true")

    d = add("alert-detail", "fetch one alert with its raw payload")
    d.add_argument("--id", required=True)
    d.add_argument("--region")

    r = add("alert-rule", "fetch the rule behind an alert")
    r.add_argument("--source", choices=["cms", "arms", "sls"], required=True)
    r.add_argument("--name")
    r.add_argument("--id")
    r.add_argument("--namespace")
    r.add_argument("--metric")
    r.add_argument("--project")
    r.add_argument("--alert-type", default="APPLICATION_MONITORING_ALERT_RULE")
    r.add_argument("--cluster-id")
    r.add_argument("--region")

    h = add("alert-history", "occurrences / MTTR for the same alert rule")
    h.add_argument("--id", required=True)
    h.add_argument("--days", type=int, default=7)
    h.add_argument("--limit", type=int, default=500)
    h.add_argument("--region")

    rel = add("related-alerts", "other alerts near this one")
    rel.add_argument("--id", required=True)
    rel.add_argument("--minutes", type=int, default=30)
    rel.add_argument("--limit", type=int, default=30)
    rel.add_argument("--region")

    m = add("metrics-around", "metrics around the alert window")
    m.add_argument("--id")
    m.add_argument("--start")
    m.add_argument("--end")
    m.add_argument("--minutes", type=int, default=30)
    m.add_argument("--period", type=int, default=60)
    m.add_argument("--prom-query")
    m.add_argument("--region")

    t = add("traces-around", "ARMS traces around the alert window")
    t.add_argument("--id")
    t.add_argument("--start")
    t.add_argument("--end")
    t.add_argument("--minutes", type=int, default=30)
    t.add_argument("--service")
    t.add_argument("--operation")
    t.add_argument("--min-duration", type=int)
    t.add_argument("--limit", type=int, default=20)
    t.add_argument("--region")

    td = add("trace-detail", "ARMS trace detail by trace id")
    td.add_argument("--trace-id", required=True)
    td.add_argument("--start")
    td.add_argument("--end")
    td.add_argument("--region")

    lg = add("logs-around", "query SLS logs in a window")
    lg.add_argument("--id")
    lg.add_argument("--project")
    lg.add_argument("--logstore")
    lg.add_argument("--query")
    lg.add_argument("--start", default="-30m")
    lg.add_argument("--end", default="now")
    lg.add_argument("--limit", type=int, default=50)
    lg.add_argument("--region")

    mem = add("memory", "search or append markdown memory")
    memsub = mem.add_subparsers(dest="memory_command", required=True)
    ms = memsub.add_parser("search", parents=[common])
    ms.add_argument("query")
    ms.add_argument("--limit", type=int, default=20)
    memsub.add_parser("list", parents=[common])
    ma = memsub.add_parser("add", parents=[common])
    ma.add_argument("--title", required=True)
    ma.add_argument("--service")
    ma.add_argument("--alert-id")
    ma.add_argument("--root-cause")
    ma.add_argument("--evidence")
    ma.add_argument("--tags")
    ma.add_argument("--body")

    cfgp = add("config", "show effective configuration (secrets masked)")
    cfgsub = cfgp.add_subparsers(dest="config_command", required=True)
    cfgsub.add_parser("show", parents=[common])

    return parser


def _normalize_argv(argv: list[str]) -> list[str]:
    """Allow '--start -30m' (argparse would treat -30m as an option)."""
    out: list[str] = []
    i = 0
    while i < len(argv):
        if (argv[i] in ("--start", "--end") and i + 1 < len(argv)
                and re.fullmatch(r"[+-]\d+[mhdw]", argv[i + 1])):
            out.append(f"{argv[i]}={argv[i + 1]}")
            i += 2
        else:
            out.append(argv[i])
            i += 1
    return out


def main(argv: list[str] | None = None) -> int:
    argv = _normalize_argv(list(sys.argv[1:] if argv is None else argv))
    args = build_parser().parse_args(argv)
    pretty = getattr(args, "pretty", False)
    try:
        if args.command == "memory":
            if args.memory_command == "search":
                data = memory_search(args.query, args.limit)
            elif args.memory_command == "list":
                data = list_entries()
            else:
                data = memory_add(
                    title=args.title, service=args.service, alert_id=args.alert_id,
                    root_cause=args.root_cause, evidence=args.evidence,
                    tags=args.tags, body=args.body,
                )
            emit(data, pretty)
            return 0

        cfg = load_config()
        if args.command == "config":
            emit({
                "ak": cfg.masked_ak,
                "region": cfg.region,
                "prom_region": cfg.prom_region,
                "prom_instance_id": cfg.prom_instance_id,
                "prom_uid": cfg.prom_uid,
                "prom_product": cfg.prom_product,
                "sources": cfg.sources,
            }, pretty)
            return 0

        require_credentials(cfg)
        client = _client(cfg)

        if args.command == "search-alerts":
            alerts = search_alerts(cfg, client, args)
            data = [a.to_dict(with_raw=args.with_raw) for a in alerts]
        elif args.command == "alert-detail":
            data = alert_detail(cfg, client, args)
        elif args.command == "alert-rule":
            data = alert_rule(cfg, client, args)
        elif args.command == "alert-history":
            data = alert_history(cfg, client, args)
        elif args.command == "related-alerts":
            data = related_alerts(cfg, client, args)
        elif args.command == "metrics-around":
            data = metrics_around(cfg, client, args)
        elif args.command == "traces-around":
            data = traces_around(cfg, client, args)
        elif args.command == "trace-detail":
            data = trace_detail(cfg, client, args)
        elif args.command == "logs-around":
            data = logs_around(cfg, client, args)
        else:
            raise ValueError(f"未知命令: {args.command}")

        emit(data, pretty)
        return 0
    except (AliyunError, ValueError, LookupError) as exc:
        emit(f"{type(exc).__name__}: {exc}", pretty, ok=False)
        return 1
    except Exception as exc:  # pragma: no cover - defensive
        emit(f"{type(exc).__name__}: {exc}", pretty, ok=False)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
