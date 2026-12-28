//! Deterministic Runbook executors (pure logic, zero Tauri dependencies).
//!
//! Design rules:
//! - All execution steps are fixed Rust code (no LLM-generated shell / API calls).
//! - Temporary 30-minute kubeconfig is fetched on demand and deleted on Drop.
//! - All kubectl subprocess args are passed as arrays (never shell-concatenated),
//!   validated to disallow leading `-` (flag injection), with hard timeout kill
//!   and file-redirected output (no pipe-buffer deadlock).
//! - Auto mode (agent without manual click) enforces extra guardrails in code.

use crate::aliyun::AliyunClient;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type EmitStep = Arc<dyn Fn(Value) + Send + Sync>;

pub fn noop_emit() -> EmitStep {
    Arc::new(|_| {})
}

fn emit(emit_fn: &EmitStep, runbook_id: &str, step: &str, status: &str, message: &str, extra: Value) {
    let mut obj = Map::new();
    obj.insert("type".into(), json!("runbook_step"));
    obj.insert("runbook_id".into(), json!(runbook_id));
    obj.insert("step".into(), json!(step));
    obj.insert("status".into(), json!(status));
    obj.insert("message".into(), json!(message));
    obj.insert("ts".into(), json!(chrono::Utc::now().timestamp()));
    if let Value::Object(m) = extra {
        for (k, v) in m {
            obj.insert(k, v);
        }
    }
    emit_fn(Value::Object(obj));
}

// ── Catalog (drives UI cards & parameter form schemas) ────────────────────────

pub const RB_SCALE_ID: &str = "k8s.scale_deployment";
pub const RB_CLEAN_ID: &str = "k8s.clean_container_disk";

pub struct CleanRule {
    pub id: &'static str,
    pub label: &'static str,
    pub dir: &'static str,
    pub pattern: &'static str,
    pub days: u32,
}

pub const CLEAN_RULES: &[CleanRule] = &[
    CleanRule { id: "varlog_older_7d", label: "清理 /var/log 下超过 7 天的 .log 文件", dir: "/var/log", pattern: "*.log", days: 7 },
    CleanRule { id: "varlog_older_1d", label: "清理 /var/log 下超过 1 天的 .log 文件", dir: "/var/log", pattern: "*.log", days: 1 },
    CleanRule { id: "tmp_older_7d", label: "清理 /tmp 下超过 7 天的普通文件（不动目录）", dir: "/tmp", pattern: "*", days: 7 },
];

pub fn find_clean_rule(id: &str) -> Option<&'static CleanRule> {
    CLEAN_RULES.iter().find(|r| r.id == id)
}

pub fn catalog() -> Value {
    json!({
        "runbooks": [
            {
                "id": RB_SCALE_ID,
                "name": "K8s 服务扩容 / 副本调整",
                "short_name": "服务扩容",
                "risk": "medium",
                "risk_label": "中风险（变更线上副本数）",
                "description": "针对 ACK / ASK 集群中的 Deployment 调整副本数（如扩容 menu-backend）。流程固定：只读预检当前副本与就绪数 → 护栏校验 → kubectl scale → 轮询等待新副本 Ready。自动模式默认只扩不减。",
                "supports_auto": true,
                "fields": [
                    {"key": "cluster_id", "label": "ACK / ASK 集群 ID", "type": "cluster", "required": true, "placeholder": "点右侧加载账号集群下拉选择"},
                    {"key": "namespace", "label": "命名空间", "type": "string", "required": true, "default": "default", "placeholder": "default"},
                    {"key": "deployment", "label": "Deployment 名称", "type": "string", "required": true, "default": "menu-backend", "placeholder": "如 menu-backend"},
                    {"key": "target_replicas", "label": "目标副本数（1–200）", "type": "number", "required": true, "default": 8, "min": 1, "max": 200, "placeholder": "如 8"}
                ]
            },
            {
                "id": RB_CLEAN_ID,
                "name": "容器磁盘清理（白名单规则）",
                "short_name": "磁盘清理",
                "risk": "high",
                "risk_label": "高风险（删除容器内文件，仅允许白名单规则）",
                "description": "在指定容器内按预置安全规则清理历史日志/过期临时文件。必须先预检 dry-run（只读 df + find 统计，不删任何文件），确认待清理文件清单后再执行。严禁传入自定义路径或命令。",
                "supports_auto": true,
                "fields": [
                    {"key": "cluster_id", "label": "ACK / ASK 集群 ID", "type": "cluster", "required": true, "placeholder": "点右侧加载账号集群下拉选择"},
                    {"key": "namespace", "label": "命名空间", "type": "string", "required": true, "default": "default", "placeholder": "default"},
                    {"key": "deployment", "label": "Deployment 名称（自动选一个 Running Pod）", "type": "string", "required": false, "default": "menu-backend", "placeholder": "填 deployment 或下方指定 pod"},
                    {"key": "pod", "label": "指定 Pod 名称（可选，优先于 Deployment）", "type": "string", "required": false, "placeholder": "如 menu-backend-xxx"},
                    {"key": "rule", "label": "清理规则（白名单三选一）", "type": "select", "required": true, "default": "varlog_older_7d", "options": [
                        {"value": "varlog_older_7d", "label": "清理 /var/log 下超过 7 天的 .log 文件"},
                        {"value": "varlog_older_1d", "label": "清理 /var/log 下超过 1 天的 .log 文件"},
                        {"value": "tmp_older_7d", "label": "清理 /tmp 下超过 7 天的普通文件"}
                    ]}
                ]
            }
        ]
    })
}

// ── Strict input validation (blocks flag & command injection) ────────────────

fn validate_token(s: &str, label: &str, max_len: usize) -> Result<String, String> {
    let t = s.trim();
    if t.is_empty() {
        return Err(format!("{label} 不能为空"));
    }
    if t.len() > max_len {
        return Err(format!("{label} 长度不能超过 {max_len} 字符"));
    }
    // Must start with alphanumeric, disallow leading '-' (kubectl flag injection)
    let first = t.chars().next().unwrap();
    if !first.is_ascii_alphanumeric() {
        return Err(format!("{label} 必须以字母或数字开头（禁止 '-' 等特殊字符开头）: {t:?}"));
    }
    if !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '/') {
        return Err(format!("{label} 含非法字符（仅允许字母数字及 - _ . /）: {t:?}"));
    }
    // Disallow path traversal segments or double slashes in names
    if t.contains("..") {
        return Err(format!("{label} 不允许包含 '..': {t:?}"));
    }
    Ok(t.to_string())
}

pub struct ScaleParams {
    pub cluster_id: String,
    pub namespace: String,
    pub deployment: String,
    pub target_replicas: i64,
}

pub fn parse_scale_params(args: &Value) -> Result<ScaleParams, String> {
    let cid = args.get("cluster_id").and_then(|v| v.as_str()).unwrap_or("");
    let cluster_id = validate_token(cid, "cluster_id", 64)?;
    if !cluster_id.starts_with('c') {
        return Err("cluster_id 格式不正确（ACK 集群 ID 通常以 c 开头）".into());
    }
    let namespace = validate_token(args.get("namespace").and_then(|v| v.as_str()).unwrap_or("default"), "namespace", 63)?;
    let deployment = validate_token(args.get("deployment").and_then(|v| v.as_str()).unwrap_or(""), "deployment", 100)?;
    let target_replicas = match args.get("target_replicas") {
        Some(Value::Number(n)) => n.as_i64().ok_or("target_replicas 必须为整数")?,
        Some(Value::String(s)) => s.trim().parse::<i64>().map_err(|_| "target_replicas 必须为整数")?,
        _ => return Err("target_replicas 必填（目标副本数 1-200）".into()),
    };
    if !(1..=200).contains(&target_replicas) {
        return Err(format!("target_replicas 必须在 1–200 之间，收到 {target_replicas}"));
    }
    Ok(ScaleParams { cluster_id, namespace, deployment, target_replicas })
}

pub struct CleanParams {
    pub cluster_id: String,
    pub namespace: String,
    pub deployment: Option<String>,
    pub pod: Option<String>,
    pub rule: &'static CleanRule,
}

pub fn parse_clean_params(args: &Value) -> Result<CleanParams, String> {
    let cluster_id = validate_token(args.get("cluster_id").and_then(|v| v.as_str()).unwrap_or(""), "cluster_id", 64)?;
    if !cluster_id.starts_with('c') {
        return Err("cluster_id 格式不正确".into());
    }
    let namespace = validate_token(args.get("namespace").and_then(|v| v.as_str()).unwrap_or("default"), "namespace", 63)?;
    let deployment = match args.get("deployment").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => Some(validate_token(d, "deployment", 100)?),
        None => None,
    };
    let pod = match args.get("pod").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => Some(validate_token(p, "pod", 120)?),
        None => None,
    };
    if pod.is_none() && deployment.is_none() {
        return Err("pod 与 deployment 至少填写一个（用于定位目标容器）".into());
    }
    let rule_id = args.get("rule").and_then(|v| v.as_str()).unwrap_or("varlog_older_7d");
    let rule = find_clean_rule(rule_id).ok_or_else(|| format!("非法清理规则 {rule_id:?}：只允许使用预置的白名单清理规则"))?;
    Ok(CleanParams { cluster_id, namespace, deployment, pod, rule })
}

// ── Auto-authorization guardrails (pure functions, unit-testable) ─────────────

#[derive(Clone, Debug)]
pub struct GuardPolicy {
    pub max_replicas: i64,
    pub max_delta: i64,
    pub cooldown_min: i64,
    pub deny_scale_down: bool,
}

impl Default for GuardPolicy {
    fn default() -> Self {
        Self { max_replicas: 30, max_delta: 10, cooldown_min: 10, deny_scale_down: true }
    }
}

pub fn check_auto_scale_guards(
    policy: &GuardPolicy,
    current: i64,
    target: i64,
    last_success_ts: i64,
    now_sec: i64,
) -> Result<Vec<String>, String> {
    let mut passed = Vec::new();
    if policy.deny_scale_down && target <= current {
        if target == current {
            return Err(format!("自动模式拒绝执行：目标副本数 {target} 与当前 {current} 相同，无变更"));
        }
        return Err(format!("自动模式仅允许扩容（增加副本数），拒绝缩容 {current} → {target}；缩容请在工作台手动确认执行"));
    }
    let delta = target - current;
    if delta <= 0 {
        return Err("自动模式仅允许正向扩容".into());
    }
    if delta > policy.max_delta {
        return Err(format!("超出单次自动扩容增幅上限：本次增加 {delta} 个副本，授权上限为单次最多 +{delta_limit} 个", delta_limit = policy.max_delta));
    }
    if target > policy.max_replicas {
        return Err(format!("超出自动扩容总副本硬上限：目标 {target} > 授权上限 {max} 个", max = policy.max_replicas));
    }
    passed.push(format!("只扩不减校验通过（+{delta}）"));
    passed.push(format!("增幅与总量护栏通过（单次 ≤ +{}，目标 ≤ {}）", policy.max_delta, policy.max_replicas));

    if policy.cooldown_min > 0 && last_success_ts > 0 {
        let elapsed = now_sec - last_success_ts;
        let cooldown_sec = policy.cooldown_min * 60;
        if elapsed < cooldown_sec {
            let remain = (cooldown_sec - elapsed + 59) / 60;
            return Err(format!("自动扩容冷却中：距离上次自动扩容不足 {} 分钟，请约 {remain} 分钟后再试（防振荡保护）", policy.cooldown_min));
        }
    }
    if policy.cooldown_min > 0 {
        passed.push(format!("冷却间隔校验通过（同目标 ≥ {} 分钟）", policy.cooldown_min));
    }
    Ok(passed)
}

/// Target allowlist check: supports exact "ns/deploy" or namespace wildcard "ns/*".
pub fn target_allowed(allowlist: &[String], target_key: &str) -> bool {
    if allowlist.is_empty() {
        return false;
    }
    for entry in allowlist {
        let e = entry.trim();
        if e.is_empty() {
            continue;
        }
        if e == target_key {
            return true;
        }
        if let Some(ns_prefix) = e.strip_suffix("/*") {
            if !ns_prefix.is_empty() && target_key.starts_with(&format!("{ns_prefix}/")) {
                return true;
            }
        }
    }
    false
}

// ── Temporary kubeconfig + safe kubectl subprocess execution ─────────────────

pub struct KubeconfigGuard {
    pub path: PathBuf,
}

impl Drop for KubeconfigGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        // Also clean up redirect files if any remain
        let _ = std::fs::remove_file(self.path.with_extension("out"));
        let _ = std::fs::remove_file(self.path.with_extension("err"));
    }
}

pub fn mask_cluster_id(cid: &str) -> String {
    if cid.chars().count() <= 12 {
        return cid.to_string();
    }
    let head: String = cid.chars().take(6).collect();
    let tail: String = cid.chars().rev().take(4).collect::<String>().chars().rev().collect();
    format!("{head}…{tail}")
}

/// Fetch a short-lived (30m) public kubeconfig via ACK DescribeClusterUserKubeconfig.
pub async fn fetch_kubeconfig(
    client: &AliyunClient,
    region: &str,
    cluster_id: &str,
) -> Result<KubeconfigGuard, String> {
    let mut query = BTreeMap::new();
    query.insert("PrivateIpAddress".to_string(), "false".to_string());
    query.insert("TemporaryDurationMinutes".to_string(), "30".to_string());
    let host = format!("cs.{region}.aliyuncs.com");
    let res = client
        .roa_get(&host, &format!("/k8s/{cluster_id}/user_config"), &query, "2015-12-15")
        .await
        .map_err(|e| format!("获取集群临时连接凭证失败（region={region}）：{e}"))?;
    let conf = res
        .get("config")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("ACK 接口未返回 kubeconfig 内容，返回键: {:?}", res.as_object().map(|o| o.keys().collect::<Vec<_>>())))?;

    let dir = std::env::temp_dir().join("mi-monitor-runbooks");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建临时目录失败: {e}"))?;
    let path = dir.join(format!("kc-{}.yaml", uuid::Uuid::new_v4().simple()));
    {
        let mut f = std::fs::File::create(&path).map_err(|e| format!("写入临时 kubeconfig 失败: {e}"))?;
        f.write_all(conf.as_bytes()).map_err(|e| format!("写入临时 kubeconfig 失败: {e}"))?;
    }
    Ok(KubeconfigGuard { path })
}

/// Run kubectl with arg array (no shell), redirected to temp files, hard timeout kill.
pub async fn run_kubectl(kc: &Path, extra_args: &[String], timeout_secs: u64) -> Result<String, String> {
    let kc = kc.to_path_buf();
    let mut all_args: Vec<String> = vec![
        "--kubeconfig".into(),
        kc.to_string_lossy().to_string(),
        format!("--request-timeout={}s", timeout_secs.saturating_sub(2).max(5)),
    ];
    all_args.extend(extra_args.iter().cloned());

    let out_path = kc.with_extension(format!("out"));
    let err_path = kc.with_extension(format!("err"));

    let handle = tokio::task::spawn_blocking(move || -> Result<(i32, String, String), String> {
        let out_file = std::fs::File::create(&out_path).map_err(|e| format!("创建临时输出文件失败: {e}"))?;
        let err_file = std::fs::File::create(&err_path).map_err(|e| format!("创建临时错误文件失败: {e}"))?;

        let mut child = Command::new("kubectl")
            .args(&all_args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(out_file))
            .stderr(Stdio::from(err_file))
            .spawn()
            .map_err(|e| format!("启动 kubectl 失败（请确认桌面已安装 kubectl）: {e}"))?;

        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        let exit_status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err(format!("kubectl 执行超过 {timeout_secs}s 已强制终止（目标集群 apiserver 可能未开放公网或当前网络不可达）"));
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => break Err(format!("读取子进程状态失败: {e}")),
            }
        };

        let stdout = std::fs::read_to_string(&out_path).unwrap_or_default();
        let stderr = std::fs::read_to_string(&err_path).unwrap_or_default();
        let _ = std::fs::remove_file(&out_path);
        let _ = std::fs::remove_file(&err_path);

        match exit_status {
            Ok(st) => Ok((st.code().unwrap_or(-1), stdout, stderr)),
            Err(e) => Err(e),
        }
    });

    match tokio::time::timeout(Duration::from_secs(timeout_secs + 8), handle).await {
        Ok(Ok(Ok((code, stdout, stderr)))) => {
            if code == 0 {
                Ok(stdout)
            } else {
                let err_msg = stderr.trim();
                let msg = if err_msg.is_empty() { stdout.trim() } else { err_msg };
                Err(format!("kubectl 返回错误码 {code}: {}", msg.chars().take(320).collect::<String>()))
            }
        }
        Ok(Ok(Err(e))) => Err(e),
        Ok(Err(e)) => Err(format!("kubectl 子进程异常退出: {e}")),
        Err(_) => Err(format!("kubectl 执行超时（{}s）", timeout_secs)),
    }
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ── K8s scale Runbook (precheck dry-run + fixed execute) ─────────────────────

struct ScaleState {
    current: i64,
    ready: i64,
    available: i64,
}

fn parse_deploy_state(json_str: &str, expected_name: &str) -> Result<ScaleState, String> {
    let v: Value = serde_json::from_str(json_str).map_err(|e| format!("解析 Deployment JSON 失败: {e}"))?;
    let actual_name = v.get("metadata").and_then(|m| m.get("name")).and_then(|n| n.as_str()).unwrap_or("");
    if actual_name != expected_name {
        return Err(format!("返回的 Deployment 名称（{actual_name}）与请求（{expected_name}）不一致"));
    }
    let spec_r = v.get("spec").and_then(|s| s.get("replicas")).and_then(|r| r.as_i64()).unwrap_or(1);
    let ready = v.get("status").and_then(|s| s.get("readyReplicas")).and_then(|r| r.as_i64()).unwrap_or(0);
    let avail = v.get("status").and_then(|s| s.get("availableReplicas")).and_then(|r| r.as_i64()).unwrap_or(0);
    Ok(ScaleState { current: spec_r, ready, available: avail })
}

async fn fetch_deploy_state(client: &AliyunClient, region: &str, p: &ScaleParams) -> Result<(KubeconfigGuard, ScaleState), String> {
    let kc = fetch_kubeconfig(client, region, &p.cluster_id).await?;
    let out = run_kubectl(
        &kc.path,
        &strings(&["get", "deployment", p.deployment.as_str(), "-n", p.namespace.as_str(), "-o", "json"]),
        18,
    )
    .await
    .map_err(|e| format!("无法读取集群 {} 命名空间 {} 下的 Deployment {}（请确认集群已开放公网 apiserver 访问且当前网络可达，或确认 namespace/名称拼写）：{e}", mask_cluster_id(&p.cluster_id), p.namespace, p.deployment))?;
    let st = parse_deploy_state(&out, &p.deployment)?;
    Ok((kc, st))
}

pub async fn precheck_scale(
    client: &AliyunClient,
    region: &str,
    args: &Value,
    policy: &GuardPolicy,
    last_scale_ts: i64,
    emit_fn: &EmitStep,
) -> Result<Value, String> {
    emit(emit_fn, RB_SCALE_ID, "parse", "running", "校验参数", json!({}));
    let p = parse_scale_params(args)?;
    emit(emit_fn, RB_SCALE_ID, "precheck", "running", "拉取临时只读连接并读取 Deployment 当前状态…", json!({}));
    let (_kc, st) = fetch_deploy_state(client, region, &p).await?;

    let delta = p.target_replicas - st.current;
    let now_sec = chrono::Utc::now().timestamp();
    let auto_guard_res = check_auto_scale_guards(policy, st.current, p.target_replicas, last_scale_ts, now_sec);
    let (auto_ok, auto_msg) = match &auto_guard_res {
        Ok(msgs) => (true, msgs.join("；")),
        Err(e) => (false, e.clone()),
    };

    let mode_note = if delta > 0 {
        format!("将新增 {} 个 Pod（K8s 滚动创建新 Pod 加入后端，已有连接一般不中断）", delta)
    } else if delta < 0 {
        format!("将减少 {} 个 Pod（会终止部分 Pod，自动模式禁止缩容）", -delta)
    } else {
        "目标副本数与当前一致，无需变更".to_string()
    };

    emit(emit_fn, RB_SCALE_ID, "done", "success", "预检完成（未修改任何云端资源）", json!({}));

    Ok(json!({
        "ok": true,
        "runbook_id": RB_SCALE_ID,
        "dry_run": true,
        "modified_cloud": false,
        "summary": format!("Deployment {}/{}：当前 {} 副本（就绪 {}，可用 {}） → 目标 {} 副本（变化 {:+}）", p.namespace, p.deployment, st.current, st.ready, st.available, p.target_replicas, delta),
        "cluster_id_masked": mask_cluster_id(&p.cluster_id),
        "namespace": p.namespace,
        "deployment": p.deployment,
        "current_replicas": st.current,
        "ready_replicas": st.ready,
        "available_replicas": st.available,
        "target_replicas": p.target_replicas,
        "delta": delta,
        "impact_note": mode_note,
        "risk_note": if delta > 0 { "新 Pod 启动期间会短暂增加节点/算力资源消耗。" } else if delta < 0 { "缩容会终止 Pod，可能造成短暂连接重连。" } else { "无副本数变化" },
        "auto_guard": {"allowed": auto_ok, "detail": auto_msg},
        "params": {"cluster_id": p.cluster_id, "namespace": p.namespace, "deployment": p.deployment, "target_replicas": p.target_replicas}
    }))
}

pub async fn execute_scale(
    client: &AliyunClient,
    region: &str,
    args: &Value,
    enforce_auto: bool,
    policy: &GuardPolicy,
    last_scale_ts: i64,
    emit_fn: &EmitStep,
) -> Result<Value, String> {
    let p = parse_scale_params(args)?;
    emit(emit_fn, RB_SCALE_ID, "step1_precheck", "running", "步骤 1/3：读取目标 Deployment 当前副本状态（只读）…", json!({}));
    let (kc, st) = fetch_deploy_state(client, region, &p).await?;

    let now_sec = chrono::Utc::now().timestamp();
    if enforce_auto {
        let passed = check_auto_scale_guards(policy, st.current, p.target_replicas, last_scale_ts, now_sec)
            .map_err(|e| format!("自动扩容护栏拦截，未执行任何变更：{e}"))?;
        emit(emit_fn, RB_SCALE_ID, "step1_precheck", "success", &format!("预检通过且自动护栏放行（{}）", passed.join("、")), json!({"current": st.current, "target": p.target_replicas}));
    } else {
        emit(emit_fn, RB_SCALE_ID, "step1_precheck", "success", &format!("当前 {} 副本（就绪 {}），准备调整为 {} 副本（已获人工确认）", st.current, st.ready, p.target_replicas), json!({"current": st.current, "target": p.target_replicas}));
    }

    if st.current == p.target_replicas {
        return Ok(json!({
            "ok": true, "noop": true, "runbook_id": RB_SCALE_ID, "modified_cloud": false,
            "message": format!("当前副本数已是 {}，无需变更", st.current),
            "before_replicas": st.current, "after_replicas": st.current, "ready_replicas": st.ready,
        }));
    }

    emit(emit_fn, RB_SCALE_ID, "step2_scale", "running", &format!("步骤 2/3：执行固定扩容命令（{} → {} 副本）…", st.current, p.target_replicas), json!({}));
    run_kubectl(
        &kc.path,
        &strings(&["scale", "deployment", p.deployment.as_str(), "-n", p.namespace.as_str(), &format!("--replicas={}", p.target_replicas)]),
        25,
    )
    .await
    .map_err(|e| format!("执行 scale 失败：{e}"))?;
    emit(emit_fn, RB_SCALE_ID, "step2_scale", "success", "scale 指令已下发，开始轮询新副本就绪状态…", json!({}));

    // Step 3: poll readiness up to 90s
    emit(emit_fn, RB_SCALE_ID, "step3_verify", "running", "步骤 3/3：轮询验证新副本 Ready 状态（最长 90 秒）…", json!({}));
    let poll_start = Instant::now();
    let mut last_ready = st.ready;
    let mut last_updated = 0i64;
    loop {
        tokio::time::sleep(Duration::from_secs(4)).await;
        if let Ok(out) = run_kubectl(
            &kc.path,
            &strings(&["get", "deployment", p.deployment.as_str(), "-n", p.namespace.as_str(), "-o", "json"]),
            15,
        ).await {
            if let Ok(v) = serde_json::from_str::<Value>(&out) {
                let ready = v.get("status").and_then(|s| s.get("readyReplicas")).and_then(|r| r.as_i64()).unwrap_or(0);
                let updated = v.get("status").and_then(|s| s.get("updatedReplicas")).and_then(|r| r.as_i64()).unwrap_or(0);
                last_ready = ready;
                last_updated = updated;
                let spec_r = v.get("spec").and_then(|s| s.get("replicas")).and_then(|r| r.as_i64()).unwrap_or(p.target_replicas);
                let target_now = spec_r.min(p.target_replicas);
                emit(emit_fn, RB_SCALE_ID, "step3_verify", "running", &format!("就绪副本 {ready}/{target_now}（已更新 {updated}）…"), json!({"ready": ready, "target": p.target_replicas}));
                if spec_r == p.target_replicas && ready >= p.target_replicas {
                    let waited = poll_start.elapsed().as_secs();
                    emit(emit_fn, RB_SCALE_ID, "done", "success", &format!("扩容完成：{} → {} 副本全部就绪（耗时 {}s）", st.current, p.target_replicas, waited), json!({}));
                    return Ok(json!({
                        "ok": true, "noop": false, "runbook_id": RB_SCALE_ID, "modified_cloud": true,
                        "message": format!("{} 副本调整完成：{} → {}，当前就绪 {ready}", p.deployment, st.current, p.target_replicas),
                        "before_replicas": st.current, "after_replicas": p.target_replicas, "ready_replicas": ready,
                        "waited_secs": waited,
                        "cluster_id_masked": mask_cluster_id(&p.cluster_id),
                        "namespace": p.namespace, "deployment": p.deployment,
                    }));
                }
            }
        }
        if poll_start.elapsed().as_secs() >= 90 {
            emit(emit_fn, RB_SCALE_ID, "done", "warning", "副本已下发但未在 90s 内全部就绪", json!({}));
            return Err(format!(
                "scale 已下发（{} → {}），但 90 秒内副本未全部 Ready（当前 ready={last_ready}, updated={last_updated}）。请到集群查看 Pod 启动事件（如资源库存/镜像拉取）。",
                st.current, p.target_replicas
            ));
        }
    }
}

// ── K8s container disk check / clean Runbook (whitelisted rules only) ────────

async fn resolve_pod_name(kc: &Path, p: &CleanParams) -> Result<String, String> {
    if let Some(pod) = &p.pod {
        return Ok(pod.clone());
    }
    let deploy = p.deployment.as_deref().unwrap_or("");
    let prefix = format!("{deploy}-");
    let out = run_kubectl(
        kc,
        &strings(&["get", "pods", "-n", p.namespace.as_str(), "--field-selector=status.phase=Running", "-o", "json"]),
        20,
    )
    .await
    .map_err(|e| format!("查询命名空间 {} 运行中 Pod 失败: {e}", p.namespace))?;
    let v: Value = serde_json::from_str(&out).map_err(|e| format!("解析 Pod 列表失败: {e}"))?;
    let mut candidates: Vec<String> = Vec::new();
    if let Some(items) = v.get("items").and_then(|i| i.as_array()) {
        for it in items {
            let name = it.get("metadata").and_then(|m| m.get("name")).and_then(|n| n.as_str()).unwrap_or("");
            // Match exact label app=deploy or pod name prefix deploy-
            let label_match = it.get("metadata").and_then(|m| m.get("labels"))
                .and_then(|l| l.get("app"))
                .and_then(|a| a.as_str()) == Some(deploy);
            if (name.starts_with(&prefix) || label_match) && !name.is_empty() {
                candidates.push(name.to_string());
            }
        }
    }
    candidates.sort();
    candidates.into_iter().next().ok_or_else(|| format!("在命名空间 {} 下未找到 Deployment {} 对应的 Running Pod（若 Deployment 名正确，请确认其处于运行中）", p.namespace, deploy))
}

struct DiskInspect {
    used_percent: u32,
    file_summary: String,
}

fn parse_df_root_percent(df_out: &str) -> Option<u32> {
    // Prefer the row mounted on "/" (exact last token "/")
    for line in df_out.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 6 {
            let pct_col = cols[cols.len() - 2];
            let mount = cols[cols.len() - 1];
            if mount == "/" {
                if let Some(pct_str) = pct_col.strip_suffix('%') {
                    if let Ok(n) = pct_str.parse::<u32>() {
                        return Some(n);
                    }
                }
            }
        }
    }
    // Fallback: overlay row
    for line in df_out.lines() {
        if line.starts_with("overlay ") {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 5 {
                if let Some(pct_str) = cols[4].strip_suffix('%') {
                    if let Ok(n) = pct_str.parse::<u32>() {
                        return Some(n);
                    }
                }
            }
        }
    }
    None
}

/// Fixed command strings built ONLY from hardcoded CleanRule constants (zero user input).
fn find_dry_run_cmd(rule: &CleanRule) -> String {
    // Hardcoded dir/pattern/days from CLEAN_RULES constants; list at most 201 paths for preview.
    format!("find {} -type f -name '{}' -mtime +{} 2>/dev/null | head -n 201", rule.dir, rule.pattern, rule.days)
}

fn find_clean_cmd(rule: &CleanRule) -> String {
    format!("find {} -type f -name '{}' -mtime +{} -delete 2>/dev/null || true", rule.dir, rule.pattern, rule.days)
}

async fn inspect_pod_disk(kc: &Path, namespace: &str, pod: &str, rule: &CleanRule) -> Result<(DiskInspect, Vec<String>), String> {
    let df_out = run_kubectl(
        kc,
        &strings(&["exec", pod, "-n", namespace, "--", "df", "-h"]),
        25,
    )
    .await
    .map_err(|e| format!("执行只读 df 预检失败（kubectl exec 通道不可用或容器已退出）: {e}"))?;
    let used_percent = parse_df_root_percent(&df_out).unwrap_or(0);

    let find_out = run_kubectl(
        kc,
        &strings(&["exec", pod, "-n", namespace, "--", "sh", "-c", &find_dry_run_cmd(rule)]),
        30,
    )
    .await
    .map_err(|e| format!("执行只读 dry-run find 预检失败: {e}"))?;

    let files: Vec<String> = find_out.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    let summary = df_out.lines().take(4).collect::<Vec<_>>().join(" | ");
    Ok((DiskInspect { used_percent, file_summary: summary }, files))
}

pub async fn precheck_clean(
    client: &AliyunClient,
    region: &str,
    args: &Value,
    emit_fn: &EmitStep,
) -> Result<Value, String> {
    let p = parse_clean_params(args)?;
    emit(emit_fn, RB_CLEAN_ID, "precheck", "running", "预检磁盘使用率并 dry-run 扫描待清理文件（纯只读）…", json!({}));
    let kc = fetch_kubeconfig(client, region, &p.cluster_id).await?;
    let pod = resolve_pod_name(&kc.path, &p).await?;
    let (insp, files) = inspect_pod_disk(&kc.path, &p.namespace, &pod, p.rule).await?;

    let over_cap = files.len() > 200;
    let count_label = if over_cap { "超过 200".to_string() } else { files.len().to_string() };
    let samples: Vec<String> = files.iter().take(10).cloned().collect();

    emit(emit_fn, RB_CLEAN_ID, "done", "success", "磁盘 dry-run 预检完成（未删除任何文件）", json!({}));
    Ok(json!({
        "ok": true,
        "runbook_id": RB_CLEAN_ID,
        "dry_run": true,
        "modified_cloud": false,
        "deleted_files": 0,
        "cluster_id_masked": mask_cluster_id(&p.cluster_id),
        "namespace": p.namespace,
        "pod": pod,
        "rule": p.rule.id,
        "rule_label": p.rule.label,
        "disk_used_percent": insp.used_percent,
        "matched_files_count": files.len(),
        "matched_files_label": count_label,
        "exceeds_auto_limit_200": over_cap,
        "sample_paths": samples,
        "disk_summary": insp.file_summary,
        "auto_guard": {
            "allowed": insp.used_percent >= 80 && !over_cap,
            "detail": if insp.used_percent >= 80 && !over_cap {
                "满足自动清理条件（水位 ≥80% 且单次文件数 ≤200）".to_string()
            } else {
                format!("自动清理需磁盘使用率 ≥80%（当前 {}%）且待删文件数 ≤200", insp.used_percent)
            }
        },
        "summary": format!("容器 {}/{} 根盘使用率 {}%；按规则「{}」扫描到 {} 个待清理文件（下方预览前 {} 个）", p.namespace, pod, insp.used_percent, p.rule.label, count_label, samples.len()),
        "params": {
            "cluster_id": p.cluster_id, "namespace": p.namespace,
            "pod": pod, "rule": p.rule.id
        }
    }))
}

pub async fn execute_clean(
    client: &AliyunClient,
    region: &str,
    args: &Value,
    enforce_auto: bool,
    emit_fn: &EmitStep,
) -> Result<Value, String> {
    let p = parse_clean_params(args)?;
    emit(emit_fn, RB_CLEAN_ID, "step1_precheck", "running", "步骤 1/3：执行前只读预检磁盘水位与待删文件列表…", json!({}));
    let kc = fetch_kubeconfig(client, region, &p.cluster_id).await?;
    let pod = resolve_pod_name(&kc.path, &p).await?;
    let (before, files) = inspect_pod_disk(&kc.path, &p.namespace, &pod, p.rule).await?;
    let before_pct = before.used_percent;

    if enforce_auto {
        if before_pct < 80 {
            return Err(format!("自动磁盘清理护栏拦截：当前根盘使用率 {before_pct}% 低于阈值 80%，未执行清理；如确需清理请在界面人工确认"));
        }
        if files.len() > 200 {
            return Err(format!("自动磁盘清理护栏拦截：待删文件 {} 个超过单次自动上限 200，未执行清理，请人工分批确认", files.len()));
        }
        emit(emit_fn, RB_CLEAN_ID, "step1_precheck", "success", &format!("自动护栏放行（水位 {before_pct}% ≥ 80%，待删 {} 个 ≤ 200）", files.len()), json!({}));
    } else {
        emit(emit_fn, RB_CLEAN_ID, "step1_precheck", "success", &format!("当前磁盘使用率 {before_pct}%，待清理文件 {} 个（已获人工确认）", files.len()), json!({}));
    }

    if files.is_empty() {
        emit(emit_fn, RB_CLEAN_ID, "done", "success", "无符合条件的文件，未执行删除", json!({}));
        return Ok(json!({
            "ok": true, "noop": true, "runbook_id": RB_CLEAN_ID, "modified_cloud": false,
            "message": format!("按规则「{}」未扫描到符合条件的文件，未执行任何删除", p.rule.label),
            "disk_used_before": before_pct, "disk_used_after": before_pct, "deleted_files": 0,
        }));
    }

    emit(emit_fn, RB_CLEAN_ID, "step2_clean", "running", &format!("步骤 2/3：按白名单规则清理 {} 个文件…", files.len()), json!({}));
    run_kubectl(
        &kc.path,
        &strings(&["exec", pod.as_str(), "-n", p.namespace.as_str(), "--", "sh", "-c", &find_clean_cmd(p.rule)]),
        45,
    )
    .await
    .map_err(|e| format!("执行白名单清理失败：{e}"))?;
    emit(emit_fn, RB_CLEAN_ID, "step2_clean", "success", "清理命令执行完成，复查磁盘使用率…", json!({}));

    emit(emit_fn, RB_CLEAN_ID, "step3_verify", "running", "步骤 3/3：复查清理后磁盘水位…", json!({}));
    let (after, remain) = inspect_pod_disk(&kc.path, &p.namespace, &pod, p.rule).await?;
    let after_pct = after.used_percent;

    emit(emit_fn, RB_CLEAN_ID, "done", "success", &format!("磁盘清理完成：使用率 {}% → {}%", before_pct, after_pct), json!({}));
    Ok(json!({
        "ok": true, "noop": false, "runbook_id": RB_CLEAN_ID, "modified_cloud": true,
        "message": format!("容器 {} 磁盘清理完成（规则：{}），根盘使用率 {}% → {}%，剩余匹配文件 {} 个", pod, p.rule.label, before_pct, after_pct, remain.len()),
        "pod": pod, "namespace": p.namespace, "rule": p.rule.label,
        "disk_used_before": before_pct, "disk_used_after": after_pct,
        "deleted_files_estimate": files.len().saturating_sub(remain.len()),
        "remaining_matched": remain.len(),
    }))
}

// ── Cluster listing (read-only, deduplicated) ────────────────────────────────

pub async fn list_clusters(client: &AliyunClient, region: &str) -> Result<Value, String> {
    let host = format!("cs.{region}.aliyuncs.com");
    let res = client.roa_get(&host, "/api/v1/clusters", &BTreeMap::new(), "2015-12-15").await?;
    let arr = res.as_array().cloned().or_else(|| res.get("clusters").and_then(|c| c.as_array()).cloned()).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for c in arr {
        let cid = s_of(&c, "cluster_id");
        if cid.is_empty() || !seen.insert(cid.clone()) {
            continue;
        }
        out.push(json!({
            "cluster_id": cid,
            "cluster_id_masked": mask_cluster_id(&cid),
            "name": s_of(&c, "name"),
            "region_id": s_of(&c, "region_id"),
            "state": s_of(&c, "state"),
            "profile": s_of(&c, "profile"),
        }));
    }
    Ok(json!({"count": out.len(), "clusters": out}))
}

fn s_of(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_injection_and_invalid_tokens_rejected() {
        assert!(parse_scale_params(&json!({"cluster_id":"c123","namespace":"default","deployment":"--replicas=99","target_replicas":8})).is_err());
        assert!(parse_scale_params(&json!({"cluster_id":"c123","namespace":"-n kube-system","deployment":"menu-backend","target_replicas":8})).is_err());
        assert!(parse_scale_params(&json!({"cluster_id":"c123","namespace":"default","deployment":"menu-backend","target_replicas":0})).is_err());
        assert!(parse_scale_params(&json!({"cluster_id":"c123","namespace":"default","deployment":"menu-backend","target_replicas":500})).is_err());
        let ok = parse_scale_params(&json!({"cluster_id":"c080cacf123","namespace":"default","deployment":"menu-backend","target_replicas":8})).unwrap();
        assert_eq!(ok.deployment, "menu-backend");
        assert_eq!(ok.target_replicas, 8);

        assert!(parse_clean_params(&json!({"cluster_id":"c123","namespace":"default","deployment":"menu-backend","rule":"custom_shell"})).is_err());
        assert!(parse_clean_params(&json!({"cluster_id":"c123","namespace":"default"})).is_err());
        let cok = parse_clean_params(&json!({"cluster_id":"c123","namespace":"default","deployment":"menu-backend","rule":"varlog_older_7d"})).unwrap();
        assert_eq!(cok.rule.dir, "/var/log");
    }

    #[test]
    fn auto_scale_guards_enforced() {
        let pol = GuardPolicy { max_replicas: 30, max_delta: 10, cooldown_min: 10, deny_scale_down: true };
        // Scale down blocked in auto
        assert!(check_auto_scale_guards(&pol, 10, 5, 0, 1_000_000).is_err());
        // Too large delta blocked
        assert!(check_auto_scale_guards(&pol, 6, 20, 0, 1_000_000).is_err());
        // Over max replicas blocked
        let pol2 = GuardPolicy { max_replicas: 12, ..pol.clone() };
        assert!(check_auto_scale_guards(&pol2, 10, 20, 0, 1_000_000).is_err());
        // Cooldown blocked
        let now = 1_000_000;
        assert!(check_auto_scale_guards(&pol, 6, 8, now - 120, now).is_err());
        // Valid scale up passes
        let ok = check_auto_scale_guards(&pol, 6, 10, now - 3600, now);
        assert!(ok.is_ok());
        assert_eq!(ok.unwrap().len(), 3);
    }

    #[test]
    fn target_allowlist_matching() {
        assert!(!target_allowed(&[], "default/menu-backend"));
        let list = vec!["default/menu-backend".to_string(), "uat-ns/*".to_string()];
        assert!(target_allowed(&list, "default/menu-backend"));
        assert!(!target_allowed(&list, "default/order-service"));
        assert!(target_allowed(&list, "uat-ns/menu-backend"));
        assert!(!target_allowed(&list, "default2/menu-backend"));
    }

    #[test]
    fn clean_commands_only_from_constants() {
        let r = find_clean_rule("varlog_older_7d").unwrap();
        assert_eq!(find_dry_run_cmd(r), "find /var/log -type f -name '*.log' -mtime +7 2>/dev/null | head -n 201");
        assert!(find_clean_cmd(r).contains("-delete"));
        assert_eq!(parse_df_root_percent("Filesystem Size Used Avail Use% Mounted on\noverlay 30G 4.9G 24G 18% /\ntmpfs 64M 0 64M 0% /dev\n"), Some(18));
    }
}