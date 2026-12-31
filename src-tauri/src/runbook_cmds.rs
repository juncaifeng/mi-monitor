//! Tauri command & Agent tool glue for deterministic Runbooks (auth, audit, events).

use crate::aliyun::AliyunClient;
use crate::config::{self, AppConfig};
use crate::runbooks::{self, EmitStep, GuardPolicy};
use crate::state::AppState;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager, State};

fn exec_store() -> &'static Mutex<HashMap<String, Value>> {
    static STORE: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_store() -> std::sync::MutexGuard<'static, HashMap<String, Value>> {
    exec_store().lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ts() -> i64 {
    chrono::Utc::now().timestamp()
}

fn guard_policy_from(cfg: &AppConfig) -> GuardPolicy {
    GuardPolicy {
        max_replicas: cfg.runbook_scale_max_replicas.clamp(2, 200),
        max_delta: cfg.runbook_scale_max_delta.clamp(1, 50),
        cooldown_min: cfg.runbook_scale_cooldown_min.clamp(1, 120),
        deny_scale_down: true, // hard-locked for auto mode
    }
}

fn runbooks_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("runbooks");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 runbooks 数据目录失败: {e}"))?;
    Ok(dir)
}

fn cooldown_key(cluster_id: &str, ns: &str, deploy: &str) -> String {
    format!("{cluster_id}:{ns}/{deploy}")
}

fn read_last_scale_ts(app: &AppHandle, cluster_id: &str, ns: &str, deploy: &str) -> i64 {
    let Ok(dir) = runbooks_dir(app) else { return 0 };
    let p = dir.join("state.json");
    let Ok(txt) = std::fs::read_to_string(p) else { return 0 };
    let Ok(v) = serde_json::from_str::<Value>(&txt) else { return 0 };
    let key = cooldown_key(cluster_id, ns, deploy);
    v.get(&key).and_then(|x| x.as_i64()).unwrap_or(0)
}

fn write_last_scale_ts(app: &AppHandle, cluster_id: &str, ns: &str, deploy: &str, ts: i64) {
    if let Ok(dir) = runbooks_dir(app) {
        let p = dir.join("state.json");
        let mut map: Map<String, Value> = std::fs::read_to_string(&p)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        map.insert(cooldown_key(cluster_id, ns, deploy), json!(ts));
        if let Ok(s) = serde_json::to_string_pretty(&Value::Object(map)) {
            let _ = std::fs::write(p, s);
        }
    }
}

fn append_audit(app: &AppHandle, mode: &str, runbook_id: &str, target_summary: &str, ok: bool, detail: &str) {
    if let Ok(dir) = runbooks_dir(app) {
        let p = dir.join("audit.jsonl");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let rec = json!({
                "ts": now_ts(),
                "mode": mode,
                "runbook_id": runbook_id,
                "target": target_summary,
                "ok": ok,
                "detail": detail.chars().take(500).collect::<String>(),
            });
            let line = serde_json::to_string(&rec).unwrap_or_default();
            let _ = writeln!(f, "{line}");
        }
    }
}

fn build_client(state: &AppState) -> Result<(AliyunClient, String), String> {
    let cfg = state.config.read().unwrap().clone();
    if cfg.ak.is_empty() || cfg.sk.is_empty() {
        return Err("尚未配置阿里云 AK/SK，请先配置凭证".into());
    }
    Ok((AliyunClient::new(state.http.clone(), cfg.ak, cfg.sk), cfg.region))
}

fn auth_status_json(cfg: &AppConfig) -> Value {
    let now = now_ts();
    let active = cfg.runbook_auto_enabled && cfg.runbook_auto_expire_at > now;
    let seconds_left = if active { (cfg.runbook_auto_expire_at - now).max(0) } else { 0 };
    json!({
        "enabled": cfg.runbook_auto_enabled,
        "active": active,
        "expired": cfg.runbook_auto_enabled && cfg.runbook_auto_expire_at <= now,
        "expire_at": cfg.runbook_auto_expire_at,
        "seconds_left": seconds_left,
        "auto_ids": cfg.runbook_auto_ids,
        "auto_targets": cfg.runbook_auto_targets,
        "max_replicas": cfg.runbook_scale_max_replicas,
        "max_delta": cfg.runbook_scale_max_delta,
        "cooldown_min": cfg.runbook_scale_cooldown_min,
        "deny_scale_down": true,
        "server_now": now,
    })
}

#[tauri::command]
pub fn list_runbooks() -> Value {
    runbooks::catalog()
}

#[tauri::command]
pub async fn runbook_list_clusters(state: State<'_, AppState>, region: Option<String>) -> Result<Value, String> {
    let (client, default_region) = build_client(&state)?;
    let reg = region.filter(|r| !r.trim().is_empty()).unwrap_or(default_region);
    runbooks::list_clusters(&client, &reg).await
}

#[tauri::command(rename_all = "camelCase")]
pub async fn runbook_precheck(state: State<'_, AppState>, runbook_id: String, params: Value) -> Result<Value, String> {
    let (client, default_region) = build_client(&state)?;
    let region = params.get("region").and_then(|v| v.as_str()).filter(|r| !r.trim().is_empty()).unwrap_or(&default_region).to_string();
    let cfg = state.config.read().unwrap().clone();
    let policy = guard_policy_from(&cfg);
    match runbook_id.as_str() {
        runbooks::RB_SCALE_ID => {
            runbooks::precheck_scale(&client, &region, &params, &policy, 0, &runbooks::noop_emit()).await
        }
        runbooks::RB_CLEAN_ID => {
            runbooks::precheck_clean(&client, &region, &params, &runbooks::noop_emit()).await
        }
        other => Err(format!("未知 Runbook: {other}")),
    }
}

#[tauri::command(rename_all = "camelCase")]
pub async fn runbook_execute(
    app: AppHandle,
    state: State<'_, AppState>,
    exec_id: String,
    runbook_id: String,
    params: Value,
    confirm: bool,
) -> Result<Value, String> {
    if !confirm {
        return Err("缺少人工确认（confirm=true），拒绝执行运维变更".into());
    }
    execute_manual_common(app, state, exec_id, runbook_id, params).await
}

async fn execute_manual_common(
    app: AppHandle,
    state: State<'_, AppState>,
    exec_id: String,
    runbook_id: String,
    params: Value,
) -> Result<Value, String> {
    let (client, default_region) = build_client(&state)?;
    let region = params.get("region").and_then(|v| v.as_str()).filter(|r| !r.trim().is_empty()).unwrap_or(&default_region).to_string();
    let cfg = state.config.read().unwrap().clone();
    let policy = guard_policy_from(&cfg);

    let start = InstantGuard::now();
    {
        let mut store = lock_store();
        store.insert(exec_id.clone(), json!({"status": "running", "runbook_id": runbook_id, "steps": [], "result": Value::Null}));
    }

    let steps_arc = std::sync::Arc::new(Mutex::new(Vec::<Value>::new()));
    let steps_for_emit = std::sync::Arc::clone(&steps_arc);
    let app_for_emit = app.clone();
    let exec_for_emit = exec_id.clone();
    let emit_fn: EmitStep = std::sync::Arc::new(move |mut ev: Value| {
        if let Some(obj) = ev.as_object_mut() {
            obj.insert("exec_id".into(), json!(exec_for_emit));
        }
        if let Ok(mut s) = steps_for_emit.lock() {
            s.push(ev.clone());
        }
        let _ = app_for_emit.emit("runbook-event", ev);
    });

    let res: Result<Value, String> = match runbook_id.as_str() {
        runbooks::RB_SCALE_ID => {
            let last_ts = read_last_scale_ts_for_params(&app, &params);
            runbooks::execute_scale(&client, &region, &params, false, &policy, last_ts, &emit_fn).await
        }
        runbooks::RB_CLEAN_ID => {
            runbooks::execute_clean(&client, &region, &params, false, &emit_fn).await
        }
        other => Err(format!("未知 Runbook: {other}")),
    };

    let duration_ms = start.elapsed_ms();
    match &res {
        Ok(v) => {
            if runbook_id == runbooks::RB_SCALE_ID {
                record_scale_ts_after_success(&app, &params);
            }
            let summary = v.get("message").or_else(|| v.get("summary")).and_then(|s| s.as_str()).unwrap_or("执行完成").to_string();
            let target = target_label(&runbook_id, &params);
            append_audit(&app, "manual", &runbook_id, &target, true, &summary);
            let mut store = lock_store();
            store.insert(exec_id.clone(), json!({"status": "done", "ok": true, "runbook_id": runbook_id, "steps": steps_arc.lock().map(|s| s.clone()).unwrap_or_default(), "result": v}));
        }
        Err(e) => {
            let target = target_label(&runbook_id, &params);
            append_audit(&app, "manual", &runbook_id, &target, false, e);
            let mut store = lock_store();
            store.insert(exec_id.clone(), json!({"status": "error", "ok": false, "runbook_id": runbook_id, "steps": steps_arc.lock().map(|s| s.clone()).unwrap_or_default(), "error": e}));
        }
    }
    let _ = duration_ms;

    res
}

struct InstantGuard(std::time::Instant);
impl InstantGuard {
    fn now() -> Self { Self(std::time::Instant::now()) }
    fn elapsed_ms(&self) -> u64 { self.0.elapsed().as_millis() as u64 }
}

fn target_label(runbook_id: &str, params: &Value) -> String {
    if runbook_id == runbooks::RB_SCALE_ID {
        format!("{}/{}", params.get("namespace").and_then(|v| v.as_str()).unwrap_or("default"), params.get("deployment").and_then(|v| v.as_str()).unwrap_or(""))
    } else {
        format!("{}:{}", params.get("namespace").and_then(|v| v.as_str()).unwrap_or("default"), params.get("deployment").or_else(|| params.get("pod")).and_then(|v| v.as_str()).unwrap_or(""))
    }
}

fn read_last_scale_ts_for_params(app: &AppHandle, params: &Value) -> i64 {
    let cid = params.get("cluster_id").and_then(|v| v.as_str()).unwrap_or("");
    let ns = params.get("namespace").and_then(|v| v.as_str()).unwrap_or("default");
    let dep = params.get("deployment").and_then(|v| v.as_str()).unwrap_or("");
    if cid.is_empty() || dep.is_empty() { return 0; }
    read_last_scale_ts(app, cid, ns, dep)
}

fn record_scale_ts_after_success(app: &AppHandle, params: &Value) {
    let cid = params.get("cluster_id").and_then(|v| v.as_str()).unwrap_or("");
    let ns = params.get("namespace").and_then(|v| v.as_str()).unwrap_or("default");
    let dep = params.get("deployment").and_then(|v| v.as_str()).unwrap_or("");
    if !cid.is_empty() && !dep.is_empty() {
        write_last_scale_ts(app, cid, ns, dep, now_ts());
    }
}

#[tauri::command(rename_all = "camelCase")]
pub fn runbook_exec_status(exec_id: String) -> Value {
    let store = lock_store();
    store.get(&exec_id).cloned().unwrap_or_else(|| json!({"status": "unknown"}))
}

#[tauri::command]
pub fn runbook_get_auth(state: State<'_, AppState>) -> Value {
    let cfg = state.config.read().unwrap().clone();
    auth_status_json(&cfg)
}

#[tauri::command(rename_all = "camelCase")]
pub fn runbook_set_auth(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
    minutes: Option<i64>,
    auto_ids: Vec<String>,
    auto_targets: Vec<String>,
    max_replicas: Option<i64>,
    max_delta: Option<i64>,
    cooldown_min: Option<i64>,
) -> Result<Value, String> {
    for id in &auto_ids {
        if id != runbooks::RB_SCALE_ID && id != runbooks::RB_CLEAN_ID {
            return Err(format!("不支持的自动执行 Runbook ID: {id}"));
        }
    }
    let clean_targets: Vec<String> = auto_targets
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(50)
        .collect();
    for t in &clean_targets {
        let ok_chars = t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '/' || c == '*');
        if !ok_chars || t.contains("..") || !t.contains('/') {
            return Err(format!("目标白名单格式不正确: {t:?}（应为 namespace/deployment 或 namespace/*）"));
        }
    }

    let mut cfg = state.config.read().unwrap().clone();
    if enabled {
        if auto_ids.is_empty() {
            return Err("开启自动授权前请至少勾选 1 个允许 Agent 自动执行的 Runbook".into());
        }
        if clean_targets.is_empty() {
            return Err("开启自动授权前请填写至少 1 个允许操作的目标（例如 default/menu-backend 或 default/*）".into());
        }
        let mins = minutes.unwrap_or(30).clamp(5, 120);
        cfg.runbook_auto_enabled = true;
        cfg.runbook_auto_expire_at = now_ts() + mins * 60;
    } else {
        cfg.runbook_auto_enabled = false;
        cfg.runbook_auto_expire_at = 0;
    }
    cfg.runbook_auto_ids = auto_ids;
    cfg.runbook_auto_targets = clean_targets;
    cfg.runbook_scale_max_replicas = max_replicas.unwrap_or(cfg.runbook_scale_max_replicas).clamp(2, 200);
    cfg.runbook_scale_max_delta = max_delta.unwrap_or(cfg.runbook_scale_max_delta).clamp(1, 50);
    cfg.runbook_scale_cooldown_min = cooldown_min.unwrap_or(cfg.runbook_scale_cooldown_min).clamp(1, 120);
    cfg.runbook_scale_deny_scale_down = true;

    config::save(&app, &cfg)?;
    *state.config.write().unwrap() = cfg.clone();
    append_audit(&app, "config", "runbook.auth", "auth-policy", enabled, if enabled { "User updated auto-exec authorization" } else { "User revoked auto-exec authorization" });
    Ok(auth_status_json(&cfg))
}

fn agent_target_allowed(cfg: &AppConfig, runbook_id: &str, params: &Value) -> (bool, String) {
    let ns = params.get("namespace").and_then(|v| v.as_str()).unwrap_or("default");
    let key = if runbook_id == runbooks::RB_SCALE_ID {
        let dep = params.get("deployment").and_then(|v| v.as_str()).unwrap_or("");
        format!("{ns}/{dep}")
    } else if let Some(dep) = params.get("deployment").and_then(|v| v.as_str()).filter(|d| !d.trim().is_empty()) {
        format!("{ns}/{dep}")
    } else {
        let pod = params.get("pod").and_then(|v| v.as_str()).unwrap_or("");
        format!("{ns}/{pod}")
    };

    let mut ok = runbooks::target_allowed(&cfg.runbook_auto_targets, &key);
    // For clean by pod name, also allow if pod matches an allowlisted deployment prefix (ns/dep -> pod starts with dep-)
    if !ok && runbook_id == runbooks::RB_CLEAN_ID {
        if let Some(pod) = params.get("pod").and_then(|v| v.as_str()).filter(|p| !p.is_empty()) {
            for entry in &cfg.runbook_auto_targets {
                if let Some(dep_part) = entry.strip_prefix(&format!("{ns}/")) {
                    if !dep_part.is_empty() && dep_part != "*" && pod.starts_with(&format!("{dep_part}-")) {
                        ok = true;
                        break;
                    }
                }
            }
        }
    }
    (ok, key)
}

/// Entry point called by the built-in Agent's tool dispatcher.
/// Never trusts a model-supplied "confirm" flag: only checks persisted authorization + code guardrails.
pub async fn run_agent_tool(
    app: &AppHandle,
    client: &AliyunClient,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    // Read live config so toggling authorization mid-conversation takes effect immediately
    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    let policy = guard_policy_from(&cfg);

    if name == "list_runbooks" {
        let mut cat = runbooks::catalog();
        if let Some(obj) = cat.as_object_mut() {
            obj.insert("auto_auth".into(), auth_status_json(&cfg));
        }
        return Ok(cat);
    }

    if name != "execute_runbook" {
        return Err(format!("非 Runbook 工具: {name}"));
    }

    let runbook_id = args.get("runbook_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    // Accept params either nested under "params" or flattened at top level (minus runbook_id)
    let mut params = args.get("params").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    for (k, v) in args.as_object().into_iter().flat_map(|m| m.iter()) {
        if k != "runbook_id" && k != "params" && k != "confirm" && !params.contains_key(k) {
            // Ignore model trying to pass confirm or unknown control keys silently only for known field keys
            params.insert(k.clone(), v.clone());
        }
    }
    params.remove("confirm");

    let region = params.get("region").and_then(|v| v.as_str()).filter(|r| !r.trim().is_empty()).unwrap_or(&cfg.region).to_string();
    let (id_allowed, target_ok, target_key) = {
        let id_ok = cfg.runbook_auto_ids.iter().any(|x| x == &runbook_id);
        let (t_ok, t_key) = agent_target_allowed(&cfg, &runbook_id, &Value::Object(params.clone()));
        (id_ok, t_ok, t_key)
    };
    let auth_active = cfg.runbook_auto_enabled && cfg.runbook_auto_expire_at > now_ts();

    let authorized = auth_active && id_allowed && target_ok;

    if !authorized {
        // Never execute write actions; run read-only precheck and surface a UI suggestion card instead.
        let mut reasons: Vec<String> = Vec::new();
        if !cfg.runbook_auto_enabled || !auth_active {
            reasons.push("未开启自动执行授权或授权已到期".to_string());
        }
        if !id_allowed {
            reasons.push("该 Runbook 未在授权自动执行的动作白名单内".to_string());
        }
        if !target_ok {
            reasons.push(format!("目标 {target_key} 未在授权的目标白名单内"));
        }
        let reason = reasons.join("；");

        let precheck = match runbook_id.as_str() {
            runbooks::RB_SCALE_ID => {
                let last_ts = read_last_scale_ts_for_params(app, &Value::Object(params.clone()));
                runbooks::precheck_scale(client, &region, &Value::Object(params.clone()), &policy, last_ts, &runbooks::noop_emit()).await?
            }
            runbooks::RB_CLEAN_ID => {
                runbooks::precheck_clean(client, &region, &Value::Object(params.clone()), &runbooks::noop_emit()).await?
            }
            other => return Err(format!("未知 Runbook: {other}（支持 {} 和 {}）", runbooks::RB_SCALE_ID, runbooks::RB_CLEAN_ID)),
        };

        let _ = app.emit("runbook-suggest", json!({
            "runbook_id": runbook_id,
            "params": params,
            "precheck": precheck,
            "reason": reason,
        }));
        append_audit(app, "suggest_only", &runbook_id, &target_label(&runbook_id, &Value::Object(params.clone())), false, &format!("未授权自动执行，已推送预检卡片待人工确认: {reason}"));

        return Ok(json!({
            "executed": false,
            "needs_manual_confirmation": true,
            "reason": reason,
            "precheck": precheck,
            "message_for_agent": "本次未执行任何变更（需用户确认）。已自动完成只读预检并将参数方案推送到前端确认弹窗。请在回复中向用户汇报预检结果，并提示用户在弹出的操作确认卡片中核对后点击「确认执行」。",
        }));
    }

    // Authorized: run deterministic executor with hard guardrails (enforce_auto = true)
    let exec_id = format!("rb-{}", uuid::Uuid::new_v4().simple());
    {
        let mut store = lock_store();
        store.insert(exec_id.clone(), json!({"status": "running", "runbook_id": runbook_id, "steps": [], "mode": "auto"}));
    }
    let steps_arc = std::sync::Arc::new(Mutex::new(Vec::<Value>::new()));
    let steps_clone = std::sync::Arc::clone(&steps_arc);
    let app_c = app.clone();
    let eid_c = exec_id.clone();
    let emit_fn: EmitStep = std::sync::Arc::new(move |mut ev: Value| {
        if let Some(obj) = ev.as_object_mut() {
            obj.insert("exec_id".into(), json!(eid_c));
            obj.insert("mode".into(), json!("auto"));
        }
        if let Ok(mut s) = steps_clone.lock() {
            s.push(ev.clone());
        }
        let _ = app_c.emit("runbook-event", ev);
    });

    let exec_res: Result<Value, String> = match runbook_id.as_str() {
        runbooks::RB_SCALE_ID => {
            let last_ts = read_last_scale_ts_for_params(app, &Value::Object(params.clone()));
            runbooks::execute_scale(client, &region, &Value::Object(params.clone()), true, &policy, last_ts, &emit_fn).await
        }
        runbooks::RB_CLEAN_ID => {
            runbooks::execute_clean(client, &region, &Value::Object(params.clone()), true, &emit_fn).await
        }
        other => Err(format!("未知 Runbook: {other}")),
    };

    match &exec_res {
        Ok(v) => {
            if runbook_id == runbooks::RB_SCALE_ID {
                record_scale_ts_after_success(app, &Value::Object(params.clone()));
            }
            let summary = v.get("message").and_then(|s| s.as_str()).unwrap_or("自动执行完成").to_string();
            append_audit(app, "auto", &runbook_id, &target_label(&runbook_id, &Value::Object(params.clone())), true, &summary);
            let mut store = lock_store();
            store.insert(exec_id.clone(), json!({"status": "done", "ok": true, "mode": "auto", "runbook_id": runbook_id, "steps": steps_arc.lock().map(|s| s.clone()).unwrap_or_default(), "result": v}));
            Ok(json!({
                "executed": true,
                "mode": "auto",
                "runbook_id": runbook_id,
                "result": v,
                "message_for_agent": "Runbook 已在授权范围内按固定代码流程执行完成。请如实汇报执行前后状态对比结果。",
            }))
        }
        Err(e) => {
            append_audit(app, "auto", &runbook_id, &target_label(&runbook_id, &Value::Object(params.clone())), false, e);
            let mut store = lock_store();
            store.insert(exec_id.clone(), json!({"status": "error", "ok": false, "mode": "auto", "runbook_id": runbook_id, "steps": steps_arc.lock().map(|s| s.clone()).unwrap_or_default(), "error": e}));
            Ok(json!({
                "executed": false,
                "mode": "auto",
                "runbook_id": runbook_id,
                "error": e,
                "blocked_or_failed_safely": true,
                "message_for_agent": "Runbook 被代码护栏拦截或执行未成功，未绕过限制。请如实向用户说明具体原因，切勿尝试用其他工具绕过执行写操作。",
            }))
        }
    }
}