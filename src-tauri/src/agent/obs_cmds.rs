//! Tauri commands for the Agent Tool & Metadata Observability page.

use crate::aliyun::AliyunClient;
use crate::state::AppState;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub fn agent_tool_catalog() -> Value {
    let defs = super::tools::tool_definitions();
    let arr = defs.as_array().cloned().unwrap_or_default();
    let mut out_tools = Vec::new();

    for item in arr {
        let f = item.get("function").cloned().unwrap_or(item);
        let name = f.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let desc = f.get("description").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let params = f.get("parameters").cloned().unwrap_or(json!({"type":"object","properties":{}}));

        let mut obj = json!({
            "name": name,
            "description": desc,
            "parameters": params,
            "category": "其他",
            "access": "readonly_cloud",
            "access_label": "只读云查询",
            "try_allowed": true,
            "example_args": json!({}),
            "upstream": [],
            "impl_note": "",
        });

        if let Some(meta) = super::obs::get_tool_meta(&name) {
            let upstream: Vec<Value> = meta.upstream.iter().map(|u| super::obs::describe_upstream(u, super::obs::get_builtin_pack_value())).collect();
            obj["category"] = json!(meta.category);
            obj["access"] = json!(meta.access);
            obj["access_label"] = json!(meta.access_label);
            obj["try_allowed"] = json!(meta.try_allowed);
            obj["example_args"] = serde_json::from_str::<Value>(meta.example_args).unwrap_or(json!({}));
            obj["upstream"] = Value::Array(upstream);
            obj["impl_note"] = json!(meta.impl_note);
        }
        out_tools.push(obj);
    }

    let (builtin_products, builtin_apis) = super::obs::builtin_pack_info();
    let (local_dir, local_products, local_versions) = super::obs::local_canonical_stats();
    let readonly_count = out_tools.iter().filter(|t| t.get("try_allowed").and_then(|b| b.as_bool()).unwrap_or(false)).count();

    json!({
        "tool_count": out_tools.len(),
        "tools": out_tools,
        "summary": {
            "agent_tools": out_tools.len(),
            "try_allowed_tools": readonly_count,
            "builtin_products": builtin_products,
            "builtin_apis": builtin_apis,
            "local_canonical_dir": local_dir,
            "local_canonical_products": local_products,
            "local_canonical_versions": local_versions,
        }
    })
}

#[tauri::command]
pub fn agent_tool_obs() -> Value {
    super::obs::snapshot()
}

#[tauri::command]
pub fn agent_tool_obs_clear() -> Value {
    super::obs::clear_obs();
    json!({"ok": true})
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_tool_try_run(app: AppHandle, tool_name: String, args: Value) -> Result<Value, String> {
    let meta = super::obs::get_tool_meta(&tool_name).ok_or_else(|| format!("未知工具: {tool_name}"))?;
    if !meta.try_allowed {
        return Err(format!("工具 {tool_name}（{}）不允许在观测页直接试跑：写操作请在「快捷运维」页面执行并确认，笔记写入请让 Agent 在对话中执行", meta.access_label));
    }

    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    if meta.access == "readonly_cloud" && (cfg.ak.is_empty() || cfg.sk.is_empty()) {
        return Err("当前尚未配置阿里云 AK/SK，请先扫码导入或填写配置后再试运行云查询工具".into());
    }
    let http = app.state::<AppState>().http.clone();
    let client = AliyunClient::new(http, cfg.ak.clone(), cfg.sk.clone());
    let dir = app.path().app_data_dir().map_err(|e| format!("无法获取数据目录: {e}"))?;

    let (ok, text) = super::tools::execute_tool(&app, &dir, &client, &cfg, &tool_name, &args).await;
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    Ok(json!({ "ok": ok, "result": parsed }))
}

#[tauri::command]
pub fn agent_meta_search(query: Option<String>, product: Option<String>, limit: Option<usize>) -> Value {
    super::obs::enhanced_meta_search(query.as_deref().unwrap_or(""), product.as_deref(), limit.unwrap_or(20))
}

#[tauri::command]
pub fn agent_meta_upstream_detail(product: String, version: String, action: String) -> Result<Value, String> {
    super::obs::lookup_upstream_detail(&product, &version, &action)
}