use super::search::{
    alert_detail_internal, alert_key_of, parse_time_sec, search_alerts_internal, strip_raw,
};
use crate::aliyun::AliyunClient;
use crate::config::AppConfig;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

const MAX_TOOL_CHARS: usize = 32_000;

fn s<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str()).filter(|x| !x.is_empty())
}

fn i64_or(args: &Value, key: &str, default: i64) -> i64 {
    match args.get(key) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(default),
        Some(Value::String(t)) => t.parse::<i64>().unwrap_or(default),
        _ => default,
    }
}

fn truncate_tool(text: String) -> String {
    if text.chars().count() <= MAX_TOOL_CHARS {
        return text;
    }
    let t: String = text.chars().take(MAX_TOOL_CHARS - 40).collect();
    format!("{t}\n...[结果超过 {MAX_TOOL_CHARS} 字符已截断，请用更精确条件或 fields/limit 缩小范围]")
}

fn tool(name: &str, desc: &str, props: Value, required: &[&str]) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": desc,
            "parameters": {"type": "object", "properties": props, "required": required}
        }
    })
}

pub fn tool_definitions() -> Value {
    let mut defs = vec![
        tool(
            "search_alerts",
            "跨 ARMS/CMS/SLS 搜索告警事件（默认排除 SLS inactive 评估）。返回去重后的告警列表（含 id/source/severity/status/title/instance/ts/detail）。",
            json!({
                "source": {"type": "string", "description": "all | arms | cms | sls，默认 all"},
                "start": {"type": "string", "description": "起始时间：-30m/-1h/-24h/-7d 或 'YYYY-MM-DD HH:mm:ss'，默认 -24h"},
                "end": {"type": "string", "description": "结束时间，默认 now"},
                "name": {"type": "string", "description": "告警/规则名称包含关键词"},
                "instance": {"type": "string", "description": "实例或项目名包含关键词"},
                "severity": {"type": "string", "description": "P1 | P2 | P3 | P4 | P3+ | info"},
                "status": {"type": "string", "description": "active | firing | resolved | silenced | error"},
                "limit": {"type": "integer", "description": "最多返回条数，默认 20"}
            }),
            &[],
        ),
        tool(
            "alert_detail",
            "按告警 ID 或告警名称获取告警详情与原始上报字段（raw）。metrics_around / logs_around 可通过该 alert_id 自动关联维度与日志库。",
            json!({"alert_id": {"type": "string", "description": "告警 ID（search_alerts 返回的 id）或告警名称关键词"}}),
            &["alert_id"],
        ),
        tool(
            "alert_history",
            "查询同一告警规则过去 N 天的历史触发/恢复事件、出现次数、状态分布与平均恢复时长（MTTR）。",
            json!({
                "alert_id": {"type": "string"},
                "days": {"type": "integer", "description": "回看天数，默认 7"},
                "limit": {"type": "integer", "description": "拉取上限，默认 200"}
            }),
            &["alert_id"],
        ),
        tool(
            "related_alerts",
            "查询指定告警前后 N 分钟内发生、与其名称/实例/来源相关的关联告警（按相关性打分排序）。",
            json!({
                "alert_id": {"type": "string"},
                "minutes": {"type": "integer", "description": "前后分钟窗口，默认 30"},
                "limit": {"type": "integer", "description": "最多返回条数，默认 15"}
            }),
            &["alert_id"],
        ),
        tool(
            "alert_rule",
            "查询告警背后的规则配置（ARMS GetAlertRules / CMS DescribeMetricRuleList / SLS ListAlerts）。",
            json!({
                "source": {"type": "string", "description": "arms | cms | sls"},
                "name": {"type": "string", "description": "规则名称"},
                "namespace": {"type": "string", "description": "CMS 命名空间（如 acs_ecs_dashboard）"},
                "metric_name": {"type": "string", "description": "CMS 指标名"},
                "alert_id": {"type": "string", "description": "告警 ID（推荐：传它可自动解析出规则名称与所属 project，尤其 SLS 规则）"},
                "project": {"type": "string", "description": "SLS project（可选，不填时自动尝试）"}
            }),
            &["source"],
        ),
        tool(
            "metrics_around",
            "查询告警前后的指标时间序列。CMS 告警自动按 Namespace/MetricName/实例维度查询；也支持显式 namespace/metric_name/instance_id 或 prom_query 查 ARMS Prometheus。",
            json!({
                "alert_id": {"type": "string", "description": "告警 ID（可选，提供时自动推导指标与时间窗口）"},
                "minutes": {"type": "integer", "description": "围绕告警前后分钟数，默认 30"},
                "period": {"type": "integer", "description": "采样周期秒数，默认 60"},
                "namespace": {"type": "string", "description": "CMS 命名空间（如 acs_ecs_dashboard / acs_rds_dashboard）"},
                "metric_name": {"type": "string", "description": "CMS 指标名"},
                "instance_id": {"type": "string", "description": "实例 ID 过滤维度"},
                "prom_query": {"type": "string", "description": "可选 PromQL 即时查询（如 sum(rabbitmq_queue_messages_ready)）"}
            }),
            &[],
        ),
        tool(
            "traces_around",
            "检索指定时间段内 ARMS 调用链慢请求（按应用 service 名、接口 operation、最小耗时过滤）。",
            json!({
                "alert_id": {"type": "string"},
                "service": {"type": "string", "description": "应用名（如 menu-backend-pro）"},
                "operation": {"type": "string"},
                "minutes": {"type": "integer", "description": "围绕告警前后分钟数或相对窗口分钟数，默认 30"},
                "min_duration": {"type": "integer", "description": "最小耗时毫秒"},
                "limit": {"type": "integer", "description": "返回条数，默认 10"}
            }),
            &[],
        ),
        tool(
            "logs_around",
            "查询 SLS 业务日志（GetLogs）。对 SLS 告警传 alert_id 可自动识别业务 project/logstore；否则手动指定 project/logstore/query。",
            json!({
                "alert_id": {"type": "string"},
                "project": {"type": "string"},
                "logstore": {"type": "string"},
                "query": {"type": "string", "description": "SLS 查询语句，如 * and level:ERROR，默认 *"},
                "start": {"type": "string", "description": "默认 -30m"},
                "end": {"type": "string", "description": "默认 now"},
                "limit": {"type": "integer", "description": "最多返回日志条数，默认 20"}
            }),
            &[],
        ),
        tool(
            "mq_metrics",
            "查询 RabbitMQ 队列积压与消费指标（CMS acs_amqp），按队列聚合最近值/峰值/均值，定位积压最严重的队列。",
            json!({
                "instance": {"type": "string", "description": "RabbitMQ 实例 ID（可选）"},
                "vhost": {"type": "string", "description": "vhost 名称（可选）"},
                "queue": {"type": "string", "description": "队列名过滤（可选）"},
                "start": {"type": "string", "description": "默认 -1h"},
                "end": {"type": "string", "description": "默认 now"},
                "period": {"type": "integer", "description": "周期秒，默认 300"},
                "limit": {"type": "integer", "description": "最多返回队列数，默认 10"}
            }),
            &[],
        ),
        tool(
            "mq_consumers",
            "查询 RabbitMQ 队列消费者在线情况（amqp-open 只读接口）：列出队列及其消费者数量与最后消费时间。",
            json!({
                "instance": {"type": "string", "description": "RabbitMQ 实例 ID（不传则自动选择第一个实例）"},
                "vhost": {"type": "string", "description": "vhost 名称（默认 /）"},
                "queue": {"type": "string", "description": "队列名过滤关键词（可选）"},
                "limit": {"type": "integer", "description": "最多检查队列数，默认 15"}
            }),
            &[],
        ),
        tool(
            "memory_search",
            "检索本机历史调查复盘笔记（memory Markdown），避免重复排查同类问题。",
            json!({
                "query": {"type": "string", "description": "检索关键词（如服务名、故障现象、MQ、磁盘）"},
                "limit": {"type": "integer", "description": "返回条数，默认 10"}
            }),
            &["query"],
        ),
        tool(
            "memory_add",
            "将调查结论写入本机复盘笔记库（App 私有目录下的 memory/incidents Markdown 与索引，不修改任何云端资源）。",
            json!({
                "title": {"type": "string", "description": "结论标题（一句话概括根因）"},
                "service": {"type": "string", "description": "相关服务名"},
                "alert_id": {"type": "string"},
                "root_cause": {"type": "string", "description": "根因分析结论"},
                "evidence": {"type": "string", "description": "关键证据摘要"},
                "tags": {"type": "string", "description": "逗号分隔标签"},
                "body": {"type": "string", "description": "补充详情"}
            }),
            &["title"],
        ),
    ];
    defs.extend(super::openapi::tool_definitions(tool));
    defs.push(tool(
        "list_runbooks",
        "查看当前支持的一键运维 Runbook（固定代码流程：如 K8s Deployment 扩容、容器白名单磁盘清理）的参数定义、风险等级以及当前 Agent 自动执行授权状态。",
        json!({}),
        &[],
    ));
    defs.push(tool(
        "execute_runbook",
        "调用固定流程的运维 Runbook（只允许 list_runbooks 中列出的 Runbook ID 与参数）。安全模型：若用户已开启自动授权且 Runbook ID 与目标均在白名单内且通过代码硬护栏（只扩不减、增幅/总副本上限、冷却间隔、磁盘水位与文件数上限），则直接执行固定流程并返回结果；若未授权或超出范围，则不执行任何云端写操作，自动完成只读预检并将建议参数推送给前端弹出人工确认卡片。切勿尝试绕过限制。",
        json!({
            "runbook_id": {"type": "string", "description": "Runbook ID：k8s.scale_deployment（Deployment 扩副本）或 k8s.clean_container_disk（容器白名单磁盘清理）"},
            "params": {"type": "object", "description": "Runbook 参数对象：扩容需 cluster_id/namespace/deployment/target_replicas；磁盘清理需 cluster_id/namespace/deployment(或pod)/rule（rule 为 varlog_older_7d、varlog_older_1d、tmp_older_7d 之一）"}
        }),
        &["runbook_id", "params"],
    ));
    Value::Array(defs)
}

pub fn skills_list() -> Vec<Value> {
    vec![
        json!({"id": "alert-triage", "name": "告警分诊", "description": "快速判断告警严重性、影响面与是否需要升级处理"}),
        json!({"id": "alert-investigation", "name": "告警追踪", "description": "重建告警前后 ±30 分钟时间线，关联实例、指标、调用链与日志"}),
        json!({"id": "root-cause-analysis", "name": "根因分析", "description": "提出候选根因并用指标、链路、日志逐项验证，区分症状与根因"}),
        json!({"id": "alert-issue", "name": "生成 Issue", "description": "生成标准 Issue 总结文档（标题、影响、时间线、证据、根因、建议、验收标准）"}),
        json!({"id": "alert-postmortem", "name": "复盘归档", "description": "把调查结论沉淀写入本机 memory 复盘笔记库"}),
    ]
}

fn skill_guidance(id: &str) -> String {
    match id {
        "alert-triage" => "【告警分诊要点】先确认告警真实性与严重性（区分 SLS 规则执行报错 status=error 与业务 firing）；评估影响实例范围、持续时长与历史发生频率（调用 alert_history）；给出 P0/P1 级处置优先级建议。".into(),
        "alert-investigation" => "【告警追踪要点】重建告警前后 ±30 分钟时间线：先 alert_detail 看原始上报，再 related_alerts 查同实例/同来源关联告警，用 metrics_around 看指标拐点时间，结合 traces_around / logs_around 验证异常时段证据。".into(),
        "root-cause-analysis" => "【根因分析要点】提出 2~4 个候选根因（如慢 SQL、下游超时、MQ 消费堆积、资源耗尽），逐个用工具拿证据支持或排除；明确区分表面症状与底层根因；给出置信度与可执行处置建议。".into(),
        "alert-issue" => "【生成 Issue 格式】请输出结构化 Issue 文档，包含：标题、影响范围、发生与恢复时间线、证据（引用具体指标/日志/RequestId）、根因分析、修复建议、后续验收标准。".into(),
        "alert-postmortem" => "【复盘归档】将调查结论整理后，调用 memory_add 工具写入本机复盘笔记库（写清楚 title、service、alert_id、root_cause、evidence、tags）。写入完成后告知用户笔记标题。".into(),
        _ => String::new(),
    }
}

pub fn build_system_prompt(skill_ids: &[String]) -> String {
    let mut base = String::from(
        "你是 mi-monitor 内置的阿里云告警调查助手。你可以直接调用只读工具查询阿里云 ARMS/CMS/SLS、RabbitMQ 指标与实例信息，也可以检索或写入本机复盘笔记库。\n\n当内置专用工具无法查询某类云资源详情（如 ECI 实例状态/事件、ECS 实例、RDS 实例详情、VPC/交换机/安全组、SLB/ALB 等）时，使用通用 OpenAPI 只读工具组合：先 search_api_meta 按关键词搜接口名，再 get_api_schema 查参数约束，最后用 call_aliyun_api 传精确参数调用（params 键支持 snake_case 或 PascalCase；repeatList 数组传对象数组）。\n\
         调查原则：\n\
         1. 只用工具返回的真实数据作答，绝不编造指标数值、实例 ID 或日志；证据不足时明确说明。\n\
         2. 区分 SLS 规则执行报错（status=error / ERR）与真实业务告警（firing/active）。\n\
         3. 告警列表已去重；分析某条告警时优先用 search_alerts / alert_detail 找到其 ID，再调用 metrics_around、related_alerts、alert_history 等工具深挖。\n\
         4. 先查 memory_search 看是否有同类历史结论，避免重复调查。\n\
         5. 除固定运维 Runbook 外，所有云查询工具均为只读（memory_add 仅写本机笔记文件）。\n\n6. 运维操作规则（用户明确要求扩容服务、调整 Deployment 副本数或清理容器磁盘时）：先调用 list_runbooks 查看支持的动作与当前自动授权状态，然后调用 execute_runbook 传入规范参数（cluster_id 可通过 get_api_schema/call_aliyun_api 查 ACK 列表或参考预检提示获取；若 execute_runbook 返回 needs_manual_confirmation=true，说明未获自动授权，此时已经自动完成只读预检并推送确认卡片给用户，你只需向用户说明预检结论并请用户在弹出的卡片中确认执行）。绝不尝试使用 call_aliyun_api 或其他方式绕过 Runbook 执行写操作或删除操作。\n\
         6. 最终回答使用结构清晰的中文 Markdown（结论先行、关键证据、处置建议），数字与实例 ID 必须准确。",
    );
    for sid in skill_ids {
        let g = skill_guidance(sid);
        if !g.is_empty() {
            base.push_str("\n\n");
            base.push_str(&g);
        }
    }
    base
}

fn slugify(s: &str) -> String {
    let filtered: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let collapsed = filtered.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    collapsed.chars().take(50).collect()
}

fn yaml_escape(s: &str) -> String {
    s.replace('\r', " ").replace('\n', " ").replace("\"", "'")
}

fn memory_search_run(dir: &Path, query: &str, limit: usize) -> Vec<Value> {
    let terms: Vec<String> = query
        .split(|c: char| c.is_whitespace() || c == ',' || c == '，' || c == '/' || c == '|')
        .filter(|t| !t.is_empty())
        .map(|t| t.to_lowercase())
        .collect();
    let mut scored: Vec<(i32, PathBuf, String)> = Vec::new();

    fn collect_md(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        if depth > 3 { return; }
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    collect_md(&p, out, depth + 1);
                } else if p.extension().and_then(|s| s.to_str()) == Some("md") && p.file_name().and_then(|s| s.to_str()) != Some("INDEX.md") {
                    out.push(p);
                }
            }
        }
    }

    let mut files = Vec::new();
    collect_md(dir, &mut files, 0);
    for p in files {
        let content = std::fs::read_to_string(&p).unwrap_or_default();
        let low = content.to_lowercase();
        let title = content
            .lines()
            .find(|l| l.starts_with("title:"))
            .map(|l| l.trim_start_matches("title:").trim().to_string())
            .unwrap_or_else(|| p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string());
        let mut score = 0i32;
        for t in &terms {
            let cnt = low.matches(t.as_str()).count() as i32;
            score += cnt.min(20);
            if title.to_lowercase().contains(t.as_str()) {
                score += 15;
            }
        }
        if query.trim().is_empty() {
            score = 1;
        }
        if score > 0 {
            scored.push((score, p, title));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored
        .into_iter()
        .take(limit.clamp(1, 50))
        .map(|(score, p, title)| {
            let content = std::fs::read_to_string(&p).unwrap_or_default();
            let snippet: String = content.chars().take(900).collect();
            json!({
                "score": score,
                "title": title,
                "file": p.file_name().and_then(|s| s.to_str()).unwrap_or(""),
                "snippet": snippet,
            })
        })
        .collect()
}

fn memory_add_run(dir: &Path, args: &Value) -> Result<Value, String> {
    let title = s(args, "title").ok_or("title 必填")?;
    let service = s(args, "service").unwrap_or("");
    let alert_id = s(args, "alert_id").unwrap_or("");
    let root_cause = s(args, "root_cause").unwrap_or(title);
    let evidence = s(args, "evidence").unwrap_or("（见详情）");
    let tags = s(args, "tags").unwrap_or("");
    let body = s(args, "body").unwrap_or("");
    let date = super::search::cst_fmt(super::search::now_unix())[..10].to_string();

    let incidents_dir = dir.join("incidents");
    std::fs::create_dir_all(&incidents_dir).map_err(|e| e.to_string())?;
    let filename = format!("{}-{}.md", date, slugify(title));
    let path = incidents_dir.join(&filename);
    let doc = format!(
        "---\ntitle: \"{}\"\nservice: \"{}\"\nalert_id: \"{}\"\nroot_cause: \"{}\"\nevidence: \"{}\"\ntags: {}\ndate: {}\n---\n\n# {}\n\n## 结论\n\n{}\n\n## 证据\n\n{}\n\n## 详情\n\n{}\n",
        yaml_escape(title),
        yaml_escape(service),
        yaml_escape(alert_id),
        yaml_escape(root_cause),
        yaml_escape(evidence),
        yaml_escape(tags),
        date,
        title,
        root_cause,
        evidence,
        if body.is_empty() { "（无补充）" } else { body },
    );
    std::fs::write(&path, doc).map_err(|e| format!("写复盘文件失败: {e}"))?;

    let index_path = dir.join("INDEX.md");
    let mut existing = std::fs::read_to_string(&index_path).unwrap_or_else(|_| "# 告警调查记忆索引\n\n".to_string());
    let line = format!("- [{}] [{}](incidents/{}) — {} {}\n", date, title, filename, service, tags);
    if let Some(pos) = existing.find("\n\n") {
        existing.insert_str(pos + 2, &line);
    } else {
        existing.push_str(&line);
    }
    let _ = std::fs::write(&index_path, existing);

    Ok(json!({"ok": true, "title": title, "file": format!("incidents/{filename}"), "note": "已写入本机复盘笔记库"}))
}

fn parse_datapoints(d: Option<&Value>) -> Vec<Value> {
    let arr = match d {
        Some(Value::String(s)) => serde_json::from_str::<Value>(s).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default(),
        Some(Value::Array(a)) => a.clone(),
        _ => Vec::new(),
    };
    arr.into_iter().filter(|v| v.is_object()).collect()
}

fn point_num(p: &Value) -> Option<f64> {
    for k in ["Maximum", "Value", "Sum", "Average", "Minimum"] {
        if let Some(v) = p.get(k) {
            if let Some(n) = v.as_f64() { return Some(n); }
            if let Some(n) = v.as_str().and_then(|s| s.parse::<f64>().ok()) { return Some(n); }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
async fn cms_metric_series(
    client: &AliyunClient,
    region: &str,
    namespace: &str,
    metric: &str,
    start_ms: i64,
    end_ms: i64,
    period: i64,
    dims: Option<&BTreeMap<String, String>>,
) -> Result<Vec<Value>, String> {
    let mut params = BTreeMap::new();
    params.insert("Namespace".to_string(), namespace.to_string());
    params.insert("MetricName".to_string(), metric.to_string());
    params.insert("StartTime".to_string(), start_ms.to_string());
    params.insert("EndTime".to_string(), end_ms.to_string());
    params.insert("Period".to_string(), period.to_string());
    params.insert("Length".to_string(), "1440".into());
    if let Some(d) = dims.filter(|m| !m.is_empty()) {
        params.insert("Dimensions".to_string(), serde_json::to_string(d).unwrap_or_default());
    }
    let data = client.rpc(&format!("metrics.{region}.aliyuncs.com"), "DescribeMetricList", "2019-01-01", params).await?;
    let mut points = parse_datapoints(data.get("Datapoints"));
    points.sort_by_key(|p| p.get("timestamp").and_then(|v| v.as_i64()).unwrap_or(0));
    // Keep compact (timestamp, value) tuples
    Ok(points.iter().filter_map(|p| {
        let ts = p.get("timestamp").and_then(|v| v.as_i64()).unwrap_or(0);
        point_num(p).map(|v| json!([ts, (v * 1000.0).round() / 1000.0]))
    }).collect())
}

pub async fn execute_tool(
    app: &tauri::AppHandle,
    data_dir: &Path,
    client: &AliyunClient,
    cfg: &AppConfig,
    name: &str,
    args: &Value,
) -> (bool, String) {
    let t0 = std::time::Instant::now();
    let (ok, text) = execute_tool_inner(app, data_dir, client, cfg, name, args).await;
    let dur_ms = t0.elapsed().as_millis() as u64;
    let rec = super::obs::record_call_core(name, ok, dur_ms, args, &text);
    {
        use tauri::Emitter;
        let _ = app.emit("agent-tool-observed", &rec);
    }
    (ok, text)
}

async fn execute_tool_inner(
    app: &tauri::AppHandle,
    data_dir: &Path,
    client: &AliyunClient,
    cfg: &AppConfig,
    name: &str,
    args: &Value,
) -> (bool, String) {
    match run_tool_inner(app, data_dir, client, cfg, name, args).await {
        Ok(v) => (true, truncate_tool(serde_json::to_string(&v).unwrap_or_else(|_| "{}".into()))),
        Err(e) => (false, json!({"error": e}).to_string()),
    }
}

async fn run_tool_inner(
    app: &tauri::AppHandle,
    data_dir: &Path,
    client: &AliyunClient,
    cfg: &AppConfig,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let region = s(args, "region").unwrap_or(&cfg.region).to_string();
    let now = super::search::now_unix();

    match name {
        "search_alerts" => {
            let start_s = parse_time_sec(s(args, "start").unwrap_or("-24h"), now)?;
            let end_s = parse_time_sec(s(args, "end").unwrap_or("now"), now)?;
            let list = search_alerts_internal(
                client, &region, start_s, end_s,
                s(args, "source").unwrap_or("all"),
                s(args, "name"), s(args, "instance"), s(args, "severity"), s(args, "status"),
                i64_or(args, "limit", 20).clamp(1, 100) as usize, 3,
            ).await?;
            let items: Vec<Value> = list.iter().map(strip_raw).collect();
            Ok(json!({"count": items.len(), "alerts": items, "note": "已去重（按告警 ID）；SLS 默认排除 inactive"}))
        }
        "alert_detail" => {
            let id = s(args, "alert_id").ok_or("alert_id 必填")?;
            let mut detail = alert_detail_internal(client, &region, id).await?;
            // Keep raw concise: limit raw stringified size
            if let Some(raw) = detail.get("raw").cloned() {
                let s = serde_json::to_string(&raw).unwrap_or_default();
                if s.chars().count() > 6000 {
                    let short: String = s.chars().take(6000).collect();
                    if let Some(obj) = detail.as_object_mut() {
                        obj.insert("raw_truncated_preview".to_string(), json!(short));
                        obj.remove("raw");
                    }
                }
            }
            Ok(detail)
        }
        "alert_history" => {
            let id = s(args, "alert_id").ok_or("alert_id 必填")?;
            let days = i64_or(args, "days", 7).clamp(1, 30);
            let limit = i64_or(args, "limit", 200).clamp(10, 500) as usize;
            let detail = alert_detail_internal(client, &region, id).await?;
            let source = s(&detail, "source").unwrap_or("all").to_string();
            let key = alert_key_of(&detail);
            let inst = detail.get("instance").and_then(|v| v.as_str());
            let list = search_alerts_internal(
                client, &region, now - days * 86400, now, &source,
                if source == "cms" { None } else { Some(&key) },
                if source == "cms" { inst } else { None },
                None, None, limit, 5,
            ).await?;
            let mut events: Vec<&Value> = list.iter().filter(|a| alert_key_of(a) == key).collect();
            events.sort_by_key(|a| a.get("ts").and_then(|v| v.as_i64()).unwrap_or(0));
            let mut status_counts: HashMap<String, usize> = HashMap::new();
            let mut open_ts: Option<i64> = None;
            let mut durations: Vec<i64> = Vec::new();
            let mut distinct_days = std::collections::HashSet::new();
            for e in &events {
                let st = s(e, "status").unwrap_or("").to_string();
                *status_counts.entry(st.clone()).or_insert(0) += 1;
                let ts = e.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
                if ts > 0 { distinct_days.insert(ts / 86400); }
                if st == "active" || st == "firing" {
                    open_ts = Some(ts);
                } else if st == "resolved" {
                    if let Some(et) = e.get("end_ts").and_then(|v| v.as_i64()).filter(|&x| x > ts) {
                        durations.push(et - ts);
                    } else if let Some(ot) = open_ts.filter(|&ot| ts > ot) {
                        durations.push(ts - ot);
                    }
                    open_ts = None;
                }
            }
            let first_ts = events.first().and_then(|e| e.get("ts").and_then(|v| v.as_i64()));
            let last_ts = events.last().and_then(|e| e.get("ts").and_then(|v| v.as_i64()));
            let recent: Vec<Value> = events.iter().rev().take(20).map(|a| strip_raw(a)).collect();
            Ok(json!({
                "alert_id": id, "key": key, "source": source, "window_days": days,
                "occurrences": events.len(), "distinct_days": distinct_days.len(),
                "first_ts": first_ts, "last_ts": last_ts, "status_counts": status_counts,
                "mttr_seconds_avg": if durations.is_empty() { Value::Null } else { json!(durations.iter().sum::<i64>() / durations.len() as i64) },
                "mttr_samples": durations.len(), "recent": recent,
            }))
        }
        "related_alerts" => {
            let id = s(args, "alert_id").ok_or("alert_id 必填")?;
            let minutes = i64_or(args, "minutes", 30).clamp(1, 720);
            let limit = i64_or(args, "limit", 15).clamp(1, 50) as usize;
            let detail = alert_detail_internal(client, &region, id).await?;
            let center = detail.get("ts").and_then(|v| v.as_i64()).filter(|&t| t > 0).unwrap_or(now);
            let candidates = search_alerts_internal(client, &region, center - minutes * 60, center + minutes * 60, "all", None, None, None, None, 80, 2).await?;
            let mut scored: Vec<(i32, &Value)> = Vec::new();
            for c in &candidates {
                if c.get("id") == detail.get("id") { continue; }
                let mut score = 0;
                if c.get("title") == detail.get("title") { score += 3; }
                if detail.get("instance").is_some() && c.get("instance") == detail.get("instance") { score += 2; }
                if c.get("source") == detail.get("source") { score += 1; }
                let cts = c.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
                if (cts - center).abs() <= 300 { score += 1; }
                scored.push((score, c));
            }
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| {
                let ta = a.1.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
                let tb = b.1.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
                tb.cmp(&ta)
            }));
            let items: Vec<Value> = scored.into_iter().take(limit).map(|(sc, a)| {
                let mut obj = strip_raw(a);
                obj.as_object_mut().unwrap().insert("score".to_string(), json!(sc));
                obj
            }).collect();
            Ok(json!({"alert_id": id, "window_minutes": minutes, "count": items.len(), "related": items}))
        }
        "alert_rule" => {
            let source = s(args, "source").unwrap_or("arms");
            let name_opt = s(args, "name");
            match source {
                "arms" => {
                    let mut params = BTreeMap::new();
                    params.insert("RegionId".to_string(), region.clone());
                    params.insert("Page".to_string(), "1".into());
                    params.insert("Size".to_string(), "50".into());
                    params.insert("AlertType".to_string(), "APPLICATION_MONITORING_ALERT_RULE".into());
                    if let Some(n) = name_opt {
                        params.insert("AlertNames".to_string(), json!([n]).to_string());
                    }
                    client.rpc(&format!("arms.{region}.aliyuncs.com"), "GetAlertRules", "2019-08-08", params).await
                }
                "cms" => {
                    let mut params = BTreeMap::new();
                    params.insert("Page".to_string(), "1".into());
                    params.insert("PageSize".to_string(), "50".into());
                    if let Some(n) = name_opt { params.insert("RuleName".to_string(), n.to_string()); }
                    if let Some(ns) = s(args, "namespace") { params.insert("Namespace".to_string(), ns.to_string()); }
                    if let Some(m) = s(args, "metric_name") { params.insert("MetricName".to_string(), m.to_string()); }
                    client.rpc(&format!("metrics.{region}.aliyuncs.com"), "DescribeMetricRuleList", "2019-01-01", params).await
                }
                "sls" => {
                    // Verified live: SLS rules live in the business project; GetAlert key is rule name ID (alert-xxx).
                    let mut project_opt = s(args, "project").map(String::from);
                    let mut reg_opt = region.clone();
                    let mut rule_key: Option<String> = None;
                    if let Some(aid) = s(args, "alert_id").or_else(|| s(args, "id")) {
                        if let Ok(detail) = alert_detail_internal(client, &region, aid).await {
                            if project_opt.is_none() {
                                project_opt = detail.pointer("/raw/project").and_then(|v| v.as_str()).map(String::from);
                            }
                            if let Some(r) = detail.pointer("/raw/region").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                                reg_opt = r.to_string();
                            }
                            rule_key = detail.pointer("/raw/alert_id").and_then(|v| v.as_str()).filter(|s| s.starts_with("alert-")).map(String::from);
                        }
                    }
                    let proj = match project_opt {
                        Some(p) => p,
                        None => {
                            let kw = name_opt.unwrap_or("");
                            let list = search_alerts_internal(client, &region, now - 86400, now, "sls", if kw.is_empty() { None } else { Some(kw) }, None, None, None, 20, 1).await.unwrap_or_default();
                            let mut found_p = None;
                            for it in &list {
                                if found_p.is_none() {
                                    found_p = it.pointer("/raw/project").and_then(|v| v.as_str()).map(String::from);
                                }
                                if rule_key.is_none() {
                                    if let Some(rid) = it.pointer("/raw/alert_id").and_then(|v| v.as_str()).filter(|s| s.starts_with("alert-")) {
                                        let disp = it.get("title").and_then(|v| v.as_str()).unwrap_or("");
                                        if kw.is_empty() || disp.contains(kw) {
                                            rule_key = Some(rid.to_string());
                                        }
                                    }
                                }
                            }
                            found_p.ok_or("未找到规则所在的业务 project：请传 project 或 alert_id")?
                        }
                    };
                    let host = format!("{proj}.{reg_opt}.log.aliyuncs.com");
                    if let Some(rk) = rule_key {
                        return client.sls_resource(&host, "GET", &format!("/alerts/{rk}")).await
                            .map(|data| json!({"project": proj, "region": reg_opt, "rule_key": rk, "rule": data}));
                    }
                    let list = client.sls_resource(&host, "GET", "/alerts?offset=0&size=100").await?;
                    let kw = name_opt.unwrap_or("").to_lowercase();
                    if kw.is_empty() {
                        return Ok(json!({"project": proj, "region": reg_opt, "total": list.get("total").cloned().unwrap_or(Value::Null), "rules": list.get("results").cloned().unwrap_or(Value::Array(vec![]))}));
                    }
                    let results = list.get("results").and_then(|r| r.as_array()).cloned().unwrap_or_default();
                    let matched: Vec<Value> = results.into_iter().filter(|r| {
                        let dn = r.get("displayName").and_then(|v| v.as_str()).unwrap_or("");
                        let rn = r.get("name").and_then(|v| v.as_str()).unwrap_or("");
                        dn.to_lowercase().contains(&kw) || rn.to_lowercase().contains(&kw)
                    }).collect();
                    Ok(json!({"project": proj, "region": reg_opt, "keyword": name_opt.unwrap_or(""), "matched_count": matched.len(), "rules": matched}))
                }
                other => Err(format!("未知 source: {other}")),
            }
        }
        "metrics_around" => {
            let period = i64_or(args, "period", 60).clamp(10, 3600);
            if let Some(pq) = s(args, "prom_query") {
                let token = client.prom_token(&cfg.prom_region).await?;
                let val = client.prom_query(&cfg.prom_region, &cfg.prom_instance_id, &cfg.prom_uid, &cfg.prom_product, &token, pq).await?;
                return Ok(json!({"source": "prometheus", "query": pq, "data": val.get("data").cloned().unwrap_or(Value::Null)}));
            }
            let mut namespace = s(args, "namespace").map(String::from);
            let mut metric = s(args, "metric_name").map(String::from);
            let mut dims = BTreeMap::new();
            let mut start_ms = now * 1000 - 3600_000;
            let mut end_ms = now * 1000;

            if let Some(id) = s(args, "alert_id") {
                let detail = alert_detail_internal(client, &region, id).await?;
                let center = detail.get("ts").and_then(|v| v.as_i64()).unwrap_or(now);
                let mins = i64_or(args, "minutes", 30).clamp(1, 1440);
                start_ms = (center - mins * 60) * 1000;
                end_ms = (center + mins * 60) * 1000;
                if let Some(ns) = detail.pointer("/raw/Namespace").and_then(|v| v.as_str()) {
                    namespace.get_or_insert_with(|| ns.to_string());
                }
                if let Some(m) = detail.pointer("/raw/MetricName").and_then(|v| v.as_str()) {
                    metric.get_or_insert_with(|| m.to_string());
                }
                // CMS dimensions often embedded in raw.Dimension or InstanceId
                if let Some(inst) = detail.get("instance").and_then(|v| v.as_str()) {
                    if detail.get("source").and_then(|v| v.as_str()) == Some("cms") && !inst.starts_with("cn-") {
                        dims.insert("instanceId".to_string(), inst.to_string());
                    }
                }
            }
            let ns = namespace.ok_or("无法确定指标命名空间：请提供 namespace 与 metric_name，或使用 CMS 来源告警的 alert_id")?;
            let m = metric.ok_or("无法确定指标名 metric_name")?;
            if let Some(inst) = s(args, "instance_id") {
                dims.insert("instanceId".to_string(), inst.to_string());
            }
            let dims_ref = if dims.is_empty() { None } else { Some(&dims) };
            let points = cms_metric_series(client, &region, &ns, &m, start_ms, end_ms, period, dims_ref).await?;
            let vals: Vec<f64> = points.iter().filter_map(|p| p.get(1).and_then(|v| v.as_f64())).collect();
            let last = vals.last().copied();
            let max = vals.iter().cloned().fold(None, |acc: Option<f64>, x| Some(acc.map_or(x, |a| a.max(x))));
            let avg = if vals.is_empty() { None } else { Some(vals.iter().sum::<f64>() / vals.len() as f64) };
            let step_sample = if points.len() > 120 {
                let step = (points.len() + 119) / 120;
                points.iter().step_by(step).cloned().collect::<Vec<_>>()
            } else { points };
            Ok(json!({
                "source": "cms", "namespace": ns, "metric": m, "period": period,
                "points_count": vals.len(), "last": last, "max": max, "avg": avg,
                "points_format": "[timestamp_ms, value]", "points": step_sample,
            }))
        }
        "traces_around" => {
            let mins = i64_or(args, "minutes", 30).clamp(1, 1440);
            let (start_ms, end_ms) = if let Some(id) = s(args, "alert_id") {
                let detail = alert_detail_internal(client, &region, id).await?;
                let center = detail.get("ts").and_then(|v| v.as_i64()).unwrap_or(now);
                ((center - mins * 60) * 1000, (center + mins * 60) * 1000)
            } else {
                (now * 1000 - mins * 60_000, now * 1000)
            };
            let mut params = BTreeMap::new();
            params.insert("RegionId".to_string(), region.clone());
            params.insert("StartTime".to_string(), start_ms.to_string());
            params.insert("EndTime".to_string(), end_ms.to_string());
            params.insert("Reverse".to_string(), "true".into());
            if let Some(sv) = s(args, "service") { params.insert("ServiceName".to_string(), sv.to_string()); }
            if let Some(op) = s(args, "operation") { params.insert("OperationName".to_string(), op.to_string()); }
            if let Some(md) = args.get("min_duration").and_then(|v| v.as_i64()) { params.insert("MinDuration".to_string(), md.to_string()); }
            let data = client.rpc(&format!("arms.{region}.aliyuncs.com"), "SearchTraces", "2019-08-08", params).await?;
            let traces = data.get("TraceInfos").or_else(|| data.get("Traces")).or_else(|| data.get("Data")).and_then(|t| t.as_array()).cloned().unwrap_or_default();
            let limit = i64_or(args, "limit", 10).clamp(1, 30) as usize;
            let trimmed: Vec<Value> = traces.into_iter().take(limit).map(|t| {
                if t.is_object() {
                    let keys = ["ServiceName", "OperationName", "Duration", "TraceID", "Timestamp", "StatusCode", "ServiceIp"];
                    let mut obj = serde_json::Map::new();
                    for k in keys {
                        if let Some(v) = t.get(k) { obj.insert(k.to_string(), v.clone()); }
                    }
                    if obj.is_empty() { t } else { Value::Object(obj) }
                } else { t }
            }).collect();
            Ok(json!({"start": start_ms, "end": end_ms, "count": trimmed.len(), "traces": trimmed}))
        }
        "logs_around" => {
            let allowlist = std::env::var("MI_AGENT_LOG_PROJECT_ALLOWLIST").unwrap_or_default();
            let mut project = s(args, "project").map(String::from);
            let mut logstore = s(args, "logstore").map(String::from);
            let query = s(args, "query").unwrap_or("*").to_string();
            let mut reg = region.clone();

            if let Some(id) = s(args, "alert_id") {
                let detail = alert_detail_internal(client, &region, id).await?;
                if detail.get("source").and_then(|v| v.as_str()) == Some("sls") {
                    if project.is_none() {
                        project = detail.pointer("/raw/project").and_then(|v| v.as_str()).map(String::from);
                    }
                    if logstore.is_none() {
                        logstore = detail.pointer("/raw/store").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
                    }
                    if let Some(r) = detail.pointer("/raw/region").and_then(|v| v.as_str()) {
                        if !r.is_empty() { reg = r.to_string(); }
                    }
                }
            }
            let proj = project.ok_or("需要指定 project（或对 SLS 告警传 alert_id 自动识别）")?;
            if !allowlist.trim().is_empty() {
                let allowed: Vec<&str> = allowlist.split(',').map(|x| x.trim()).collect();
                if !allowed.contains(&proj.as_str()) {
                    return Err(format!("日志 project 不在白名单内：{proj}"));
                }
            }
            let ls = logstore.ok_or("需要指定 logstore")?;
            let start_s = parse_time_sec(s(args, "start").unwrap_or("-30m"), now)?;
            let end_s = parse_time_sec(s(args, "end").unwrap_or("now"), now)?;
            let limit = i64_or(args, "limit", 20).clamp(1, 100) as u32;
            let data = client.sls_logs(&proj, &ls, &reg, start_s, end_s, &query, limit, 0).await?;
            let rows = data.get("data").and_then(|r| r.as_array()).cloned().unwrap_or_default();
            // Compact each row: truncate long field values
            let compact_rows: Vec<Value> = rows.iter().map(|r| {
                if let Some(obj) = r.as_object() {
                    let mut m = serde_json::Map::new();
                    for (k, v) in obj {
                        if k.starts_with("__") && k != "__time__" { continue; }
                        if let Some(t) = v.as_str() {
                            let short: String = t.chars().take(400).collect();
                            m.insert(k.clone(), json!(short));
                        } else {
                            m.insert(k.clone(), v.clone());
                        }
                    }
                    Value::Object(m)
                } else { r.clone() }
            }).collect();
            Ok(json!({"project": proj, "logstore": ls, "query": query, "count": compact_rows.len(), "rows": compact_rows}))
        }
        "mq_metrics" => {
            let start_s = parse_time_sec(s(args, "start").unwrap_or("-1h"), now)?;
            let end_s = parse_time_sec(s(args, "end").unwrap_or("now"), now)?;
            let period = i64_or(args, "period", 300).clamp(60, 3600);
            let limit = i64_or(args, "limit", 10).clamp(1, 50);
            let mut dims = BTreeMap::new();
            if let Some(inst) = s(args, "instance") { dims.insert("instanceId".to_string(), inst.to_string()); }
            if let Some(vh) = s(args, "vhost") { dims.insert("vhostName".to_string(), vh.to_string()); }
            if let Some(q) = s(args, "queue") { dims.insert("queueName".to_string(), q.to_string()); }
            let mut p_params = BTreeMap::new();
            p_params.insert("Namespace".to_string(), "acs_amqp".to_string());
            p_params.insert("MetricName".to_string(), "InstanceVhostQueueMessageAccum".to_string());
            p_params.insert("StartTime".to_string(), (start_s * 1000).to_string());
            p_params.insert("EndTime".to_string(), (end_s * 1000).to_string());
            p_params.insert("Period".to_string(), period.to_string());
            p_params.insert("Length".to_string(), "1440".to_string());
            if !dims.is_empty() {
                p_params.insert("Dimensions".to_string(), serde_json::to_string(&dims).unwrap_or_default());
            }
            let raw = client.rpc(&format!("metrics.{region}.aliyuncs.com"), "DescribeMetricList", "2019-01-01", p_params).await?;
            let raw_points = parse_datapoints(raw.get("Datapoints"));
            // Group by (instanceId, vhostName, queueName)
            let mut groups: HashMap<String, Vec<(i64, f64)>> = HashMap::new();
            for p in &raw_points {
                let ts = p.get("timestamp").and_then(|v| v.as_i64()).unwrap_or(0);
                if let Some(val) = point_num(p) {
                    let q = p.get("queueName").and_then(|v| v.as_str()).unwrap_or("(all)");
                    let vh = p.get("vhostName").and_then(|v| v.as_str()).unwrap_or("");
                    let iid = p.get("instanceId").and_then(|v| v.as_str()).unwrap_or("");
                    let key = format!("{iid}|{vh}|{q}");
                    groups.entry(key).or_default().push((ts, val));
                }
            }
            let mut rows: Vec<Value> = groups.into_iter().map(|(k, mut pts)| {
                pts.sort_by_key(|p| p.0);
                let parts: Vec<&str> = k.split('|').collect();
                let vals: Vec<f64> = pts.iter().map(|p| p.1).collect();
                let last = vals.last().copied().unwrap_or(0.0);
                let max = vals.iter().cloned().fold(0.0, f64::max);
                let avg = if vals.is_empty() { 0.0 } else { vals.iter().sum::<f64>() / vals.len() as f64 };
                json!({
                    "instanceId": parts.first().copied().unwrap_or(""),
                    "vhost": parts.get(1).copied().unwrap_or(""),
                    "queue": parts.get(2).copied().unwrap_or(""),
                    "last": (last * 100.0).round() / 100.0,
                    "max": (max * 100.0).round() / 100.0,
                    "avg": (avg * 100.0).round() / 100.0,
                    "samples": vals.len(),
                })
            }).collect();
            rows.sort_by(|a, b| {
                let la = a.get("last").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let lb = b.get("last").and_then(|v| v.as_f64()).unwrap_or(0.0);
                lb.partial_cmp(&la).unwrap_or(std::cmp::Ordering::Equal)
            });
            rows.truncate(limit as usize);
            Ok(json!({
                "namespace": "acs_amqp", "metric": "InstanceVhostQueueMessageAccum", "period": period,
                "queue_count_returned": rows.len(),
                "queues_ranked_by_backlog": rows,
            }))
        }
        "mq_consumers" => {
            // 1. Find RabbitMQ instance
            let mut inst_params = BTreeMap::new();
            inst_params.insert("MaxResults".to_string(), "50".into());
            let inst_resp = client.rpc(&format!("amqp-open.{region}.aliyuncs.com"), "ListInstances", "2019-12-12", inst_params).await?;
            let inst_list = inst_resp.pointer("/Data/Instances").or_else(|| inst_resp.get("Instances")).and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let wanted_inst = s(args, "instance");
            let chosen = inst_list.iter().find(|i| {
                if let Some(w) = wanted_inst {
                    i.get("InstanceId").and_then(|v| v.as_str()) == Some(w) || i.get("InstanceName").and_then(|v| v.as_str()).map(|n| n.contains(w)).unwrap_or(false)
                } else { true }
            }).cloned();
            let inst_id = match chosen.as_ref().and_then(|c| c.get("InstanceId")).and_then(|v| v.as_str()) {
                Some(id) => id.to_string(),
                None => return Ok(json!({"error_hint": "未找到可用的 RabbitMQ 实例", "instances_count": inst_list.len()})),
            };
            let vhost = s(args, "vhost").unwrap_or("/");
            let qfilter = s(args, "queue").unwrap_or("").to_lowercase();
            let limit = i64_or(args, "limit", 15).clamp(1, 50) as usize;

            let mut q_params = BTreeMap::new();
            q_params.insert("InstanceId".to_string(), inst_id.clone());
            q_params.insert("VirtualHost".to_string(), vhost.to_string());
            q_params.insert("MaxResults".to_string(), "100".into());
            let q_resp = client.rpc(&format!("amqp-open.{region}.aliyuncs.com"), "ListQueues", "2019-12-12", q_params).await?;
            let queues = q_resp.get("Queues").or_else(|| q_resp.pointer("/Data/Queues")).and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let filtered: Vec<&Value> = queues.iter().filter(|q| {
                let name = q.get("Queue").or_else(|| q.get("QueueName")).and_then(|v| v.as_str()).unwrap_or("");
                qfilter.is_empty() || name.to_lowercase().contains(&qfilter)
            }).take(limit).collect();

            let mut out = Vec::new();
            for q in filtered {
                let qname = q.get("Queue").or_else(|| q.get("QueueName")).and_then(|v| v.as_str()).unwrap_or("");
                let mut c_params = BTreeMap::new();
                c_params.insert("InstanceId".to_string(), inst_id.clone());
                c_params.insert("VirtualHost".to_string(), vhost.to_string());
                c_params.insert("Queue".to_string(), qname.to_string());
                c_params.insert("QueryCount".to_string(), "50".into());
                let c_resp = client.rpc(&format!("amqp-open.{region}.aliyuncs.com"), "ListQueueConsumers", "2019-12-12", c_params).await;
                let (consumer_count, last_consume) = match c_resp {
                    Ok(cv) => {
                        let arr = cv.get("Consumers").or_else(|| cv.get("ConsumerList")).and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
                        (json!(arr), q.get("LastConsumeTime").cloned().unwrap_or(Value::Null))
                    }
                    Err(e) => (json!("查询失败"), json!(e)),
                };
                out.push(json!({
                    "queue": qname, "vhost": vhost,
                    "consumers_online_count": consumer_count,
                    "last_consume_time": last_consume,
                }));
            }
            Ok(json!({"instance_id": inst_id, "vhost": vhost, "checked_queues": out.len(), "queues": out, "note": "队列积压条数请结合 mq_metrics（CMS 指标）查看"}))
        }
        "memory_search" => {
            let q = s(args, "query").unwrap_or("");
            let limit = i64_or(args, "limit", 10).clamp(1, 30) as usize;
            let dir = super::session::memory_dir(data_dir);
            let results = memory_search_run(&dir, q, limit);
            Ok(json!({"query": q, "count": results.len(), "results": results}))
        }
        "memory_add" => {
            let dir = super::session::memory_dir(data_dir);
            memory_add_run(&dir, args)
        }
        "search_api_meta" => {
            let local = super::openapi::local_canonical_dir();
            let wl = super::approval_gate::whitelist_filter_from_live(app);
            Ok(super::openapi::run_search(args, local.as_deref(), Some(&wl)))
        }
        "get_api_schema" => super::openapi::run_tool(client, cfg, name, args).await,
        "call_aliyun_api" => {
            let local = super::openapi::local_canonical_dir();
            super::approval_gate::call_with_whitelist_gate(app, client, args, local.as_deref()).await
        }
        "list_runbooks" | "execute_runbook" => {
            crate::runbook_cmds::run_agent_tool(app, client, name, args).await
        }
        other => Err(format!("未知工具: {other}")),
    }
}