use crate::aliyun::{pick_alert_project, AliyunClient};
use chrono::{DateTime, FixedOffset, NaiveDateTime, TimeZone, Utc};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

const SLS_ALERT_LOGSTORE: &str = "internal-alert-center-log";

pub fn now_unix() -> i64 {
    Utc::now().timestamp()
}

pub fn cst_fmt(sec: i64) -> String {
    let offset = FixedOffset::east_opt(8 * 3600).unwrap();
    DateTime::from_timestamp(sec, 0)
        .unwrap_or_else(|| Utc::now())
        .with_timezone(&offset)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

pub fn parse_time_sec(s: &str, now: i64) -> Result<i64, String> {
    let t = s.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("now") {
        return Ok(now);
    }
    let bytes = t.as_bytes();
    if bytes.len() >= 3 && (bytes[0] == b'-' || bytes[0] == b'+') && bytes[bytes.len() - 1].is_ascii_alphabetic() {
        let unit = *bytes.last().unwrap() as char;
        if let Ok(n) = t[1..t.len() - 1].parse::<i64>() {
            let mult = match unit {
                's' => 1,
                'm' => 60,
                'h' => 3600,
                'd' => 86400,
                'w' => 604800,
                _ => 0,
            };
            if mult > 0 {
                return Ok(now + if bytes[0] == b'-' { -n * mult } else { n * mult });
            }
        }
    }
    if t.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(n) = t.parse::<i64>() {
            return Ok(if n > 100_000_000_000 { n / 1000 } else { n });
        }
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(t) {
        return Ok(dt.timestamp());
    }
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(t, fmt) {
            let cst = FixedOffset::east_opt(8 * 3600).unwrap();
            if let Some(dt) = cst.from_local_datetime(&naive).single() {
                return Ok(dt.timestamp());
            }
        }
    }
    Err(format!("无法解析时间: {t}"))
}

fn val_str(v: &Value, key: &str) -> Option<String> {
    match v.get(key) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn val_i64(v: &Value, key: &str, default: i64) -> i64 {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(default),
        Some(Value::String(s)) => s.parse::<f64>().map(|f| f as i64).unwrap_or(default),
        _ => default,
    }
}

pub fn sls_severity(num: i64) -> &'static str {
    match num {
        2..=3 => "P1",
        4..=5 => "P2",
        6..=7 => "P3",
        8..=9 => "P4",
        _ => "info",
    }
}

fn parse_arms_event(e: &Value) -> Option<Value> {
    let name = val_str(e, "AlertName").unwrap_or_else(|| "(未知告警)".into());
    let sev_raw = val_str(e, "Severity").unwrap_or_default();
    let severity = match sev_raw.as_str() {
        "critical" => "P1",
        "error" => "P2",
        "warning" => "P3",
        "page" => "P4",
        _ => "info",
    };
    let st_raw = val_str(e, "Status").unwrap_or_default();
    let status = match st_raw.as_str() {
        "Active" => "active".to_string(),
        "Silenced" => "silenced".to_string(),
        "Resolved" => "resolved".to_string(),
        other => other.to_lowercase(),
    };
    let start = val_str(e, "StartTime").unwrap_or_default();
    let ts = parse_time_sec(&start, now_unix()).unwrap_or_else(|_| now_unix());
    let end_str = val_str(e, "EndTime");
    let end_ts = end_str.as_deref().and_then(|s| parse_time_sec(s, 0).ok()).filter(|&x| x > 0);
    let mut obj = Map::new();
    obj.insert("id".to_string(), json!(format!("arms:{name}:{start}:{severity}")));
    obj.insert("source".to_string(), json!("arms"));
    obj.insert("severity".to_string(), json!(severity));
    obj.insert("status".to_string(), json!(status));
    obj.insert("title".to_string(), json!(name));
    obj.insert("instance".to_string(), val_str(e, "IntegrationName").map(|s| json!(s)).unwrap_or(Value::Null));
    obj.insert("ts".to_string(), json!(ts));
    if let Some(end) = end_ts {
        obj.insert("end_ts".to_string(), json!(end));
    }
    obj.insert("detail".to_string(), val_str(e, "Description").map(|s| json!(s)).unwrap_or(Value::Null));
    obj.insert("raw".to_string(), e.clone());
    Some(Value::Object(obj))
}

fn parse_cms_log(log: &Value) -> Value {
    let rule = val_str(log, "RuleName").unwrap_or_else(|| "(未命名规则)".into());
    let instance = val_str(log, "InstanceId").unwrap_or_default();
    let metric = val_str(log, "MetricName").unwrap_or_default();
    let level = val_str(log, "Level").unwrap_or_default();
    let change = val_str(log, "LevelChange").unwrap_or_default();
    let resolved = level == "OK" || change.ends_with("->OK");
    let severity = if matches!(level.as_str(), "P1" | "P2" | "P3" | "P4") { level.as_str() } else { "info" };
    let status = if resolved { "resolved" } else { "active" };
    let title = if !instance.is_empty() { format!("{rule} [{instance}]") } else { rule.clone() };
    let alert_ms = val_i64(log, "AlertTime", 0);
    let ts = if alert_ms > 0 { alert_ms / 1000 } else { 0 };
    json!({
        "id": format!("cms:{rule}|{instance}|{metric}:{alert_ms}:{level}"),
        "source": "cms",
        "severity": severity,
        "status": status,
        "title": title,
        "instance": if instance.is_empty() { Value::Null } else { json!(instance) },
        "ts": ts,
        "detail": if metric.is_empty() { Value::Null } else { json!(metric) },
        "raw": log.clone(),
    })
}

fn parse_sls_row(row: &Value) -> Option<Value> {
    let alert_val = match row.get("alert") {
        Some(Value::String(s)) => serde_json::from_str::<Value>(s).ok()?,
        Some(v @ Value::Object(_)) => v.clone(),
        _ => return None,
    };
    let name = val_str(&alert_val, "alert_name").unwrap_or_else(|| "(未知告警)".into());
    let instance_id = val_str(&alert_val, "alert_instance_id").unwrap_or_default();
    let status = val_str(&alert_val, "status").unwrap_or_else(|| "unknown".into()).to_lowercase();
    let severity = sls_severity(val_i64(&alert_val, "severity", 0));
    let fire_t = val_i64(&alert_val, "fire_time", 0);
    let resolve_t = val_i64(&alert_val, "resolve_time", 0);
    let row_t = val_i64(row, "__time__", 0);
    let ts = if fire_t > 0 { fire_t } else { row_t };
    let project = val_str(&alert_val, "project").unwrap_or_default();
    let region = val_str(&alert_val, "region").unwrap_or_default();
    let store = val_str(&alert_val, "store").unwrap_or_default();
    let bits: Vec<&String> = [&project, &region, &store].into_iter().filter(|b| !b.is_empty()).collect();
    let detail = bits.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" / ");
    let id = if !instance_id.is_empty() {
        format!("sls:{instance_id}")
    } else {
        format!("sls:{name}:{ts}:{status}")
    };
    Some(json!({
        "id": id,
        "source": "sls",
        "severity": severity,
        "status": status,
        "title": name,
        "instance": if project.is_empty() { Value::Null } else { json!(project) },
        "ts": ts,
        "end_ts": if resolve_t > 0 { json!(resolve_t) } else { Value::Null },
        "detail": if detail.is_empty() { Value::Null } else { json!(detail) },
        "raw": alert_val,
    }))
}

fn sev_match(sev: &str, wanted: &str) -> bool {
    if wanted == "P3+" {
        sev == "P3" || sev == "P4"
    } else if wanted.eq_ignore_ascii_case("info") {
        sev == "info"
    } else {
        sev.eq_ignore_ascii_case(wanted)
    }
}

fn status_match(st: &str, wanted: &str) -> bool {
    match wanted {
        "active" => st == "active" || st == "firing",
        "firing" => st == "firing" || st == "active",
        "resolved" => st == "resolved",
        other => st.eq_ignore_ascii_case(other),
    }
}

fn sls_proj_cache() -> &'static Mutex<HashMap<String, (String, String)>> {
    static C: OnceLock<Mutex<HashMap<String, (String, String)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

pub async fn find_sls_alert_project(client: &AliyunClient, region_hint: &str) -> Result<(String, String), String> {
    {
        let cache = sls_proj_cache().lock().unwrap();
        if let Some(found) = cache.get("default") {
            return Ok(found.clone());
        }
    }
    let candidates = [region_hint, "cn-hangzhou", "cn-shanghai", "cn-beijing", "cn-shenzhen", "cn-chengdu"];
    for r in candidates {
        if r.is_empty() { continue; }
        if let Ok(names) = client.sls_list_projects(r).await {
            if let Some(proj) = pick_alert_project(&names, r) {
                sls_proj_cache().lock().unwrap().insert("default".to_string(), (proj.clone(), r.to_string()));
                return Ok((proj, r.to_string()));
            }
        }
    }
    Err("未找到 sls-alert-* 告警中心 project（已扫描常见区域）".into())
}

#[allow(clippy::too_many_arguments)]
pub async fn search_alerts_internal(
    client: &AliyunClient,
    region: &str,
    start_s: i64,
    end_s: i64,
    source: &str,
    name: Option<&str>,
    instance: Option<&str>,
    severity: Option<&str>,
    status: Option<&str>,
    limit: usize,
    pages: u32,
) -> Result<Vec<Value>, String> {
    if end_s <= start_s {
        return Err("结束时间必须晚于开始时间".into());
    }
    let limit = limit.clamp(1, 500);
    let sources: Vec<&str> = if source == "all" || source.is_empty() {
        vec!["arms", "cms", "sls"]
    } else {
        vec![source]
    };
    let mut alerts: Vec<Value> = Vec::new();

    if sources.contains(&"arms") {
        let mut cursor = start_s.max(end_s - 6 * 86400);
        while cursor < end_s {
            let chunk_end = (cursor + 3 * 86400).min(end_s);
            for page in 1..=pages.min(5) {
                let mut params = BTreeMap::new();
                params.insert("StartTime".to_string(), cst_fmt(cursor));
                params.insert("EndTime".to_string(), cst_fmt(chunk_end));
                params.insert("Page".to_string(), page.to_string());
                params.insert("Size".to_string(), "100".into());
                if let Some(n) = name.filter(|s| !s.is_empty()) {
                    params.insert("AlertName".to_string(), n.to_string());
                }
                let data = client.rpc(&format!("arms.{region}.aliyuncs.com"), "ListAlertEvents", "2019-08-08", params).await?;
                let events = data.pointer("/PageBean/Events").and_then(|e| e.as_array()).cloned().unwrap_or_default();
                let len = events.len();
                for e in &events {
                    if let Some(a) = parse_arms_event(e) {
                        alerts.push(a);
                    }
                }
                if len < 100 { break; }
            }
            cursor = chunk_end;
        }
    }

    if sources.contains(&"cms") {
        let mut cursor = start_s;
        while cursor < end_s {
            let chunk_end = (cursor + 15 * 86400).min(end_s);
            for page in 1..=pages.min(5) {
                let mut params = BTreeMap::new();
                params.insert("StartTime".to_string(), (cursor * 1000).to_string());
                params.insert("EndTime".to_string(), (chunk_end * 1000).to_string());
                params.insert("PageNumber".to_string(), page.to_string());
                params.insert("PageSize".to_string(), "100".into());
                if let Some(n) = name.filter(|s| !s.is_empty()) {
                    params.insert("RuleName".to_string(), n.to_string());
                }
                if let Some(inst) = instance.filter(|s| !s.is_empty()) {
                    params.insert("InstanceId".to_string(), inst.to_string());
                }
                let data = client.rpc(&format!("metrics.{region}.aliyuncs.com"), "DescribeAlertLogList", "2019-01-01", params).await?;
                let logs = data.get("AlertLogList").and_then(|e| e.as_array()).cloned().unwrap_or_default();
                let len = logs.len();
                for l in &logs {
                    alerts.push(parse_cms_log(l));
                }
                if len < 100 { break; }
            }
            cursor = chunk_end;
        }
    }

    if sources.contains(&"sls") {
        if let Ok((project, sls_region)) = find_sls_alert_project(client, region).await {
            let q = match status.filter(|s| !s.is_empty()) {
                Some(st) => format!("\"alert.status\": \"{}\"", st.replace('"', "")),
                None => "not \"alert.status\": \"inactive\"".to_string(),
            };
            let mut parts = vec![q];
            if let Some(n) = name.filter(|s| !s.is_empty()) {
                parts.push(format!("\"alert.alert_name\": \"{}\"", n.replace('"', "")));
            }
            let query = parts.join(" and ");
            for offset in (0..limit.max(100).min(500)).step_by(100) {
                let data = client.sls_logs(&project, SLS_ALERT_LOGSTORE, &sls_region, start_s, end_s, &query, 100, offset as u32).await?;
                let rows = data.get("data").and_then(|r| r.as_array()).cloned().unwrap_or_default();
                let len = rows.len();
                for r in &rows {
                    if let Some(a) = parse_sls_row(r) {
                        alerts.push(a);
                    }
                }
                if len < 100 { break; }
            }
        }
    }

    if let Some(n) = name.filter(|s| !s.is_empty()) {
        let low = n.to_lowercase();
        alerts.retain(|a| a.get("title").and_then(|v| v.as_str()).unwrap_or("").to_lowercase().contains(&low));
    }
    if let Some(inst) = instance.filter(|s| !s.is_empty()) {
        let low = inst.to_lowercase();
        alerts.retain(|a| a.get("instance").and_then(|v| v.as_str()).unwrap_or("").to_lowercase().contains(&low));
    }
    if let Some(sv) = severity.filter(|s| !s.is_empty()) {
        alerts.retain(|a| sev_match(a.get("severity").and_then(|v| v.as_str()).unwrap_or(""), sv));
    }
    if let Some(st) = status.filter(|s| !s.is_empty()) {
        alerts.retain(|a| status_match(a.get("status").and_then(|v| v.as_str()).unwrap_or(""), st));
    }

    alerts.sort_by_key(|a| std::cmp::Reverse(a.get("ts").and_then(|v| v.as_i64()).unwrap_or(0)));
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for a in alerts {
        let id = a.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if seen.insert(id) {
            unique.push(a);
        }
    }
    unique.truncate(limit);
    Ok(unique)
}

fn alert_window_for_id(id: &str, now: i64) -> Result<(&'static str, i64, i64, String), String> {
    if let Some(rest) = id.strip_prefix("arms:") {
        // arms:{name}:{YYYY-MM-DD HH:mm:ss}:{sev} — extract trailing 19-char timestamp before :sev
        if let Some(sp) = rest.rfind(':') {
            let before = &rest[..sp];
            let bchars: Vec<char> = before.chars().collect();
            if bchars.len() >= 20 {
                let start_str: String = bchars[bchars.len() - 19..].iter().collect();
                let name: String = bchars[..bchars.len() - 20].iter().collect();
                if let Ok(ts) = parse_time_sec(&start_str, now - 3600) {
                    return Ok(("arms", ts - 7200, ts + 7200, name));
                }
            }
        }
        return Ok(("arms", now - 86400, now, rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("cms:") {
        // cms:{rule}|{instance}|{metric}:{alert_ms}:{level}
        let ts_ms: Vec<&str> = rest.rsplitn(3, ':').collect();
        let ms = ts_ms.get(1).and_then(|s| s.parse::<i64>().ok()).unwrap_or(now * 1000);
        return Ok(("cms", ms / 1000 - 86400, ms / 1000 + 86400, rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("sls:") {
        let name = if rest.contains(':') { rest.split(':').next().unwrap_or("").to_string() } else { String::new() };
        return Ok(("sls", now - 86400, now, name));
    }
    // Treat non-prefixed input as alert name search
    Ok(("all", now - 86400, now, id.to_string()))
}

pub fn strip_raw(a: &Value) -> Value {
    let mut obj = a.as_object().cloned().unwrap_or_default();
    obj.remove("raw");
    Value::Object(obj)
}

pub fn alert_key_of(a: &Value) -> String {
    let source = a.get("source").and_then(|v| v.as_str()).unwrap_or("");
    if source == "sls" {
        if let Some(raw_name) = a.pointer("/raw/alert_name").and_then(|v| v.as_str()) {
            return raw_name.to_string();
        }
    }
    a.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string()
}

pub async fn alert_detail_internal(client: &AliyunClient, region: &str, id: &str) -> Result<Value, String> {
    let now = now_unix();
    let (source, start_s, end_s, needle) = alert_window_for_id(id, now)?;
    let list = search_alerts_internal(client, region, start_s, end_s, source, None, None, None, None, 500, 3).await?;
    for a in &list {
        if a.get("id").and_then(|v| v.as_str()) == Some(id) {
            return Ok(a.clone());
        }
    }
    let low = needle.to_lowercase();
    for a in &list {
        if !low.is_empty() && a.get("title").and_then(|v| v.as_str()).unwrap_or("").to_lowercase().contains(&low) {
            return Ok(a.clone());
        }
    }
    // Second fallback: search by name text directly
    if !needle.is_empty() {
        let list2 = search_alerts_internal(client, region, now - 86400, now, source, Some(&needle), None, None, None, 50, 2).await?;
        if let Some(first) = list2.into_iter().next() {
            return Ok(first);
        }
    }
    Err(format!("未找到告警 {id}（已查询 {source} 近端窗口）"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_and_absolute_time_parse() {
        let now = 1_700_000_000i64;
        assert_eq!(parse_time_sec("now", now).unwrap(), now);
        assert_eq!(parse_time_sec("-30m", now).unwrap(), now - 1800);
        assert_eq!(parse_time_sec("-2h", now).unwrap(), now - 7200);
        assert_eq!(parse_time_sec("-1d", now).unwrap(), now - 86400);
        assert_eq!(parse_time_sec("1700000000000", now).unwrap(), 1700000000);
        // CST naive string: 2023-11-14 22:13:20 CST == 2023-11-14 14:13:20 UTC == 1700000000 - offset
        let ts = parse_time_sec("2023-11-14 14:13:20", now).unwrap();
        assert_eq!(cst_fmt(ts), "2023-11-14 14:13:20");
    }

    #[test]
    fn severity_and_status_matching() {
        assert!(sev_match("P3", "P3+"));
        assert!(sev_match("P4", "P3+"));
        assert!(!sev_match("P2", "P3+"));
        assert!(status_match("active", "firing"));
        assert!(status_match("firing", "active"));
    }

    #[test]
    fn alert_id_window_parsing() {
        let now = 1_700_000_000i64;
        let (src, start, end, needle) = alert_window_for_id("arms:CPU高:2023-11-14 21:00:00:P1", now).unwrap();
        assert_eq!(src, "arms");
        assert_eq!(needle, "CPU高");
        assert!(end > start);
        let (csrc, _cs, _ce, _cn) = alert_window_for_id("cms:rule|rm-1|cpu:1700000000000:P1", now).unwrap();
        assert_eq!(csrc, "cms");
    }
}
