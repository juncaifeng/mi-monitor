use crate::model::{AlertItem, MqQueue, SourceStats};
use base64::Engine;
use chrono::{Duration, FixedOffset, TimeZone, Utc};
use hmac::{Hmac, Mac};
use md5::{Digest, Md5};
use serde_json::{json, Value};
use sha1::Sha1;
use std::collections::{BTreeMap, HashMap};

/// Aliyun SLS GetLogs SQL: alerts currently firing (last 15 min window),
/// aggregated by alert name.
pub const SLS_FIRING_QUERY: &str = "* | select \"alert.alert_name\" as name, min(cast(\"alert.severity\" as bigint)) as sev, count(distinct \"alert.alert_instance_id\") as instances, max(cast(\"alert.fire_time\" as bigint)) as fire_t, \"alert.region\" as region where \"alert.status\"='firing' and cast(\"alert.fire_time\" as bigint)>0 group by name, region order by fire_t desc limit 50";

/// Aliyun SLS GetLogs SQL: alert rules that failed to execute (last 15 min).
pub const SLS_ERROR_QUERY: &str = "* | select \"alert.alert_name\" as name, count(*) as c where \"alert.status\"='error' group by name order by c desc limit 20";

fn pct(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn hmac_sha1_b64(key: &str, data: &str) -> String {
    let mut mac = Hmac::<Sha1>::new_from_slice(key.as_bytes()).expect("HMAC accepts any key size");
    mac.update(data.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes())
}

fn hex_upper(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02X}", b)).collect()
}

fn truncate(s: &str, max: usize) -> String {
    let cleaned = s.replace('\n', " ");
    if cleaned.chars().count() <= max {
        cleaned
    } else {
        let t: String = cleaned.chars().take(max).collect();
        format!("{t}…")
    }
}

fn row_str(row: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    }
}

/// "YYYY-MM-DD HH:mm:ss" in China Standard Time (UTC+8), as Aliyun consoles use.
pub fn cst_now() -> String {
    cst_shifted(0)
}

pub fn cst_start(hours_ago: i64) -> String {
    cst_shifted(-hours_ago * 3600)
}

fn cst_shifted(offset_secs: i64) -> String {
    let tz = FixedOffset::east_opt(8 * 3600).expect("valid tz");
    (Utc::now() + Duration::seconds(offset_secs))
        .with_timezone(&tz)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

fn parse_cst(s: &str) -> i64 {
    let tz = FixedOffset::east_opt(8 * 3600).expect("valid tz");
    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
        .ok()
        .and_then(|dt| tz.from_local_datetime(&dt).single())
        .map(|d| d.timestamp())
        .unwrap_or(0)
}

fn sls_severity(num: i64) -> &'static str {
    match num {
        1..=3 => "P1",
        4..=5 => "P2",
        6..=7 => "P3",
        8..=9 => "P4",
        _ => "info",
    }
}

/// JSON integer that may be encoded as a number or a numeric string.
fn json_i64(value: &serde_json::Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|s| s.parse::<i64>().ok()))
}

pub struct AliyunClient {
    http: reqwest::Client,
    ak: String,
    sk: String,
}

impl AliyunClient {
    pub fn new(http: reqwest::Client, ak: String, sk: String) -> Self {
        Self { http, ak, sk }
    }

    /// RPC-style signed GET (ARMS / CMS OpenAPI).
    pub async fn rpc(
        &self,
        host: &str,
        action: &str,
        version: &str,
        params: BTreeMap<String, String>,
    ) -> Result<Value, String> {
        self.rpc_method(host, action, version, params, "GET").await
    }

    /// RPC-style signed request supporting GET (query) and POST (form-urlencoded body).
    /// Some Alibaba Cloud read-only actions (e.g. ECI DescribeContainerGroupStatus)
    /// strictly reject GET with 403 UnsupportedHTTPMethod and require POST.
    pub async fn rpc_method(
        &self,
        host: &str,
        action: &str,
        version: &str,
        mut params: BTreeMap<String, String>,
        method: &str,
    ) -> Result<Value, String> {
        let is_post = method.eq_ignore_ascii_case("POST");
        let verb = if is_post { "POST" } else { "GET" };

        params.insert("AccessKeyId".into(), self.ak.clone());
        params.insert("Action".into(), action.into());
        params.insert("Format".into(), "JSON".into());
        params.insert("SignatureMethod".into(), "HMAC-SHA1".into());
        params.insert(
            "SignatureNonce".into(),
            uuid::Uuid::new_v4().simple().to_string(),
        );
        params.insert("SignatureVersion".into(), "1.0".into());
        params.insert(
            "Timestamp".into(),
            Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        );
        params.insert("Version".into(), version.into());

        let canonical: String = params
            .iter()
            .map(|(k, v)| format!("{}={}", pct(k), pct(v)))
            .collect::<Vec<_>>()
            .join("&");
        let string_to_sign = format!("{verb}&%2F&{}", pct(&canonical));
        let signature = hmac_sha1_b64(&format!("{}&", self.sk), &string_to_sign);

        let resp = if is_post {
            params.insert("Signature".into(), signature);
            let form_body: String = params
                .iter()
                .map(|(k, v)| format!("{}={}", pct(k), pct(v)))
                .collect::<Vec<_>>()
                .join("&");
            self.http
                .post(format!("https://{host}/"))
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(form_body)
                .send()
                .await
        } else {
            let url = format!("https://{host}/?{canonical}&Signature={}", pct(&signature));
            self.http.get(&url).send().await
        }
        .map_err(|e| format!("{action} 请求失败: {e}"))?;

        let status = resp.status();
        let text = resp.text().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            let detail = match serde_json::from_str::<Value>(&text) {
                Ok(v) => {
                    let code = v.get("Code").and_then(|c| c.as_str()).unwrap_or("");
                    let msg = v.get("Message").and_then(|m| m.as_str()).unwrap_or("");
                    if !code.is_empty() || !msg.is_empty() {
                        format!("Code={code} Message={msg}")
                    } else {
                        truncate(&text, 300)
                    }
                }
                Err(_) => truncate(&text, 300),
            };
            return Err(format!("{action} HTTP {}: {detail}", status.as_u16()));
        }
        serde_json::from_str(&text).map_err(|e| format!("{action} 响应解析失败: {e}"))
    }

    /// Standard Alibaba Cloud POP ROA signed GET (e.g. ACK cs product).
    pub async fn roa_get(
        &self,
        host: &str,
        path: &str,
        query: &BTreeMap<String, String>,
        version: &str,
    ) -> Result<Value, String> {
        if host.is_empty()
            || !host.ends_with(".aliyuncs.com")
            || host.contains("..")
            || !host.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
        {
            return Err(format!("ROA host 未通过安全校验: {host}"));
        }
        if !path.starts_with('/') || path.contains("..") || path.contains('\n') || path.contains(' ') {
            return Err(format!("ROA path 不合法: {path}"));
        }

        let accept = "application/json";
        let content_type = "application/json";
        let date = Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string();

        let mut x_acs: BTreeMap<String, String> = BTreeMap::new();
        x_acs.insert("x-acs-signature-method".into(), "HMAC-SHA1".into());
        x_acs.insert("x-acs-signature-nonce".into(), uuid::Uuid::new_v4().simple().to_string());
        x_acs.insert("x-acs-version".into(), version.to_string());
        let canonical_headers: String = x_acs
            .iter()
            .map(|(k, v)| format!("{k}:{v}\n"))
            .collect();

        let mut cr = path.to_string();
        let qs: String = query
            .iter()
            .map(|(k, v)| format!("{}={}", pct(k), pct(v)))
            .collect::<Vec<_>>()
            .join("&");
        if !qs.is_empty() {
            cr.push('?');
            cr.push_str(&qs);
        }

        let string_to_sign = format!(
            "GET\n{accept}\n\n{content_type}\n{date}\n{canonical_headers}{cr}"
        );
        let signature = hmac_sha1_b64(&self.sk, &string_to_sign);

        let url = if qs.is_empty() {
            format!("https://{host}{path}")
        } else {
            format!("https://{host}{path}?{qs}")
        };
        let mut req = self
            .http
            .get(&url)
            .header("Accept", accept)
            .header("Content-Type", content_type)
            .header("Date", &date)
            .header("Authorization", format!("acs {}:{}", self.ak, signature));
        for (k, v) in &x_acs {
            req = req.header(k.as_str(), v.as_str());
        }

        let resp = req.send().await.map_err(|e| format!("ROA 请求失败: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!("ROA HTTP {}: {}", status.as_u16(), truncate(&text, 240)));
        }
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => Ok(v),
            Err(_) => Ok(json!({ "raw": text })),
        }
    }

    /// SLS ROA-style signed request (project endpoint).
    async fn sls(
        &self,
        host: &str,
        method: &str,
        resource: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        self.sls_inner(host, method, resource, resource, body).await
    }

    /// SLS ROA request separating the signature resource path from the full request path+query
    /// (non-subresource query params like offset/size must be in URL but NOT in signature).
    async fn sls_inner(
        &self,
        host: &str,
        method: &str,
        resource: &str,
        url_path: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let body_str = body
            .as_ref()
            .map(|b| serde_json::to_string(b).unwrap_or_default())
            .unwrap_or_default();
        let has_body = body.is_some();
        let content_type = if has_body { "application/json" } else { "" };
        // SLS requires uppercase hex MD5 in both the header and the signature.
        let md5_hex = if has_body {
            hex_upper(Md5::digest(body_str.as_bytes()).as_slice())
        } else {
            String::new()
        };
        let date = Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string();

        let mut log_headers: BTreeMap<String, String> = BTreeMap::new();
        log_headers.insert("x-log-apiversion".into(), "0.6.0".into());
        log_headers.insert("x-log-bodyrawsize".into(), body_str.len().to_string());
        log_headers.insert("x-log-signaturemethod".into(), "hmac-sha1".into());
        let canonical_headers: String = log_headers
            .iter()
            .map(|(k, v)| format!("{}:{}\n", k, v))
            .collect();
        let string_to_sign = format!(
            "{}\n{}\n{}\n{}\n{}{}",
            method, md5_hex, content_type, date, canonical_headers, resource
        );
        let signature = hmac_sha1_b64(&self.sk, &string_to_sign);

        let url = format!("https://{}{}", host, url_path);
        let req_method = if method == "POST" {
            reqwest::Method::POST
        } else {
            reqwest::Method::GET
        };
        let mut req = self
            .http
            .request(req_method, &url)
            .header("Date", &date)
            .header("x-log-apiversion", "0.6.0")
            .header("x-log-signaturemethod", "hmac-sha1")
            .header("x-log-bodyrawsize", body_str.len().to_string())
            .header("Authorization", format!("LOG {}:{}", self.ak, signature));
        if has_body {
            req = req
                .header("Content-Type", "application/json")
                .header("Content-MD5", md5_hex)
                .body(body_str);
        }

        let resp = req.send().await.map_err(|e| format!("SLS 请求失败: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!(
                "SLS HTTP {}: {}",
                status.as_u16(),
                truncate(&text, 200)
            ));
        }
        serde_json::from_str(&text).map_err(|e| format!("SLS 响应解析失败: {e}"))
    }

    /// ARMS ListAlertEvents over the given CST window.
    pub async fn arms_events(
        &self,
        region: &str,
        start: &str,
        end: &str,
    ) -> Result<(Vec<AlertItem>, u32), String> {
        // Fetch up to 3 pages so active alerts beyond the first 100 events
        // are still seen, and report the real 24h total.
        let mut events: Vec<Value> = Vec::new();
        let mut total: i64 = 0;
        for page in 1..=3 {
            let mut params = BTreeMap::new();
            params.insert("Page".into(), page.to_string());
            params.insert("Size".into(), "100".into());
            params.insert("StartTime".into(), start.to_string());
            params.insert("EndTime".into(), end.to_string());
            let value = self
                .rpc(
                    &format!("arms.{region}.aliyuncs.com"),
                    "ListAlertEvents",
                    "2019-08-08",
                    params,
                )
                .await?;
            total = value
                .pointer("/PageBean/Total")
                .and_then(|x| x.as_i64())
                .unwrap_or(total);
            let page_events = value
                .pointer("/PageBean/Events")
                .and_then(|e| e.as_array())
                .cloned()
                .unwrap_or_default();
            let page_len = page_events.len();
            events.extend(page_events);
            if page_len < 100 || events.len() as i64 >= total {
                break;
            }
        }
        let mut items = Vec::new();
        for event in events {
            let name = event
                .get("AlertName")
                .and_then(|x| x.as_str())
                .unwrap_or("(未知告警)")
                .to_string();
            let severity = match event.get("Severity").and_then(|x| x.as_str()).unwrap_or("") {
                "critical" => "P1",
                "error" => "P2",
                "warning" => "P3",
                "page" => "P4",
                _ => "info",
            }
            .to_string();
            let status = match event.get("Status").and_then(|x| x.as_str()).unwrap_or("") {
                "Active" => "active",
                "Silenced" => "silenced",
                "Resolved" => "resolved",
                other => other,
            }
            .to_string();
            let start_time = event
                .get("StartTime")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let integration = event
                .get("IntegrationName")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string());
            items.push(AlertItem {
                id: format!("arms:{name}:{start_time}:{severity}"),
                source: "arms".into(),
                severity,
                status,
                title: name,
                instance: integration,
                ts: parse_cst(&start_time),
                detail: event
                    .get("Description")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string()),
            });
        }
        let fetched = items.len() as u32;
        Ok((items, total.max(fetched as i64) as u32))
    }

    /// CMS DescribeAlertLogList, plus active-state stats derived from the
    /// latest event per (rule, instance, metric).
    pub async fn cms_alert_logs(
        &self,
        region: &str,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<(Vec<AlertItem>, SourceStats), String> {
        let mut params = BTreeMap::new();
        params.insert("PageNumber".into(), "1".into());
        params.insert("PageSize".into(), "100".into());
        params.insert("StartTime".into(), start_ms.to_string());
        params.insert("EndTime".into(), end_ms.to_string());
        let value = self
            .rpc(
                &format!("metrics.{region}.aliyuncs.com"),
                "DescribeAlertLogList",
                "2019-01-01",
                params,
            )
            .await?;

        let logs = value
            .get("AlertLogList")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        // key -> latest event for that rule/instance/metric:
        // (ts, alert_ms, severity, status, title, instance, metric)
        let mut latest: HashMap<
            String,
            (i64, i64, String, String, String, Option<String>, Option<String>),
        > = HashMap::new();
        for log in &logs {
            let rule = log
                .get("RuleName")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let rule = if rule.is_empty() {
                "(未命名规则)".to_string()
            } else {
                rule
            };
            let instance = log
                .get("InstanceId")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let metric = log
                .get("MetricName")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let level = log
                .get("Level")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let level_change = log
                .get("LevelChange")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let alert_ms = log.get("AlertTime").and_then(json_i64).unwrap_or(0);
            let ts = alert_ms / 1000;
            let resolved = level == "OK" || level_change.ends_with("->OK");
            let severity = match level.as_str() {
                "P1" => "P1",
                "P2" => "P2",
                "P3" => "P3",
                "P4" => "P4",
                _ => "info",
            }
            .to_string();
            let status = if resolved { "resolved" } else { "active" }.to_string();
            let key = format!("{rule}|{instance}|{metric}");
            let title = if instance.is_empty() {
                rule.clone()
            } else {
                format!("{rule} [{instance}]")
            };
            let instance_opt = if instance.is_empty() {
                None
            } else {
                Some(instance.clone())
            };
            let metric_opt = if metric.is_empty() {
                None
            } else {
                Some(metric.clone())
            };
            let entry = latest.entry(key).or_insert_with(|| {
                (
                    i64::MIN,
                    0,
                    String::new(),
                    String::new(),
                    String::new(),
                    None,
                    None,
                )
            });
            if ts >= entry.0 {
                *entry = (ts, alert_ms, severity, status, title, instance_opt, metric_opt);
            }
        }

        let mut items = Vec::new();
        let mut stats = SourceStats::default();
        for (key, (ts, alert_ms, severity, status, title, instance, metric)) in latest {
            if status == "active" {
                match severity.as_str() {
                    "P1" => stats.active_p1 += 1,
                    "P2" => stats.active_p2 += 1,
                    "P3" | "P4" => stats.active_p3plus += 1,
                    _ => {}
                }
            }
            items.push(AlertItem {
                id: format!("cms:{key}:{severity}:{status}:{alert_ms}"),
                source: "cms".into(),
                severity,
                status,
                title,
                instance,
                ts,
                detail: metric,
            });
        }
        stats.total_24h = logs.len() as u32;
        Ok((items, stats))
    }

    /// CMS DescribeAlertLogCount grouped by level; returns [(level, count)].
    pub async fn cms_alert_counts(
        &self,
        region: &str,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<Vec<(String, u32)>, String> {
        let mut params = BTreeMap::new();
        params.insert("GroupBy".into(), "level".into());
        params.insert("StartTime".into(), start_ms.to_string());
        params.insert("EndTime".into(), end_ms.to_string());
        let value = self
            .rpc(
                &format!("metrics.{region}.aliyuncs.com"),
                "DescribeAlertLogCount",
                "2019-01-01",
                params,
            )
            .await?;
        let rows = value
            .get("AlertLogCount")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(rows
            .iter()
            .map(|row| {
                let count = row.get("Count").and_then(|c| c.as_u64()).unwrap_or(0) as u32;
                let name = row
                    .get("Logs")
                    .and_then(|l| l.as_array())
                    .and_then(|a| a.first())
                    .and_then(|l| l.get("Value"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                (name, count)
            })
            .collect())
    }

    /// SLS ListProject: returns project names visible to this account.
    pub async fn sls_list_projects(&self, region: &str) -> Result<Vec<String>, String> {
        let value = self
            .sls(&format!("{region}.log.aliyuncs.com"), "GET", "/", None)
            .await?;
        Ok(value
            .get("projects")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        p.get("projectName")
                            .and_then(|n| n.as_str())
                            .map(|s| s.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// SLS GetLogs against the alert-center logstore.
    pub async fn sls_get_logs(
        &self,
        project: &str,
        region: &str,
        from: i64,
        to: i64,
        query: &str,
        line: u32,
    ) -> Result<Vec<serde_json::Map<String, Value>>, String> {
        let host = format!("{project}.{region}.log.aliyuncs.com");
        let body = serde_json::json!({
            "from": from,
            "to": to,
            "query": query,
            "line": line,
            "offset": 0,
            "reverse": true
        });
        let value = self
            .sls(
                &host,
                "POST",
                "/logstores/internal-alert-center-log/logs",
                Some(body),
            )
            .await?;
        Ok(value
            .get("data")
            .and_then(|d| d.as_array())
            .map(|arr| arr.iter().filter_map(|r| r.as_object().cloned()).collect())
            .unwrap_or_default())
    }
    /// SLS GetLogs against an arbitrary business logstore (used by Agent logs_around).
    pub async fn sls_logs(
        &self,
        project: &str,
        logstore: &str,
        region: &str,
        from: i64,
        to: i64,
        query: &str,
        line: u32,
        offset: u32,
    ) -> Result<Value, String> {
        let host = format!("{project}.{region}.log.aliyuncs.com");
        let body = serde_json::json!({
            "from": from,
            "to": to,
            "query": query,
            "line": line,
            "offset": offset,
            "reverse": true
        });
        self.sls(
            &host,
            "POST",
            &format!("/logstores/{logstore}/logs"),
            Some(body),
        )
        .await
    }

    /// Generic SLS ROA call with explicit resource (resource path may include query for signing).
    pub async fn sls_resource(&self, host: &str, method: &str, resource: &str) -> Result<Value, String> {
        self.sls(host, method, resource, None).await
    }

    /// Get an ARMS Prometheus API token (used as a Bearer token).
    pub async fn prom_token(&self, region: &str) -> Result<String, String> {
        let mut params = BTreeMap::new();
        params.insert("RegionId".into(), region.to_string());
        let value = self
            .rpc(
                &format!("arms.{region}.aliyuncs.com"),
                "GetPrometheusApiToken",
                "2019-08-08",
                params,
            )
            .await?;
        value
            .get("Token")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| "GetPrometheusApiToken 未返回 Token".to_string())
    }

    /// Query the ARMS Prometheus HTTP API for a cloud-product instance.
    pub async fn prom_query(
        &self,
        region: &str,
        instance_id: &str,
        uid: &str,
        product: &str,
        token: &str,
        query: &str,
    ) -> Result<Value, String> {
        let url = format!(
            "http://{region}.arms.aliyuncs.com:9090/api/v1/prometheus/{instance_id}/{uid}/{product}/{region}/api/v1/query"
        );
        let resp = self
            .http
            .get(&url)
            .query(&[("query", query)])
            .header("Authorization", format!("Bearer {token}"))
            .send()
            .await
            .map_err(|e| format!("请求 Prometheus 失败: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!(
                "Prometheus HTTP {status}: {}",
                &text[..text.len().min(200)]
            ));
        }
        let value: Value =
            serde_json::from_str(&text).map_err(|e| format!("解析 Prometheus 响应失败: {e}"))?;
        if value.get("status").and_then(|x| x.as_str()) != Some("success") {
            return Err(format!(
                "Prometheus 查询失败: {}",
                value
                    .get("error")
                    .and_then(|x| x.as_str())
                    .unwrap_or("unknown")
            ));
        }
        Ok(value)
    }
}

/// Scalar value from a Prometheus vector response (first result).
pub fn prom_scalar(value: &Value) -> Option<f64> {
    value
        .pointer("/data/result/0/value/1")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse::<f64>().ok())
}

/// Queue rows from a Prometheus vector response, deduped by (queue, vhost).
pub fn prom_queues(value: &Value) -> Vec<MqQueue> {
    let mut out: Vec<MqQueue> = Vec::new();
    if let Some(rows) = value.pointer("/data/result").and_then(|x| x.as_array()) {
        for row in rows {
            let metric = match row.get("metric") {
                Some(m) => m,
                None => continue,
            };
            let val = match row
                .pointer("/value/1")
                .and_then(|x| x.as_str())
                .and_then(|s| s.parse::<f64>().ok())
            {
                Some(v) => v,
                None => continue,
            };
            let queue = metric
                .get("queueName")
                .and_then(|x| x.as_str())
                .unwrap_or("(未知队列)")
                .to_string();
            let vhost = metric
                .get("vHost")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if let Some(existing) = out
                .iter_mut()
                .find(|q| q.queue == queue && q.vhost == vhost)
            {
                existing.value += val;
            } else {
                out.push(MqQueue {
                    queue,
                    vhost,
                    value: val,
                });
            }
        }
    }
    out.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Pick the alert-center project for `region`, preferring `sls-alert-*-{region}`.
pub fn pick_alert_project(names: &[String], region: &str) -> Option<String> {
    let suffix = format!("-{region}");
    names
        .iter()
        .filter(|n| n.starts_with("sls-alert-"))
        .max_by_key(|n| if n.ends_with(&suffix) { 1 } else { 0 })
        .cloned()
}

/// Parse an SLS GetLogs result row into an AlertItem (firing alert).
pub fn sls_row_to_item(
    row: &serde_json::Map<String, Value>,
    now_secs: i64,
) -> Option<AlertItem> {
    let name = row_str(row, "name").unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    let sev_num = row_str(row, "sev")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let fire_t = row_str(row, "fire_t")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let src_region = row_str(row, "region").unwrap_or_default();
    let instances = row_str(row, "instances").unwrap_or_else(|| "1".to_string());
    Some(AlertItem {
        id: format!("sls:{name}:{src_region}:{sev_num}"),
        source: "sls".into(),
        severity: sls_severity(sev_num).to_string(),
        status: "firing".into(),
        title: name,
        instance: if src_region.is_empty() {
            None
        } else {
            Some(src_region)
        },
        ts: if fire_t > 0 { fire_t } else { now_secs },
        detail: Some(format!("实例 {instances} 个")),
    })
}

/// Parse an SLS error-rule row into an info-severity AlertItem.
pub fn sls_error_row_to_item(
    row: &serde_json::Map<String, Value>,
    now_secs: i64,
) -> Option<AlertItem> {
    let name = row_str(row, "name").unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    let count = row_str(row, "c").unwrap_or_else(|| "1".to_string());
    Some(AlertItem {
        id: format!("sls-err:{name}:{count}"),
        source: "sls".into(),
        severity: "info".into(),
        status: "error".into(),
        title: format!("规则执行报错: {name}"),
        instance: None,
        ts: now_secs,
        detail: Some(format!("{count} 次")),
    })
}
