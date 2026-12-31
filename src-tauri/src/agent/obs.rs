//! Agent tool metadata mapping, local canonical linkage, and live tool-call observability.
//!
//! Pure-logic core is independent of Tauri where possible (record store uses std Mutex).

use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_RECENT: usize = 300;
const PREVIEW_CHARS: usize = 320;

#[derive(Clone, Debug)]
pub struct UpstreamApi {
    pub product: &'static str,
    pub version: &'static str,
    pub action: &'static str,
    pub note: &'static str,
}

#[derive(Clone, Debug)]
pub struct ToolMetaInfo {
    pub category: &'static str,
    /// readonly_cloud | readonly_local | local_write | controlled_write | meta_query
    pub access: &'static str,
    pub access_label: &'static str,
    pub try_allowed: bool,
    pub example_args: &'static str,
    pub upstream: Vec<UpstreamApi>,
    pub impl_note: &'static str,
}

fn up(product: &'static str, version: &'static str, action: &'static str, note: &'static str) -> UpstreamApi {
    UpstreamApi { product, version, action, note }
}

/// Static catalog of how each of the 17 registered Agent tools maps to Alibaba Cloud APIs.
pub fn tool_meta_catalog() -> Vec<(&'static str, ToolMetaInfo)> {
    vec![
        ("search_alerts", ToolMetaInfo {
            category: "告警搜索",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"source":"all","start":"-1h","limit":10}"#,
            upstream: vec![
                up("arms", "2019-08-08", "ListAlertEvents", "ARMS 告警事件列表"),
                up("cms", "2019-01-01", "DescribeAlertLogList", "CMS 报警历史"),
                up("sls", "2020-12-30", "ListAlerts", "SLS 告警中心规则/告警"),
            ],
            impl_note: "按 source 并发调用 ARMS / CMS / SLS 告警查询并去重（SLS 默认排除 inactive）。",
        }),
        ("alert_detail", ToolMetaInfo {
            category: "告警分析",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"alert_id":""}"#,
            upstream: vec![
                up("arms", "2019-08-08", "ListAlertEvents", "ARMS 告警详情字段"),
                up("cms", "2019-01-01", "DescribeAlertLogList", "CMS 告警详情与维度"),
            ],
            impl_note: "按告警 ID / 名称反查详情与 raw 字段（供其他工具关联维度）。",
        }),
        ("alert_history", ToolMetaInfo {
            category: "告警分析",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"alert_id":"","days":7}"#,
            upstream: vec![
                up("arms", "2019-08-08", "ListAlertEvents", "拉取多天历史触发事件"),
                up("cms", "2019-01-01", "DescribeAlertLogList", "CMS 历史触发事件"),
            ],
            impl_note: "多次调用告警搜索接口拉取历史窗口后统计次数、MTTR 与状态分布。",
        }),
        ("related_alerts", ToolMetaInfo {
            category: "告警分析",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"alert_id":"","minutes":30}"#,
            upstream: vec![
                up("arms", "2019-08-08", "ListAlertEvents", "邻窗告警"),
                up("cms", "2019-01-01", "DescribeAlertLogList", "邻窗报警"),
            ],
            impl_note: "取告警详情 → 拉取前后窗口告警 → 本地相关性打分。",
        }),
        ("alert_rule", ToolMetaInfo {
            category: "告警规则",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"source":"cms","name":""}"#,
            upstream: vec![
                up("arms", "2019-08-08", "GetAlertRules", "ARMS 规则配置查询"),
                up("cms", "2019-01-01", "DescribeMetricRuleList", "CMS 报警规则查询"),
                up("sls", "2020-12-30", "ListAlerts", "SLS 告警中心规则"),
            ],
            impl_note: "按 source 分别调用 ARMS GetAlertRules / CMS DescribeMetricRuleList / SLS GET /alerts。",
        }),
        ("metrics_around", ToolMetaInfo {
            category: "指标与监控",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"minutes":30,"period":60}"#,
            upstream: vec![
                up("cms", "2019-01-01", "DescribeMetricList", "CMS 时序指标数据"),
                up("arms", "2019-08-08", "GetPrometheusApiToken", "ARMS Prometheus 查询令牌（用于 PromQL）"),
            ],
            impl_note: "CMS 走 DescribeMetricList；传 prom_query 时先取 Prometheus Token 再走 PromQL HTTP 查询。",
        }),
        ("traces_around", ToolMetaInfo {
            category: "调用链分析",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"service":"menu-backend","minutes":30,"limit":10}"#,
            upstream: vec![up("arms", "2019-08-08", "SearchTraces", "ARMS 调用链检索")],
            impl_note: "直接调用 ARMS SearchTraces（region 默认取配置地域）。",
        }),
        ("logs_around", ToolMetaInfo {
            category: "SLS 日志",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"project":"","logstore":"","query":"*","limit":10}"#,
            upstream: vec![up("sls", "2020-12-30", "GetLogs", "SLS 日志查询（数据面私有签名）")],
            impl_note: "SLS GetLogs 使用日志服务专属签名（非 POP V1 RPC），在 canonical 中标注为 ROA/REST。",
        }),
        ("mq_metrics", ToolMetaInfo {
            category: "MQ 专项",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"minutes":30}"#,
            upstream: vec![up("cms", "2019-01-01", "DescribeMetricList", "CMS acs_amqp 队列积压指标")],
            impl_note: "调用 CMS DescribeMetricList（命名空间 acs_amqp）聚合队列积压。",
        }),
        ("mq_consumers", ToolMetaInfo {
            category: "MQ 专项",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"region":"cn-shanghai"}"#,
            upstream: vec![
                up("amqp-open", "2019-12-12", "ListInstances", "AMQP 实例列表"),
                up("amqp-open", "2019-12-12", "ListQueues", "队列列表"),
                up("amqp-open", "2019-12-12", "ListQueueConsumers", "队列消费者列表"),
            ],
            impl_note: "串行调用 AMQP 三个只读接口组装实例-队列-消费者拓扑。",
        }),
        ("search_api_meta", ToolMetaInfo {
            category: "元数据通用",
            access: "meta_query",
            access_label: "本地元数据检索",
            try_allowed: true,
            example_args: r#"{"query":"ECI 实例","limit":5}"#,
            upstream: Vec::new(),
            impl_note: "不请求云接口，纯本地检索内嵌元数据包（或本地 canonical 目录）。",
        }),
        ("get_api_schema", ToolMetaInfo {
            category: "元数据通用",
            access: "meta_query",
            access_label: "本地元数据检索",
            try_allowed: true,
            example_args: r#"{"product":"eci","action":"DescribeContainerGroups"}"#,
            upstream: Vec::new(),
            impl_note: "不请求云接口，从元数据读取指定接口参数约束。",
        }),
        ("call_aliyun_api", ToolMetaInfo {
            category: "元数据通用",
            access: "readonly_cloud",
            access_label: "只读云查询",
            try_allowed: true,
            example_args: r#"{"product":"eci","action":"DescribeContainerGroups","params":{"Limit":5}}"#,
            upstream: Vec::new(), // dynamic: resolved from params.product/action at runtime
            impl_note: "元数据驱动的通用执行器：按 product/action 动态调用任意已收录只读 RPC 接口（712 内置 + 本地扩展）。",
        }),
        ("list_runbooks", ToolMetaInfo {
            category: "Runbook 运维",
            access: "meta_query",
            access_label: "本地信息读取",
            try_allowed: true,
            example_args: r#"{}"#,
            upstream: Vec::new(),
            impl_note: "读取固定 Runbook 目录及当前自动授权状态（不修改资源）。",
        }),
        ("execute_runbook", ToolMetaInfo {
            category: "Runbook 运维",
            access: "controlled_write",
            access_label: "受控运维写操作",
            try_allowed: false,
            example_args: r#"{"runbook_id":"k8s.scale_deployment","params":{"namespace":"default","deployment":"menu-backend","target_replicas":8}}"#,
            upstream: vec![up("cs", "2015-12-15", "DescribeClusterUserKubeconfig", "拉取临时 kubeconfig 后走 K8s API 操作 Deployment")],
            impl_note: "写操作只允许走固定 Runbook；受授权白名单与代码护栏约束，观测页不提供绕过确认的试运行。",
        }),
        ("memory_search", ToolMetaInfo {
            category: "本地记忆",
            access: "readonly_local",
            access_label: "本机笔记只读",
            try_allowed: true,
            example_args: r#"{"query":"MQ 积压","limit":5}"#,
            upstream: Vec::new(),
            impl_note: "检索 App 私有目录 memory/ 下的 Markdown 复盘笔记。",
        }),
        ("memory_add", ToolMetaInfo {
            category: "本地记忆",
            access: "local_write",
            access_label: "本机文件写入",
            try_allowed: false,
            example_args: r#"{"title":"示例复盘标题","root_cause":"示例原因"}"#,
            upstream: Vec::new(),
            impl_note: "写入本机 memory/incidents/ Markdown 笔记（不调用云接口；不在观测页直接写文件试跑）。",
        }),
    ]
}

pub fn get_tool_meta(name: &str) -> Option<ToolMetaInfo> {
    tool_meta_catalog().into_iter().find(|(n, _)| *n == name).map(|(_, m)| m)
}

/// Map underlying upstream interface -> linked Agent tools (reverse index).
pub fn upstream_reverse_index() -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for (tool_name, meta) in tool_meta_catalog() {
        for u in &meta.upstream {
            let key = format!("{}/{}/{}", u.product, u.version, u.action);
            map.entry(key).or_default().push(tool_name.to_string());
        }
    }
    map
}

// ── Local canonical metadata lookup for upstream interfaces ─────────────────

fn local_canonical_root() -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("MI_OPENAPI_META_DIR") {
        let p = PathBuf::from(env_dir.trim());
        if p.join("canonical").is_dir() { return Some(p.join("canonical")); }
        if p.is_dir() { return Some(p); }
    }
    let def = PathBuf::from(r"E:\git\aliyun-openapi-meta\canonical");
    if def.is_dir() { return Some(def); }
    None
}

fn load_canonical_api_json(root: &Path, product: &str, version: &str, action: &str) -> Option<Value> {
    let f = root.join(product).join(version).join(format!("{action}.json"));
    if f.is_file() {
        if let Ok(txt) = std::fs::read_to_string(f) {
            if let Ok(v) = serde_json::from_str(&txt) {
                return Some(v);
            }
        }
    }
    None
}

pub fn describe_upstream(u: &UpstreamApi, builtin_pack: &Value) -> Value {
    // 1) Prefer local canonical for full fidelity (works for ROA/SLS/Prometheus token too)
    let mut desc = u.note.to_string();
    let mut style = if u.action == "GetLogs" || u.product == "sls" { "ROA/Log" } else { "RPC" }.to_string();
    let mut method = "POST".to_string();
    let mut param_count = 0usize;
    let mut source = "code_mapping";

    if let Some(root) = local_canonical_root() {
        if let Some(m) = load_canonical_api_json(&root, u.product, u.version, u.action) {
            desc = m.get("description_zh").and_then(|x| x.as_str()).unwrap_or(&desc).chars().take(90).collect();
            style = m.get("operation").and_then(|o| o.get("api_style")).and_then(|x| x.as_str()).unwrap_or(&style).to_string();
            method = m.get("method").and_then(|x| x.as_str()).unwrap_or(&method).to_string();
            param_count = m.get("parameters").and_then(|p| p.as_array()).map(|a| a.len()).unwrap_or(0);
            source = "local_canonical";
        }
    }

    // Fallback to builtin pack description
    if source == "code_mapping" {
        if let Some(apis) = builtin_pack.get("products").and_then(|p| p.get(u.product)).and_then(|p| p.get("apis")) {
            if let Some(entry) = apis.get(u.action) {
                desc = entry.get("desc").and_then(|x| x.as_str()).unwrap_or(&desc).to_string();
                method = entry.get("method").and_then(|x| x.as_str()).unwrap_or(&method).to_string();
                param_count = entry.get("params").and_then(|p| p.as_array()).map(|a| a.len()).unwrap_or(0);
                source = "builtin_pack";
            }
        }
    }

    json!({
        "product": u.product,
        "version": u.version,
        "action": u.action,
        "style": style,
        "method": method,
        "param_count": param_count,
        "description_zh": desc,
        "meta_source": source,
    })
}

pub fn builtin_pack_info() -> (usize, usize) {
    static PACK: OnceLock<Value> = OnceLock::new();
    let p = PACK.get_or_init(|| {
        serde_json::from_str(include_str!("../../assets/openapi_meta_pack.json")).unwrap_or(Value::Null)
    });
    if let Some(prods) = p.get("products").and_then(|x| x.as_object()) {
        let apis: usize = prods.values().map(|v| v.get("apis").and_then(|a| a.as_object()).map(|o| o.len()).unwrap_or(0)).sum();
        (prods.len(), apis)
    } else {
        (0, 0)
    }
}

pub fn get_builtin_pack_value() -> &'static Value {
    static PACK: OnceLock<Value> = OnceLock::new();
    PACK.get_or_init(|| serde_json::from_str(include_str!("../../assets/openapi_meta_pack.json")).unwrap_or(Value::Null))
}

pub fn local_canonical_stats() -> (Option<String>, usize, usize) {
    if let Some(root) = local_canonical_root() {
        let mut prod_count = 0usize;
        let mut version_count = 0usize;
        if let Ok(pds) = std::fs::read_dir(&root) {
            for pd in pds.flatten() {
                if !pd.path().is_dir() { continue; }
                prod_count += 1;
                if let Ok(vds) = std::fs::read_dir(pd.path()) {
                    for vd in vds.flatten() {
                        if vd.path().join("version.json").is_file() {
                            version_count += 1;
                        }
                    }
                }
            }
        }
        (Some(root.to_string_lossy().to_string()), prod_count, version_count)
    } else {
        (None, 0, 0)
    }
}

/// Load official metadata detail for any interface (local canonical first, then builtin pack, then run_schema shape).
pub fn lookup_upstream_detail(product: &str, version: &str, action: &str) -> Result<Value, String> {
    if let Some(root) = local_canonical_root() {
        if let Some(m) = load_canonical_api_json(&root, product, version, action) {
            let params: Vec<Value> = m.get("parameters").and_then(|p| p.as_array()).map(|arr| {
                arr.iter().take(80).map(|p| json!({
                    "name": p.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                    "raw_name": p.get("raw_name").and_then(|x| x.as_str()).unwrap_or(""),
                    "type": p.get("type").and_then(|x| x.as_str()).unwrap_or("string"),
                    "required": p.get("required").and_then(|x| x.as_bool()).unwrap_or(false),
                    "location": p.get("location").and_then(|x| x.as_str()).unwrap_or("query"),
                    "help": p.get("help_zh").and_then(|x| x.as_str()).unwrap_or("").replace("\n", " ").chars().take(180).collect::<String>(),
                })).collect()
            }).unwrap_or_default();
            return Ok(json!({
                "product": product,
                "version": version,
                "action": m.get("name").and_then(|x| x.as_str()).unwrap_or(action),
                "description_zh": m.get("description_zh").and_then(|x| x.as_str()).unwrap_or(""),
                "api_style": m.get("operation").and_then(|o| o.get("api_style")).and_then(|x| x.as_str()).unwrap_or("RPC"),
                "http_method": m.get("method").and_then(|x| x.as_str()).unwrap_or(""),
                "param_count_total": m.get("parameters").and_then(|p| p.as_array()).map(|a| a.len()).unwrap_or(0),
                "parameters": params,
                "meta_source": "local_canonical",
            }));
        }
    }
    // Fallback: use builtin pack / run_schema
    let pack = get_builtin_pack_value();
    if let Some(entry) = pack.get("products").and_then(|p| p.get(product)).and_then(|v| v.get("apis")).and_then(|a| a.get(action)) {
        let ver = pack["products"][product]["version"].as_str().unwrap_or(version);
        let params: Vec<Value> = entry.get("params").and_then(|p| p.as_array()).map(|arr| arr.iter().map(|p| json!({
            "name": p.get("name").and_then(|x| x.as_str()).unwrap_or(""),
            "raw_name": p.get("raw_name").and_then(|x| x.as_str()).unwrap_or(""),
            "type": p.get("type").and_then(|x| x.as_str()).unwrap_or("string"),
            "required": p.get("required").and_then(|x| x.as_bool()).unwrap_or(false),
            "location": "query",
            "help": p.get("help").and_then(|x| x.as_str()).unwrap_or(""),
        })).collect()).unwrap_or_default();
        return Ok(json!({
            "product": product,
            "version": ver,
            "action": action,
            "description_zh": entry.get("desc").and_then(|x| x.as_str()).unwrap_or(""),
            "api_style": "RPC",
            "http_method": entry.get("method").and_then(|x| x.as_str()).unwrap_or("POST"),
            "param_count_total": params.len(),
            "parameters": params,
            "meta_source": "builtin_pack",
        }));
    }
    Err(format!("未找到 {product}/{version}/{action} 的元数据文件"))
}

// ── Tool execution observability store (in-memory ring buffer + aggregates) ─

#[derive(Clone)]
pub struct ToolStat {
    pub calls: u64,
    pub success: u64,
    pub error: u64,
    pub duration_sum_ms: u64,
    pub last_ts: i64,
    pub last_error: String,
}

pub struct ObsStore {
    pub records: Vec<Value>,
    pub stats: HashMap<String, ToolStat>,
    pub started_at: i64,
}

fn store() -> &'static Mutex<ObsStore> {
    static STORE: OnceLock<Mutex<ObsStore>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(ObsStore {
        records: Vec::new(),
        stats: HashMap::new(),
        started_at: chrono::Utc::now().timestamp(),
    }))
}

fn lock_store() -> std::sync::MutexGuard<'static, ObsStore> {
    store().lock().unwrap_or_else(|e| e.into_inner())
}

const SENSITIVE_KEYS: &[&str] = &["secret", "password", "token", "accesskey", "api_key", "apikey", "sk"];

fn redact_json(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, val) in map {
                let kl = k.to_ascii_lowercase();
                if SENSITIVE_KEYS.iter().any(|sk| kl.contains(sk)) {
                    out.insert(k.clone(), Value::String("******".into()));
                } else {
                    out.insert(k.clone(), redact_json(val));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(redact_json).collect()),
        Value::String(s) => {
            // If it looks like JSON string containing secrets, still cap length
            Value::String(s.chars().take(500).collect())
        }
        other => other.clone(),
    }
}

pub fn redacted_preview(v: &Value, max_chars: usize) -> String {
    let s = serde_json::to_string(&redact_json(v)).unwrap_or_default();
    if s.chars().count() <= max_chars {
        s
    } else {
        format!("{}…", s.chars().take(max_chars.saturating_sub(1)).collect::<String>())
    }
}

pub fn record_call_core(tool_name: &str, ok: bool, duration_ms: u64, args: &Value, output: &str) -> Value {

    let now = chrono::Utc::now().timestamp();
    let args_preview = redacted_preview(args, PREVIEW_CHARS);
    let out_preview = {
        let parsed = serde_json::from_str::<Value>(output);
        match parsed {
            Ok(v) => redacted_preview(&v, PREVIEW_CHARS),
            Err(_) => {
                let clean = output.replace('\n', " ");
                clean.chars().take(PREVIEW_CHARS).collect()
            }
        }
    };

    let id = format!("obs-{}-{}", now, uuid::Uuid::new_v4().simple());
    let rec = json!({
        "id": id,
        "ts": now,
        "tool": tool_name,
        "ok": ok,
        "status": if ok { "success" } else { "error" },
        "duration_ms": duration_ms,
        "args_preview": args_preview,
        "output_preview": out_preview,
    });

    {
        let mut st = lock_store();
        st.records.insert(0, rec.clone());
        if st.records.len() > MAX_RECENT {
            st.records.truncate(MAX_RECENT);
        }
        let entry = st.stats.entry(tool_name.to_string()).or_insert(ToolStat {
            calls: 0, success: 0, error: 0, duration_sum_ms: 0, last_ts: 0, last_error: String::new(),
        });
        entry.calls += 1;
        if ok { entry.success += 1; } else {
            entry.error += 1;
            entry.last_error = out_preview.clone();
        }
        entry.duration_sum_ms += duration_ms;
        entry.last_ts = now;
    }

    rec
}

pub fn snapshot() -> Value {
    let st = lock_store();
    let mut total_calls = 0u64;
    let mut total_success = 0u64;
    let mut total_dur = 0u64;
    let mut per_tool = Map::new();
    for (name, s) in &st.stats {
        total_calls += s.calls;
        total_success += s.success;
        total_dur += s.duration_sum_ms;
        let avg_ms = if s.calls > 0 { s.duration_sum_ms / s.calls } else { 0 };
        per_tool.insert(name.clone(), json!({
            "calls": s.calls,
            "success": s.success,
            "error": s.error,
            "avg_ms": avg_ms,
            "last_ts": s.last_ts,
            "last_error": s.last_error,
        }));
    }
    let success_rate = if total_calls > 0 { (total_success as f64 * 1000.0 / total_calls as f64).round() / 10.0 } else { 100.0 };
    let avg_ms = if total_calls > 0 { total_dur / total_calls } else { 0 };
    json!({
        "total_calls": total_calls,
        "total_success": total_success,
        "total_error": total_calls - total_success,
        "success_rate": success_rate,
        "avg_ms": avg_ms,
        "per_tool": per_tool,
        "recent": st.records.iter().take(150).cloned().collect::<Vec<_>>(),
        "started_at": st.started_at,
    })
}

pub fn clear_obs() {
    let mut st = lock_store();
    st.records.clear();
    st.stats.clear();
    st.started_at = chrono::Utc::now().timestamp();
}

// ── Enhanced metadata search over local canonical (version.json descriptions) + builtin pack ─

fn compact(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect()
}

pub fn enhanced_meta_search(query: &str, product: Option<&str>, limit: usize) -> Value {
    let mut results: Vec<(i64, Value)> = Vec::new();
    let q_compact = compact(query);
    let terms: Vec<String> = query.to_lowercase().split_whitespace().map(|s| s.to_string()).collect();

    let match_terms = |desc: &str, action: &str, prod: &str| -> i64 {
        if terms.is_empty() {
            return if q_compact.is_empty() { 1 } else { 0 };
        }
        let dc = compact(desc);
        let al = action.to_lowercase();
        let pl = prod.to_lowercase();
        let mut score = 0i64;
        let mut hit_all = true;
        for t in &terms {
            let tc = compact(t);
            if al.contains(&tc) { score += 12; }
            else if dc.contains(&tc) { score += 7; }
            else if pl.contains(&tc) { score += 2; }
            else { hit_all = false; }
        }
        if !hit_all {
            // Allow partial hits but penalize heavily so full matches rank first
            score = score / 2;
        }
        if !q_compact.is_empty() && (dc.contains(&q_compact) || al.contains(&q_compact)) {
            score += 30;
        }
        score
    };

    let local_root = local_canonical_root();
    let prod_filter = product.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

    // 1) Local canonical scan of version.json for requested products (or search across product dir names)
    if let Some(root) = &local_root {
        let target_dirs: Vec<PathBuf> = if let Some(pf) = &prod_filter {
            vec![root.join(pf), root.join(pf.to_lowercase())]
        } else {
            std::fs::read_dir(root).map(|it| it.filter_map(|e| e.ok().map(|x| x.path())).filter(|p| p.is_dir()).collect()).unwrap_or_default()
        };
        for pdir in target_dirs {
            if !pdir.is_dir() { continue; }
            let pname = pdir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let mut vdirs: Vec<PathBuf> = std::fs::read_dir(&pdir).map(|it| it.filter_map(|e| e.ok().map(|x| x.path())).filter(|p| p.join("version.json").is_file()).collect()).unwrap_or_default();
            vdirs.sort();
            // For broad cross-product searches limit to preferred/default version to keep it fast and relevant
            let chosen_vdirs: Vec<PathBuf> = if prod_filter.is_some() { vdirs } else {
                // Choose the version with highest apis count or last version
                if vdirs.is_empty() { vec![] } else { vec![vdirs.last().unwrap().clone()] }
            };
            for vd in chosen_vdirs {
                let ver = vd.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                if let Ok(txt) = std::fs::read_to_string(vd.join("version.json")) {
                    if let Ok(vj) = serde_json::from_str::<Value>(&txt) {
                        let style = vj.get("style").and_then(|s| s.as_str()).unwrap_or("rpc").to_string();
                        if let Some(apis) = vj.get("apis").and_then(|a| a.as_object()) {
                            for (action, info) in apis {
                                if !super::openapi::is_read_only_action(action) { continue; }
                                let desc = info.get("description_zh").and_then(|s| s.as_str()).unwrap_or("");
                                let sc = match_terms(desc, action, &pname);
                                if sc > 0 || (terms.is_empty() && prod_filter.is_some()) {
                                    results.push((sc, json!({
                                        "product": pname,
                                        "version": ver,
                                        "action": action,
                                        "description_zh": desc.chars().take(100).collect::<String>(),
                                        "api_style": style,
                                        "meta_source": "local_canonical",
                                        "deprecated": info.get("deprecated").and_then(|b| b.as_bool()).unwrap_or(false),
                                        "score": sc,
                                    })));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2) Also search builtin pack (ensures coverage even if local canonical missing, plus builtin-only items)
    if let Some(products) = get_builtin_pack_value().get("products").and_then(|p| p.as_object()) {
        for (pname, prod_val) in products {
            if let Some(pf) = &prod_filter {
                if pf.to_lowercase() != pname.to_lowercase() { continue; }
            }
            let ver = prod_val.get("version").and_then(|s| s.as_str()).unwrap_or("");
            if let Some(apis) = prod_val.get("apis").and_then(|a| a.as_object()) {
                for (action, entry) in apis {
                    let desc = entry.get("desc").and_then(|s| s.as_str()).unwrap_or("");
                    let sc = match_terms(desc, action, pname);
                    if sc > 0 || (terms.is_empty() && prod_filter.is_some()) {
                        results.push((sc, json!({
                            "product": pname,
                            "version": ver,
                            "action": action,
                            "description_zh": desc,
                            "api_style": "RPC",
                            "meta_source": "builtin_pack",
                            "deprecated": false,
                            "score": sc,
                        })));
                    }
                }
            }
        }
    }

    // Deduplicate by product/action, prefer local_canonical if both present, sort by score desc
    let mut dedup: HashMap<String, (i64, Value)> = HashMap::new();
    for (sc, item) in results {
        let key = format!("{}/{}", item["product"].as_str().unwrap_or(""), item["action"].as_str().unwrap_or(""));
        match dedup.get(&key) {
            Some((old_sc, _)) if *old_sc >= sc => {}
            _ => { dedup.insert(key, (sc, item)); }
        }
    }
    let mut list: Vec<(i64, Value)> = dedup.into_values().collect();
    list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| {
        let al = a.1["action"].as_str().unwrap_or("").len();
        let bl = b.1["action"].as_str().unwrap_or("").len();
        al.cmp(&bl)
    }));
    let total = list.len();
    let items: Vec<Value> = list.into_iter().take(limit.clamp(1, 60)).map(|(_, v)| v).collect();
    json!({ "count": items.len(), "total": total, "items": items })
}

// Keep signature simple for callers expecting (root, query)
pub fn is_tool_allowed_for_try_run(tool_name: &str) -> bool {
    get_tool_meta(tool_name).map(|m| m.try_allowed).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_all_17_tools_and_permissions() {
        let cat = tool_meta_catalog();
        assert_eq!(cat.len(), 17);
        assert!(cat.iter().any(|(n, _)| *n == "search_alerts"));
        assert!(cat.iter().any(|(n, _)| *n == "call_aliyun_api"));
        assert!(!is_tool_allowed_for_try_run("execute_runbook"));
        assert!(!is_tool_allowed_for_try_run("memory_add"));
        assert!(is_tool_allowed_for_try_run("search_alerts"));
        assert!(is_tool_allowed_for_try_run("call_aliyun_api"));
    }

    #[test]
    fn redaction_masks_secrets() {
        let v = json!({"AccessKeySecret": "abc123", "password": "pw", "nested": {"Token": "tok"}, "normal": "ok"});
        let p = redacted_preview(&v, 500);
        assert!(!p.contains("abc123") && !p.contains("tok") && !p.contains("\"pw\""));
        assert!(p.contains("******") && p.contains("ok"));
    }

    #[test]
    fn record_and_snapshot_stats_work() {
        clear_obs();
        record_call_core("search_api_meta", true, 10, &json!({"query":"eci"}), "{\"ok\":1}");
        record_call_core("search_api_meta", false, 30, &json!({}), "{\"error\":\"bad\"}");
        let snap = snapshot();
        assert_eq!(snap["total_calls"], 2);
        assert_eq!(snap["total_error"], 1);
        assert_eq!(snap["per_tool"]["search_api_meta"]["avg_ms"], 20);
        assert_eq!(snap["recent"].as_array().unwrap().len(), 2);
        clear_obs();
    }

    #[test]
    fn enhanced_search_recalls_canonical_or_builtin() {
        let r = enhanced_meta_search("ECI 实例", Some("eci"), 5);
        assert!(r["total"].as_u64().unwrap_or(0) > 0);
        let r2 = enhanced_meta_search("DescribeMetricList", Some("cms"), 5);
        assert!(r2["total"].as_u64().unwrap_or(0) > 0);
    }

    #[test]
    fn upstream_metadata_resolves_from_canonical_or_pack() {
        let pack = get_builtin_pack_value();
        let u = up("arms", "2019-08-08", "ListAlertEvents", "ARMS 告警事件");
        let info = describe_upstream(&u, pack);
        assert!(info["description_zh"].as_str().unwrap().len() > 4);
        let d = lookup_upstream_detail("cms", "2019-01-01", "DescribeMetricList");
        assert!(d.is_ok());
        assert_eq!(d.unwrap()["action"], "DescribeMetricList");
    }
}