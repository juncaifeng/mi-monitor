//! Tauri bridge for OpenAPI whitelist + live approval prompts and execution gating.

use crate::aliyun::AliyunClient;
use crate::config::{self, AppConfig};
use crate::state::AppState;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

use super::approval::{self, ApprovalDecision};
use super::openapi::{self, WhitelistFilter};

pub fn whitelist_filter_from_live(app: &AppHandle) -> WhitelistFilter {
    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    WhitelistFilter {
        mode: cfg.openapi_whitelist_mode,
        products: cfg.openapi_allowed_products,
        apis: cfg.openapi_allowed_apis,
        session_keys: approval::session_approved_list(),
    }
}

pub async fn call_with_whitelist_gate(
    app: &AppHandle,
    client: &AliyunClient,
    args: &Value,
    local_canonical: Option<&std::path::Path>,
) -> Result<Value, String> {
    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    let product = args.get("product").and_then(|v| v.as_str()).ok_or("product 必填")?;
    let action = args.get("action").and_then(|v| v.as_str()).ok_or("action 必填")?;
    let version = args.get("version").and_then(|v| v.as_str());
    let region = args.get("region").and_then(|v| v.as_str()).filter(|r| !r.is_empty()).unwrap_or(&cfg.region).to_string();
    let max_items = match args.get("max_items") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(50).clamp(1, 200) as usize,
        Some(Value::String(t)) => t.parse::<u64>().unwrap_or(50).clamp(1, 200) as usize,
        _ => 50,
    };

    // 1) Validate spec, read-only policy, param encoding BEFORE prompting the user (never prompt for invalid requests)
    let spec = openapi::find_spec(product, action, version, local_canonical)?;
    let prepared = openapi::build_prepared(&spec, args.get("params").unwrap_or(&Value::Null), &region)?;

    // 2) Whitelist check (re-read live cfg to honor mid-conversation changes)
    let wl = whitelist_filter_from_live(app);
    let already_allowed = openapi::is_in_whitelist_filter(&wl, &spec.product, &spec.action)
        || approval::is_session_approved(&spec.product, &spec.action);

    if !already_allowed {
        let params_json = serde_json::to_string_pretty(&prepared.params).unwrap_or_default();
        let (req_id, slot) = approval::create_pending(&spec.product, &spec.action);

        // Ensure workbench window is visible to receive the prompt
        if let Some(win) = app.get_webview_window("workbench") {
            let _ = win.show();
            #[cfg(not(target_os = "android"))]
            {
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }

        let _ = app.emit("openapi-approval-request", json!({
            "request_id": req_id,
            "product": spec.product,
            "version": spec.version,
            "action": spec.action,
            "description_zh": spec.desc,
            "method": prepared.method,
            "endpoint_preview": prepared.host,
            "params_json": params_json,
            "timeout_secs": 90,
        }));

        let decision = approval::await_decision(&slot, 90).await;
        approval::remove_pending(&req_id);

        match decision {
            ApprovalDecision::Once => {
                // Proceed with this single call only
            }
            ApprovalDecision::Session => {
                approval::add_session_approval(&spec.product, &spec.action);
            }
            ApprovalDecision::Whitelist => {
                // Also ensure persistence happened (idempotent safety)
                ensure_whitelist_api_persisted(app, &spec.product, &spec.action);
            }
            ApprovalDecision::Reject => {
                return Ok(json!({
                    "executed": false,
                    "approved": false,
                    "product": spec.product,
                    "action": spec.action,
                    "reason": "用户拒绝了本次接口调用申请，未发起任何云端请求。请停止重试此接口并如实告知用户。",
                }));
            }
            ApprovalDecision::Timeout => {
                return Ok(json!({
                    "executed": false,
                    "needs_whitelist_approval": true,
                    "product": spec.product,
                    "action": spec.action,
                    "reason": "等待用户审批超过 90 秒未响应，本次未执行云端请求。用户可预先在「工具观测 → 元数据白名单」面板中将该接口或产品加入白名单，或在宽松模式下自动放行。",
                }));
            }
        }
    }

    openapi::send_prepared(client, &prepared, max_items, &spec.product, spec.from_builtin, &spec.tips).await
}

fn ensure_whitelist_api_persisted(app: &AppHandle, product: &str, action: &str) {
    let state = app.state::<AppState>();
    let mut cfg = state.config.read().unwrap().clone();
    let entry = format!("{}/{}", product, action);
    if !cfg.openapi_allowed_apis.iter().any(|e| e.eq_ignore_ascii_case(&entry)) {
        cfg.openapi_allowed_apis.push(entry);
        if config::save(app, &cfg).is_ok() {
            *state.config.write().unwrap() = cfg;
        }
    }
}

fn whitelist_json(cfg: &AppConfig) -> Value {
    json!({
        "mode": cfg.openapi_whitelist_mode,
        "allowed_products": cfg.openapi_allowed_products,
        "allowed_apis": cfg.openapi_allowed_apis,
        "session_approved": approval::session_approved_list(),
        "pending_count": approval::pending_count(),
    })
}

#[tauri::command]
pub fn openapi_whitelist_get(state: State<'_, AppState>) -> Value {
    let cfg = state.config.read().unwrap().clone();
    whitelist_json(&cfg)
}

#[tauri::command(rename_all = "camelCase")]
pub fn openapi_whitelist_set(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: String,
    allowed_products: Vec<String>,
    allowed_apis: Vec<String>,
) -> Result<Value, String> {
    let m = if mode.eq_ignore_ascii_case("open") { "open" } else { "whitelist" }.to_string();
    let mut prods: Vec<String> = Vec::new();
    for p in allowed_products {
        let t = p.trim().to_ascii_lowercase();
        if t.is_empty() || t.len() > 40 {
            continue;
        }
        if !t.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Err(format!("非法产品目录名: {p:?}（只允许小写字母、数字和 '-'）"));
        }
        if !prods.contains(&t) {
            prods.push(t);
        }
        if prods.len() >= 100 {
            break;
        }
    }

    let mut apis: Vec<String> = Vec::new();
    for a in allowed_apis {
        let t = a.trim().to_string();
        if t.is_empty() || t.len() > 150 {
            continue;
        }
        if !t.contains('/') || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '/' || c == '_' || c == '-') {
            return Err(format!("非法接口白名单项: {t:?}（应为 product/Action 格式，如 rds/DescribeDBInstances）"));
        }
        if !apis.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            apis.push(t);
        }
        if apis.len() >= 2000 {
            break;
        }
    }

    let mut cfg = state.config.read().unwrap().clone();
    cfg.openapi_whitelist_mode = m;
    cfg.openapi_allowed_products = prods;
    cfg.openapi_allowed_apis = apis;
    config::save(&app, &cfg)?;
    *state.config.write().unwrap() = cfg.clone();
    Ok(whitelist_json(&cfg))
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_meta_approve(
    app: AppHandle,
    request_id: String,
    decision: String,
) -> Result<Value, String> {
    let dec = match decision.as_str() {
        "once" => ApprovalDecision::Once,
        "session" => ApprovalDecision::Session,
        "whitelist" => ApprovalDecision::Whitelist,
        "reject" => ApprovalDecision::Reject,
        other => return Err(format!("未知审批决定: {other}")),
    };

    if dec == ApprovalDecision::Whitelist {
        if let Some((prod, act)) = approval::pending_target(&request_id) {
            ensure_whitelist_api_persisted(&app, &prod, &act);
        }
    }

    let ok = approval::resolve_request(&request_id, dec);
    if !ok {
        return Err("该审批请求已处理或已超时失效".to_string());
    }
    Ok(json!({"ok": true, "decision": decision, "whitelist": whitelist_json(&app.state::<AppState>().config.read().unwrap())}))
}

#[tauri::command]
pub fn agent_session_approvals_clear(state: State<'_, AppState>) -> Value {
    approval::clear_session_approvals();
    let cfg = state.config.read().unwrap().clone();
    whitelist_json(&cfg)
}