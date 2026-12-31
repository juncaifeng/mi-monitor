pub mod kernel;
pub mod approval;
pub mod approval_gate;
pub mod obs;
pub mod obs_cmds;
pub mod openapi;
pub mod search;
pub mod session;
pub mod tools;

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};
use tokio_util::sync::CancellationToken;

use crate::aliyun::AliyunClient;
use crate::state::AppState;
use session::{list_sessions, load_session, new_id, now_ts, save_session, session_tokens, Session, StoredMessage};

pub struct JobSlot {
    pub job_id: String,
    pub session_id: String,
    pub events: Mutex<Vec<Value>>,
    pub done: AtomicBool,
    pub cancel: CancellationToken,
}

pub type JobsMap = Arc<Mutex<HashMap<String, Arc<JobSlot>>>>;

pub fn default_jobs_map() -> JobsMap {
    Arc::new(Mutex::new(HashMap::new()))
}

fn app_data_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path().app_data_dir().map_err(|e| format!("无法获取数据目录: {e}"))
}

fn clean_display_question(msg: &str) -> String {
    if let Some(idx) = msg.rfind("【用户问题】") {
        return msg[idx + "【用户问题】".len()..].trim().to_string();
    }
    msg.trim().to_string()
}

#[tauri::command(rename_all = "snake_case")]
pub fn local_agent_health(state: State<AppState>) -> Value {
    let cfg = state.config.read().unwrap().clone();
    let has_key = !cfg.llm_api_key.trim().is_empty() || std::env::var("OPENCODE_API_KEY").map(|s| !s.trim().is_empty()).unwrap_or(false);
    json!({
        "ok": true,
        "service": "mi-monitor-local-rust-agent",
        "mode": "local",
        "api_key_set": has_key,
        "model": cfg.llm_model,
        "context_window": cfg.llm_context_window,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn local_agent_settings(state: State<AppState>) -> Value {
    let cfg = state.config.read().unwrap().clone();
    let has_key = !cfg.llm_api_key.trim().is_empty() || std::env::var("OPENCODE_API_KEY").map(|s| !s.trim().is_empty()).unwrap_or(false);
    json!({
        "provider": "local-rust",
        "model": cfg.llm_model,
        "base_url": cfg.llm_base_url,
        "api_key_set": has_key,
        "context_window": cfg.llm_context_window,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn local_agent_skills() -> Value {
    json!({ "skills": tools::skills_list() })
}

#[tauri::command(rename_all = "snake_case")]
pub fn local_agent_sessions(app: AppHandle) -> Result<Value, String> {
    let dir = app_data_dir(&app)?;
    Ok(json!({ "sessions": list_sessions(&dir) }))
}

#[tauri::command(rename_all = "snake_case")]
pub fn local_agent_session(app: AppHandle, session_id: String) -> Result<Value, String> {
    let dir = app_data_dir(&app)?;
    let s = load_session(&dir, &session_id)?;
    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    let limit = cfg.llm_context_window.max(4096) as u32;
    let tokens = session_tokens(&s.messages, "");
    let msgs: Vec<Value> = s.messages.iter()
        .filter(|m| !m.compacted && (m.role == "user" || m.role == "assistant"))
        .map(|m| json!({
            "role": m.role,
            "content": m.content,
            "compacted": m.compacted,
            "meta": m.meta,
            "created_at": m.created_at,
        }))
        .collect();
    Ok(json!({
        "id": s.id,
        "title": s.title,
        "created_at": s.created_at,
        "updated_at": s.updated_at,
        "tokens": tokens,
        "context_limit": limit,
        "messages": msgs,
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub fn local_agent_rename_session(app: AppHandle, session_id: String, title: String) -> Result<Value, String> {
    let dir = app_data_dir(&app)?;
    let mut s = load_session(&dir, &session_id)?;
    s.title = if title.trim().is_empty() { "新对话".into() } else { title.trim().chars().take(60).collect() };
    s.updated_at = now_ts();
    save_session(&dir, &s)?;
    Ok(json!({ "ok": true, "title": s.title }))
}

#[tauri::command(rename_all = "snake_case")]
pub fn local_agent_delete_session(app: AppHandle, session_id: String) -> Result<Value, String> {
    let dir = app_data_dir(&app)?;
    session::delete_session(&dir, &session_id)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn local_agent_chat(
    app: AppHandle,
    session_id: Option<String>,
    message: String,
    alert_ids: Option<Vec<String>>,
    skills: Option<Vec<String>>,
) -> Result<Value, String> {
    if message.trim().is_empty() {
        return Err("消息不能为空".into());
    }
    let dir = app_data_dir(&app)?;
    let now = now_ts();
    let mut sess = match session_id.as_deref() {
        Some(sid) if !sid.is_empty() => load_session(&dir, sid)?,
        _ => Session {
            id: new_id("ses"),
            title: "新对话".into(),
            created_at: now,
            updated_at: now,
            messages: Vec::new(),
        },
    };

    let display_q = clean_display_question(&message);
    let title_base = if display_q.is_empty() { "告警分析".to_string() } else { display_q.chars().take(24).collect::<String>() };
    if sess.messages.iter().all(|m| m.role != "user") {
        sess.title = title_base;
    }
    sess.updated_at = now;
    sess.messages.push(StoredMessage {
        role: "user".into(),
        content: display_q,
        compacted: false,
        created_at: now,
        meta: json!({"alert_ids": alert_ids.unwrap_or_default(), "skills": skills.clone().unwrap_or_default()}),
        llm: json!({"role": "user", "content": message}),
    });
    save_session(&dir, &sess)?;

    let job_id = new_id("job");
    let sid = sess.id.clone();
    let slot = Arc::new(JobSlot {
        job_id: job_id.clone(),
        session_id: sid.clone(),
        events: Mutex::new(Vec::new()),
        done: AtomicBool::new(false),
        cancel: CancellationToken::new(),
    });
    {
        let state = app.state::<AppState>();
        let mut jobs = state.agent_jobs.lock().unwrap();
        // Prune oldest done jobs beyond 40 retained
        if jobs.len() > 40 {
            let done_keys: Vec<String> = jobs.iter().filter(|(_, j)| j.done.load(Ordering::SeqCst)).map(|(k, _)| k.clone()).collect();
            for k in done_keys.into_iter().take(jobs.len().saturating_sub(40)) {
                jobs.remove(&k);
            }
        }
        jobs.insert(job_id.clone(), slot);
    }

    let skill_ids = skills.unwrap_or_default();
    let app_clone = app.clone();
    let jid = job_id.clone();
    tauri::async_runtime::spawn(async move {
        kernel::run_chat_job(app_clone, jid, sid, skill_ids).await;
    });

    Ok(json!({ "job_id": job_id, "session_id": sess.id }))
}

#[tauri::command(rename_all = "snake_case")]
pub fn local_agent_job_events(state: State<AppState>, job_id: String, after_seq: usize) -> Value {
    let jobs = state.agent_jobs.lock().unwrap();
    if let Some(slot) = jobs.get(&job_id) {
        let events = slot.events.lock().unwrap();
        let start = after_seq.min(events.len());
        let slice: Vec<Value> = events[start..].to_vec();
        let has_end = slice.iter().any(|e| e.get("type").and_then(|t| t.as_str()) == Some("end"));
        let done = slot.done.load(Ordering::SeqCst) || has_end;
        return json!({ "events": slice, "done": done, "next_seq": start + slice.len() });
    }
    json!({ "events": [], "done": true, "next_seq": after_seq })
}

#[tauri::command(rename_all = "snake_case")]
pub fn local_agent_cancel(state: State<AppState>, job_id: String) -> Value {
    let jobs = state.agent_jobs.lock().unwrap();
    if let Some(slot) = jobs.get(&job_id) {
        slot.cancel.cancel();
        return json!({ "ok": true });
    }
    json!({ "ok": false })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn local_agent_compact(app: AppHandle, session_id: String) -> Result<Value, String> {
    let dir = app_data_dir(&app)?;
    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    kernel::compact_session_impl(dir, &session_id, &cfg).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn local_agent_observability(app: AppHandle, kind: String, params: Value) -> Value {
    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    let http = app.state::<AppState>().http.clone();
    let client = AliyunClient::new(http, cfg.ak.clone(), cfg.sk.clone());
    let dir = match app_data_dir(&app) {
        Ok(d) => d,
        Err(e) => return json!({"error": e}),
    };
    let tool_name = match kind.as_str() {
        "logs" => "logs_around",
        "metrics" => "metrics_around",
        "traces" => "traces_around",
        _ => "metrics_around",
    };
    let (ok, text) = tools::execute_tool(&app, &dir, &client, &cfg, tool_name, &params).await;
    if ok {
        serde_json::from_str(&text).unwrap_or_else(|_| json!({"text": text}))
    } else {
        serde_json::from_str(&text).unwrap_or_else(|_| json!({"error": text}))
    }
}