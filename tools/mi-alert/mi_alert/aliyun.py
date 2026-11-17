"""Read-only Aliyun API client for alert investigation.

Implements the same signing schemes as the desktop app:
  - RPC style (ARMS / CMS OpenAPI): HMAC-SHA1 over sorted query params
  - ROA style (SLS): HMAC-SHA1 over canonical headers + uppercase-hex MD5 body
"""
from __future__ import annotations

import base64
import hashlib
import hmac
import json
import urllib.error
import urllib.parse
import urllib.request
import uuid
from datetime import datetime, timezone
from typing import Any

USER_AGENT = "mi-alert/0.1"


class AliyunError(RuntimeError):
    pass


def pct(value: Any) -> str:
    return urllib.parse.quote(str(value), safe="-_.~")


def _hmac_sha1_b64(key: str, data: str) -> str:
    digest = hmac.new(key.encode(), data.encode(), hashlib.sha1).digest()
    return base64.b64encode(digest).decode()


def _md5_hex_upper(data: bytes) -> str:
    return hashlib.md5(data).hexdigest().upper()


def _http(method: str, url: str, headers: dict[str, str], body: bytes | None = None,
          timeout: int = 25) -> tuple[int, bytes]:
    req = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return resp.status, resp.read()
    except urllib.error.HTTPError as exc:
        return exc.code, exc.read()
    except Exception as exc:  # network errors
        raise AliyunError(f"请求失败: {exc}") from exc


def _json_or_error(status: int, raw: bytes, what: str) -> Any:
    text = raw.decode("utf-8", "replace")
    if status >= 400:
        raise AliyunError(f"{what} HTTP {status}: {text[:300]}")
    try:
        return json.loads(text)
    except Exception as exc:
        raise AliyunError(f"{what} 响应不是 JSON: {text[:200]}") from exc


class Client:
    def __init__(self, ak: str, sk: str):
        self.ak = ak
        self.sk = sk

    # ---------- RPC (ARMS / CMS) ----------
    def rpc(self, host: str, action: str, version: str,
            params: dict[str, Any] | None = None) -> dict[str, Any]:
        query: dict[str, str] = {
            "AccessKeyId": self.ak,
            "Action": action,
            "Format": "JSON",
            "SignatureMethod": "HMAC-SHA1",
            "SignatureNonce": uuid.uuid4().hex,
            "SignatureVersion": "1.0",
            "Timestamp": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "Version": version,
        }
        for k, v in (params or {}).items():
            if v is None:
                continue
            if isinstance(v, bool):
                query[k] = "true" if v else "false"
            else:
                query[k] = str(v)
        qs = "&".join(f"{pct(k)}={pct(v)}" for k, v in sorted(query.items()))
        signature = _hmac_sha1_b64(self.sk + "&", "GET&%2F&" + pct(qs))
        url = f"https://{host}/?{qs}&Signature={pct(signature)}"
        status, raw = _http("GET", url, {"User-Agent": USER_AGENT})
        return _json_or_error(status, raw, action)

    # ---------- ROA (SLS) ----------
    def sls(self, project: str, region: str, method: str, resource: str,
            body: dict[str, Any] | None = None, query: dict[str, str] | None = None,
            timeout: int = 30) -> Any:
        host = f"{project}.{region}.log.aliyuncs.com"
        date = datetime.now(timezone.utc).strftime("%a, %d %b %Y %H:%M:%S GMT")
        body_bytes = json.dumps(body).encode() if body is not None else b""
        headers: dict[str, str] = {
            "Date": date,
            "x-log-apiversion": "0.6.0",
            "x-log-signaturemethod": "hmac-sha1",
            "x-log-bodyrawsize": str(len(body_bytes)),
            "Host": host,
        }
        content_md5 = ""
        if body_bytes:
            content_md5 = _md5_hex_upper(body_bytes)
            headers["Content-MD5"] = content_md5
            headers["Content-Type"] = "application/json"
        canonical = "".join(
            f"{k}:{v}\n" for k, v in sorted(headers.items())
            if k.lower().startswith(("x-log-", "x-acs-"))
            and not k.lower().startswith("x-log-meta-")
        )
        content_type = "application/json" if body_bytes else ""
        string_to_sign = f"{method}\n{content_md5}\n{content_type}\n{date}\n{canonical}{resource}"
        signature = _hmac_sha1_b64(self.sk, string_to_sign)
        headers["Authorization"] = f"LOG {self.ak}:{signature}"
        url = f"https://{host}{resource}"
        if query:
            url += "?" + urllib.parse.urlencode(query)
        status, raw = _http(method, url, headers, body_bytes or None, timeout)
        return _json_or_error(status, raw, f"SLS {resource}")

    # ---------- Prometheus (ARMS) ----------
    def prom_token(self, region: str) -> str:
        data = self.rpc(f"arms.{region}.aliyuncs.com", "GetPrometheusApiToken",
                        "2019-08-08", {"RegionId": region})
        token = data.get("Token")
        if not token:
            raise AliyunError("GetPrometheusApiToken 未返回 Token")
        return token

    def prom_query(self, region: str, instance_id: str, uid: str, product: str,
                   token: str, query: str, start: float | None = None,
                   end: float | None = None, step: int | None = None) -> dict[str, Any]:
        base = (f"http://{region}.arms.aliyuncs.com:9090/api/v1/prometheus/"
                f"{instance_id}/{uid}/{product}/{region}/api/v1")
        path = "/query_range" if start is not None and end is not None else "/query"
        params: dict[str, Any] = {"query": query}
        if start is not None and end is not None:
            params.update({"start": start, "end": end, "step": step or 60})
        url = base + path + "?" + urllib.parse.urlencode(params)
        status, raw = _http("GET", url, {"Authorization": f"Bearer {token}",
                                         "User-Agent": USER_AGENT})
        data = _json_or_error(status, raw, "Prometheus")
        if data.get("status") != "success":
            raise AliyunError(f"Prometheus 查询失败: {data.get('error')}")
        return data

    # ---------- ARMS ----------
    def arms_alert_events(self, region: str, start_cst: str, end_cst: str,
                          page: int = 1, size: int = 100, status: str | None = None,
                          name: str | None = None) -> dict[str, Any]:
        params: dict[str, Any] = {
            "Page": page, "Size": size, "StartTime": start_cst, "EndTime": end_cst,
        }
        if status:
            params["Status"] = status
        if name:
            params["AlertName"] = name
        return self.rpc(f"arms.{region}.aliyuncs.com", "ListAlertEvents",
                        "2019-08-08", params)

    def arms_search_traces(self, region: str, start_ms: int, end_ms: int,
                           service: str | None = None, operation: str | None = None,
                           min_duration: int | None = None,
                           reverse: bool = True) -> dict[str, Any]:
        params: dict[str, Any] = {
            "RegionId": region, "StartTime": start_ms, "EndTime": end_ms,
            "Reverse": reverse,
        }
        if service:
            params["ServiceName"] = service
        if operation:
            params["OperationName"] = operation
        if min_duration is not None:
            params["MinDuration"] = min_duration
        return self.rpc(f"arms.{region}.aliyuncs.com", "SearchTraces", "2019-08-08", params)

    def arms_get_trace(self, region: str, trace_id: str,
                       start_ms: int | None = None, end_ms: int | None = None) -> dict[str, Any]:
        params: dict[str, Any] = {"RegionId": region, "TraceID": trace_id}
        if start_ms is not None:
            params["StartTime"] = start_ms
        if end_ms is not None:
            params["EndTime"] = end_ms
        return self.rpc(f"arms.{region}.aliyuncs.com", "GetTrace", "2019-08-08", params)

    def arms_alert_rules(self, region: str, names: list[str] | None = None,
                         ids: list[str] | None = None, alert_type: str | None = None,
                         status: str | None = None, cluster_id: str | None = None,
                         page: int = 1, size: int = 50) -> dict[str, Any]:
        params: dict[str, Any] = {"RegionId": region, "Page": page, "Size": size}
        if names:
            params["AlertNames"] = json.dumps(names, ensure_ascii=False)
        if ids:
            params["AlertIds"] = json.dumps(ids, ensure_ascii=False)
        params["AlertType"] = alert_type or "APPLICATION_MONITORING_ALERT_RULE"
        if cluster_id:
            params["ClusterId"] = cluster_id
        if status:
            params["AlertStatus"] = status
        return self.rpc(f"arms.{region}.aliyuncs.com", "GetAlertRules", "2019-08-08", params)

    def arms_silence_policies(self, region: str, name: str | None = None,
                              page: int = 1, size: int = 50,
                              detail: bool = True) -> dict[str, Any]:
        params: dict[str, Any] = {
            "RegionId": region, "Page": page, "Size": size, "IsDetail": detail,
        }
        if name:
            params["Name"] = name
        return self.rpc(f"arms.{region}.aliyuncs.com", "ListSilencePolicies",
                        "2019-08-08", params)

    # ---------- CMS ----------
    def cms_alert_logs(self, region: str, start_ms: int, end_ms: int,
                       page: int = 1, size: int = 100, rule: str | None = None,
                       instance: str | None = None, level: str | None = None) -> dict[str, Any]:
        params: dict[str, Any] = {
            "PageNumber": page, "PageSize": size,
            "StartTime": start_ms, "EndTime": end_ms,
        }
        if rule:
            params["RuleName"] = rule
        if instance:
            params["InstanceId"] = instance
        if level:
            params["Level"] = level
        return self.rpc(f"metrics.{region}.aliyuncs.com", "DescribeAlertLogList",
                        "2019-01-01", params)

    def cms_metric_rules(self, region: str, rule_name: str | None = None,
                         namespace: str | None = None, metric_name: str | None = None,
                         page: int = 1, size: int = 50) -> dict[str, Any]:
        params: dict[str, Any] = {"Page": page, "PageSize": size}
        if rule_name:
            params["RuleName"] = rule_name
        if namespace:
            params["Namespace"] = namespace
        if metric_name:
            params["MetricName"] = metric_name
        return self.rpc(f"metrics.{region}.aliyuncs.com", "DescribeMetricRuleList",
                        "2019-01-01", params)

    def cms_metric_list(self, region: str, namespace: str, metric: str,
                        start_ms: int, end_ms: int, period: int = 60,
                        dimensions: dict[str, str] | None = None) -> dict[str, Any]:
        params: dict[str, Any] = {
            "Namespace": namespace, "MetricName": metric,
            "StartTime": start_ms, "EndTime": end_ms, "Period": period, "Length": 1440,
        }
        if dimensions:
            params["Dimensions"] = json.dumps(
                [{"key": k, "value": v} for k, v in dimensions.items()],
                ensure_ascii=False,
            )
        return self.rpc(f"metrics.{region}.aliyuncs.com", "DescribeMetricList",
                        "2019-01-01", params)

    # ---------- SLS ----------
    def sls_get_logs(self, project: str, logstore: str, region: str,
                     from_s: int, to_s: int, query: str = "*",
                     line: int = 100, offset: int = 0,
                     reverse: bool = True) -> dict[str, Any]:
        body = {
            "from": from_s, "to": to_s, "query": query,
            "line": line, "offset": offset, "reverse": reverse,
        }
        return self.sls(project, region, "POST", f"/logstores/{logstore}/logs", body=body)

    def sls_get_alert(self, project: str, alert_name: str, region: str) -> dict[str, Any]:
        return self.sls(project, region, "GET", f"/alerts/{urllib.parse.quote(alert_name)}")

    def sls_list_alerts(self, project: str, region: str,
                        logstore: str | None = None,
                        offset: int = 0, size: int = 100) -> dict[str, Any]:
        query = {"offset": str(offset), "size": str(size)}
        if logstore:
            query["logstore"] = logstore
        return self.sls(project, region, "GET", "/alerts", query=query)


def pick_alert_project(projects: list[dict[str, Any]], region: str) -> str | None:
    suffix = f"-{region}"
    names = [p.get("projectName", "") for p in projects]
    alert = [n for n in names if n.startswith("sls-alert-")]
    preferred = [n for n in alert if n.endswith(suffix)]
    return (preferred or alert or [None])[0]


def list_projects_region(region: str, client: Client) -> list[dict[str, Any]]:
    """SLS ListProject lives on the region endpoint: GET https://{region}.log.aliyuncs.com/."""
    host = f"{region}.log.aliyuncs.com"
    date = datetime.now(timezone.utc).strftime("%a, %d %b %Y %H:%M:%S GMT")
    headers = {
        "Date": date,
        "x-log-apiversion": "0.6.0",
        "x-log-signaturemethod": "hmac-sha1",
        "x-log-bodyrawsize": "0",
        "Host": host,
    }
    canonical = "".join(
        f"{k}:{v}\n" for k, v in sorted(headers.items())
        if k.lower().startswith(("x-log-", "x-acs-"))
    )
    string_to_sign = f"GET\n\n\n{date}\n{canonical}/"
    headers["Authorization"] = f"LOG {client.ak}:{_hmac_sha1_b64(client.sk, string_to_sign)}"
    status, raw = _http("GET", f"https://{host}/", headers)
    data = _json_or_error(status, raw, "SLS ListProject")
    return data.get("projects", [])
