use super::search::now_unix;
use super::session::{
    build_llm_history, load_session, new_id, save_session, session_tokens, StoredMessage,
};
use super::tools::{build_system_prompt, execute_tool, tool_definitions};
use super::JobSlot;
use crate::aliyun::AliyunClient;
use crate::state::AppState;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

const KEEP_RECENT: usize = 6;
const COMPACT_RATIO: f64 = 0.7;

fn push_event(app: Option<&AppHandle>, slot: &JobSlot, mut ev: Value) {
    if let Some(obj) = ev.as_object_mut() {
        obj.insert("session_id".to_string(), json!(slot.session_id));
        obj.insert("job_id".to_string(), json!(slot.job_id));
        let mut events = slot.events.lock().unwrap();
        let seq = events.len();
        obj.insert("seq".to_string(), json!(seq));
        events.push(ev.clone());
        drop(events);
        if let Some(a) = app {
            let _ = a.emit("local-agent-event", ev);
        }
    }
}

fn llm_key(cfg: &crate::config::AppConfig) -> String {
    if !cfg.llm_api_key.trim().is_empty() {
        cfg.llm_api_key.trim().to_string()
    } else {
        std::env::var("OPENCODE_API_KEY").unwrap_or_default().trim().to_string()
    }
}

#[derive(Default, Clone, Debug)]
struct ToolAccum {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
struct TurnResult {
    text: String,
    thinking: String,
    tool_calls: Vec<ToolAccum>,
    cancelled: bool,
    input_tokens: u64,
    output_tokens: u64,
}

fn http_client_for_llm() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .unwrap_or_default()
}

async fn stream_turn(
    app: Option<&AppHandle>,
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    session_id: &str,
    messages: &[Value],
    tools: &Value,
    cancel: &CancellationToken,
    slot: &JobSlot,
) -> Result<TurnResult, String> {
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "temperature": 0.2,
    });
    if tools.as_array().map(|a| !a.is_empty()).unwrap_or(false) {
        body["tools"] = tools.clone();
        body["tool_choice"] = json!("auto");
    }

    let send_fut = http
        .post(format!("{}/chat/completions", base_url.trim_end_matches('/')))
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .header("x-opencode-session", session_id)
        .header("User-Agent", "mi-monitor-agent/0.1")
        .json(&body)
        .send();

    let resp = tokio::select! {
        _ = cancel.cancelled() => return Ok(TurnResult { cancelled: true, ..Default::default() }),
        r = send_fut => r.map_err(|e| format!("连接模型服务失败: {e}"))?,
    };

    let status = resp.status();
    if !status.is_success() {
        let text = tokio::select! {
            _ = cancel.cancelled() => String::new(),
            t = resp.text() => t.unwrap_or_default(),
        };
        return Err(format!("模型接口 HTTP {}: {}", status.as_u16(), text.chars().take(400).collect::<String>()));
    }

    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut out = TurnResult::default();
    let mut tool_map: std::collections::BTreeMap<usize, ToolAccum> = std::collections::BTreeMap::new();

    loop {
        let next = tokio::select! {
            _ = cancel.cancelled() => {
                out.cancelled = true;
                break;
            }
            n = stream.next() => n,
        };
        let chunk = match next {
            None => break,
            Some(Ok(c)) => c,
            Some(Err(e)) => {
                if cancel.is_cancelled() {
                    out.cancelled = true;
                    break;
                }
                return Err(format!("模型流式读取中断: {e}"));
            }
        };
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes).trim().to_string();
            if line.is_empty() || line.starts_with(':') { continue; }
            let payload = match line.strip_prefix("data:") {
                Some(r) => r.trim(),
                None => continue,
            };
            if payload == "[DONE]" { continue; }
            let val: Value = match serde_json::from_str(payload) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if let Some(usage) = val.get("usage").filter(|u| !u.is_null()) {
                out.input_tokens = usage.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(out.input_tokens);
                out.output_tokens += usage.get("completion_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
            }
            let Some(choices) = val.get("choices").and_then(|c| c.as_array()) else { continue };
            if choices.is_empty() { continue; }
            let choice = &choices[0];
            let delta = &choice["delta"];

            let think = delta.get("reasoning_content").and_then(|v| v.as_str())
                .or_else(|| delta.get("reasoning").and_then(|v| v.as_str()))
                .or_else(|| delta.get("thinking").and_then(|v| v.as_str()));
            if let Some(t) = think.filter(|s| !s.is_empty()) {
                out.thinking.push_str(t);
                push_event(app, slot, json!({"type": "thinking", "delta": t}));
            }
            let dt = extract_delta_text(delta, choice);
            if !dt.is_empty() {
                out.text.push_str(&dt);
                push_event(app, slot, json!({"type": "text", "delta": dt}));
            }
            if let Some(tcs) = delta.get("tool_calls").and_then(|v| v.as_array()) {
                for tc in tcs {
                    let idx = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let entry = tool_map.entry(idx).or_default();
                    if let Some(id) = tc.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                        entry.id = id.to_string();
                    }
                    if let Some(func) = tc.get("function") {
                        if let Some(name) = func.get("name").and_then(|v| v.as_str()) {
                            entry.name.push_str(name);
                        }
                        if let Some(args) = func.get("arguments").and_then(|v| v.as_str()) {
                            entry.arguments.push_str(args);
                        }
                    }
                }
            }
        }
        if cancel.is_cancelled() {
            out.cancelled = true;
            break;
        }
    }

    out.tool_calls = tool_map.into_values().collect();
    for t in &mut out.tool_calls {
        if t.id.is_empty() {
            t.id = format!("call_{}", new_id("local"));
        }
    }
    Ok(out)
}

/// Non-streaming one-shot completion for compaction summaries.
pub async fn complete_once(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    session_id: &str,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, String> {
    let body = json!({
        "model": model,
        "stream": false,
        "temperature": 0.2,
        "messages": [
            {"role": "system", "content": system_prompt},
            {"role": "user", "content": user_prompt},
        ]
    });
    let resp = http
        .post(format!("{}/chat/completions", base_url.trim_end_matches('/')))
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .header("x-opencode-session", session_id)
        .header("User-Agent", "mi-monitor-agent/0.1")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("压缩请求失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("压缩接口 HTTP {}: {}", status.as_u16(), text.chars().take(300).collect::<String>()));
    }
    let val: Value = serde_json::from_str(&text).map_err(|e| format!("压缩响应解析失败: {e}"))?;
    let content = val.pointer("/choices/0/message/content").and_then(|c| c.as_str()).unwrap_or("").trim().to_string();
    if content.is_empty() {
        return Err("模型未返回压缩摘要".into());
    }
    Ok(content)
}

/// Extract text from delta/content variants (string, array of text parts, or legacy choice.text).
pub fn extract_delta_text(delta: &Value, choice: &Value) -> String {
    if let Some(c) = delta.get("content") {
        if let Some(s) = c.as_str() {
            return s.to_string();
        }
        if let Some(arr) = c.as_array() {
            let joined: String = arr.iter().filter_map(|x| x.get("text").and_then(|t| t.as_str())).collect();
            if !joined.is_empty() {
                return joined;
            }
        }
    }
    if let Some(t) = delta.get("text").and_then(|v| v.as_str()) {
        return t.to_string();
    }
    if let Some(t) = choice.get("text").and_then(|v| v.as_str()) {
        return t.to_string();
    }
    String::new()
}

/// Non-streaming completion for recovering text when a streaming turn returns zero content deltas.
pub async fn complete_nonstream_messages(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    session_id: &str,
    messages: &[Value],
) -> Result<String, String> {
    let body = json!({
        "model": model,
        "stream": false,
        "temperature": 0.2,
        "messages": messages,
    });
    let resp = http
        .post(format!("{}/chat/completions", base_url.trim_end_matches('/')))
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .header("x-opencode-session", session_id)
        .header("User-Agent", "mi-monitor-agent/0.1")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("非流式兜底请求失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("非流式兜底 HTTP {}: {}", status.as_u16(), text.chars().take(300).collect::<String>()));
    }
    let val: Value = serde_json::from_str(&text).map_err(|e| format!("非流式响应解析失败: {e}"))?;
    Ok(val.pointer("/choices/0/message/content").and_then(|c| c.as_str()).unwrap_or("").trim().to_string())
}

pub async fn compact_session_impl(
    app_data_dir: std::path::PathBuf,
    session_id: &str,
    cfg: &crate::config::AppConfig,
) -> Result<Value, String> {
    let key = llm_key(cfg);
    if key.is_empty() {
        return Err("未配置模型 API Key".into());
    }
    let mut sess = load_session(&app_data_dir, session_id)?;
    let sys_prompt = "你是告警调查对话摘要助手";
    let before = session_tokens(&sess.messages, sys_prompt);

    // Indices of non-compacted user/assistant messages
    let active_idxs: Vec<usize> = sess.messages.iter().enumerate()
        .filter(|(_, m)| !m.compacted && (m.role == "user" || m.role == "assistant"))
        .map(|(i, _)| i)
        .collect();
    if active_idxs.len() <= 2 {
        return Ok(json!({"summary": "", "before_tokens": before, "after_tokens": before, "compacted": 0}));
    }
    let keep = KEEP_RECENT.min(active_idxs.len() - 1);
    let cut = active_idxs.len() - keep;
    let to_compact: Vec<usize> = active_idxs[..cut].to_vec();

    let mut transcript = String::new();
    for &i in &to_compact {
        let m = &sess.messages[i];
        transcript.push_str(&format!("[{}] {}\n\n", m.role, m.content));
    }
    if transcript.len() > 60_000 {
        transcript = format!("{}\n...[中间省略]...\n{}", &transcript[..25_000], &transcript[transcript.len() - 25_000..]);
    }

    let http = http_client_for_llm();
    let summary = complete_once(
        &http, &cfg.llm_base_url, &key, &cfg.llm_model, &session_id,
        "你是告警调查上下文压缩助手。把较早的对话压缩成精炼中文摘要，必须保留：告警 ID/名称、实例 ID、已确认的根因结论、关键数值证据、已排除的假设、未解决的问题与下一步计划。",
        &format!("请压缩下面这段告警调查对话：\n\n{transcript}"),
    ).await?;

    for &i in &to_compact {
        sess.messages[i].compacted = true;
    }
    let summary_msg = StoredMessage {
        role: "summary".into(),
        content: summary.clone(),
        compacted: false,
        created_at: super::session::now_ts(),
        meta: json!({}),
        llm: json!({"role": "user", "content": format!("[此前调查对话摘要]\n{summary}")}),
    };
    // Insert summary before the remaining recent messages
    let first_kept_idx = active_idxs[cut];
    sess.messages.insert(first_kept_idx, summary_msg);
    sess.updated_at = super::session::now_ts();
    save_session(&app_data_dir, &sess)?;

    let after = session_tokens(&sess.messages, sys_prompt);
    Ok(json!({"summary": summary, "before_tokens": before, "after_tokens": after, "compacted": to_compact.len()}))
}

pub async fn run_chat_job(app: AppHandle, job_id: String, session_id: String, skills: Vec<String>) {
    let slot = {
        let state = app.state::<AppState>();
        let jobs = state.agent_jobs.lock().unwrap();
        jobs.get(&job_id).cloned()
    };
    let Some(slot) = slot else { return };

    let app_finish = app.clone();
    let finish = move |slot: &JobSlot| {
        push_event(Some(&app_finish), slot, json!({"type": "end"}));
        slot.done.store(true, Ordering::SeqCst);
    };

    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    let data_dir = match app.path().app_data_dir() {
        Ok(d) => d,
        Err(e) => {
            push_event(Some(&app), &slot, json!({"type": "error", "message": format!("无法获取数据目录: {e}")}));
            finish(&slot);
            return;
        }
    };

    let key = llm_key(&cfg);
    if key.is_empty() {
        push_event(Some(&app), &slot, json!({"type": "error", "message": "内置 Rust Agent 尚未配置模型 API Key：请在工作台「设置与通知」中填写 LLM API Key 并保存，或导入电脑加密配置。"}));
        finish(&slot);
        return;
    }

    let context_limit = cfg.llm_context_window.max(4096) as usize;
    let system_prompt = build_system_prompt(&skills);

    // Emit running status & initial context tokens
    push_event(Some(&app), &slot, json!({"type": "status", "status": "running", "provider": "local-rust", "model": cfg.llm_model}));
    {
        if let Ok(sess) = load_session(&data_dir, &session_id) {
            let tokens = session_tokens(&sess.messages, &system_prompt);
            push_event(Some(&app), &slot, json!({"type": "context", "tokens": tokens, "limit": context_limit}));
            if tokens >= ((context_limit as f64) * COMPACT_RATIO) as usize {
                push_event(Some(&app), &slot, json!({"type": "compaction", "status": "start"}));
                match compact_session_impl(data_dir.clone(), &session_id, &cfg).await {
                    Ok(res) => {
                        push_event(Some(&app), &slot, json!({
                            "type": "compaction", "status": "done",
                            "before_tokens": res.get("before_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                            "after_tokens": res.get("after_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                        }));
                    }
                    Err(e) => {
                        push_event(Some(&app), &slot, json!({"type": "compaction", "status": "error", "message": e}));
                    }
                }
            }
        }
    }

    let mut sess = match load_session(&data_dir, &session_id) {
        Ok(s) => s,
        Err(e) => {
            push_event(Some(&app), &slot, json!({"type": "error", "message": format!("加载会话失败: {e}")}));
            finish(&slot);
            return;
        }
    };

    let aliyun = AliyunClient::new(
        app.state::<AppState>().http.clone(),
        cfg.ak.clone(),
        cfg.sk.clone(),
    );
    let http = http_client_for_llm();
    let tools_json = tool_definitions();
    let mut llm_msgs: Vec<Value> = Vec::with_capacity(32);
    llm_msgs.push(json!({"role": "system", "content": system_prompt}));
    llm_msgs.extend(build_llm_history(&sess.messages));

    let max_steps = (cfg.agent_max_steps as usize).clamp(1, 50);
    let mut last_text = String::new();

    for _step in 0..max_steps {
        if slot.cancel.is_cancelled() {
            push_event(Some(&app), &slot, json!({"type": "warn", "message": "已停止生成"}));
            break;
        }
        let turn = match stream_turn(Some(&app), &http, &cfg.llm_base_url, &key, &cfg.llm_model, &session_id, &llm_msgs, &tools_json, &slot.cancel, &slot).await {
            Ok(t) => t,
            Err(e) => {
                push_event(Some(&app), &slot, json!({"type": "error", "message": e}));
                finish(&slot);
                return;
            }
        };

        if turn.cancelled || slot.cancel.is_cancelled() {
            push_event(Some(&app), &slot, json!({"type": "warn", "message": "已手动停止生成"}));
            if !turn.text.is_empty() {
                push_event(Some(&app), &slot, json!({"type": "report", "markdown": format!("{}\n\n*(生成已被用户手动停止)*", turn.text)}));
            }
            break;
        }

        if turn.tool_calls.is_empty() {
            last_text = turn.text.clone();
            if last_text.trim().is_empty() {
                push_event(Some(&app), &slot, json!({"type": "warn", "message": "流式正文为空，正在通过非流式兜底恢复正文…"}));
                let fb = complete_nonstream_messages(&http, &cfg.llm_base_url, &key, &cfg.llm_model, &session_id, &llm_msgs).await;
                match fb {
                    Ok(recovered) if !recovered.trim().is_empty() => {
                        last_text = recovered;
                        push_event(Some(&app), &slot, json!({"type": "text", "delta": last_text}));
                        push_event(Some(&app), &slot, json!({"type": "warn", "message": "已通过非流式兜底成功恢复模型正文"}));
                    }
                    _ => {
                        push_event(Some(&app), &slot, json!({"type": "error", "message": "模型未返回有效文本内容（流式与非流式兜底均为空）"}));
                        finish(&slot);
                        return;
                    }
                }
            }
            push_event(Some(&app), &slot, json!({"type": "report", "markdown": last_text}));
            sess.messages.push(StoredMessage {
                role: "assistant".into(),
                content: last_text.clone(),
                compacted: false,
                created_at: super::session::now_ts(),
                meta: json!({"model": cfg.llm_model}),
                llm: json!({"role": "assistant", "content": last_text}),
            });
            sess.updated_at = super::session::now_ts();
            let _ = save_session(&data_dir, &sess);
            break;
        }

        // Append assistant tool call message into working LLM context
        let tc_json: Vec<Value> = turn.tool_calls.iter().map(|t| json!({
            "id": t.id,
            "type": "function",
            "function": {"name": t.name, "arguments": if t.arguments.trim().is_empty() { "{}" } else { &t.arguments }}
        })).collect();
        llm_msgs.push(json!({"role": "assistant", "content": if turn.text.is_empty() { Value::Null } else { json!(turn.text) }, "tool_calls": tc_json}));

        for call in &turn.tool_calls {
            if slot.cancel.is_cancelled() { break; }
            let parsed_args: Value = serde_json::from_str(&call.arguments).unwrap_or_else(|_| json!({}));
            push_event(Some(&app), &slot, json!({"type": "tool_call", "id": call.id, "name": call.name, "args": parsed_args}));
            let t0 = Instant::now();
            let cancel_child = slot.cancel.child_token();
            let exec_fut = execute_tool(&app, &data_dir, &aliyun, &cfg, &call.name, &parsed_args);
            let tool_timeout_secs: u64 = if call.name == "execute_runbook" { 150 } else { 60 };
            let timed_fut = tokio::time::timeout(std::time::Duration::from_secs(tool_timeout_secs), exec_fut);
            let result = tokio::select! {
                _ = cancel_child.cancelled() => (false, json!({"error": "工具执行已取消"}).to_string()),
                r = timed_fut => r.unwrap_or_else(|_| (false, json!({"error": "工具执行超时（60s）"}).to_string())),
            };
            let dur_ms = t0.elapsed().as_millis() as u64;
            let (ok, text_out) = result;
            push_event(Some(&app), &slot, json!({
                "type": "tool_result",
                "id": call.id,
                "name": call.name,
                "status": if ok { "success" } else { "error" },
                "duration_ms": dur_ms,
                "result_chars": text_out.len(),
                "error": if ok { Value::Null } else { json!(text_out.chars().take(200).collect::<String>()) },
            }));
            llm_msgs.push(json!({"role": "tool", "tool_call_id": call.id, "content": text_out}));
        }

        if slot.cancel.is_cancelled() {
            push_event(Some(&app), &slot, json!({"type": "warn", "message": "已手动停止生成"}));
            break;
        }
    }

    let final_tokens = session_tokens(&sess.messages, &system_prompt);
    push_event(Some(&app), &slot, json!({"type": "context", "tokens": final_tokens, "limit": context_limit}));
    if !last_text.is_empty() {
        push_event(Some(&app), &slot, json!({"type": "status", "status": "done"}));
    }
    finish(&slot);
    let _ = now_unix;
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn extract_text_from_array_parts() {
        let delta = json!({"content": [{"type": "text", "text": "数组"}, {"type": "text", "text": "正文"}]});
        assert_eq!(extract_delta_text(&delta, &json!({})), "数组正文");
    }

    #[test]
    fn empty_stream_text_delta_recovers_via_nonstream() {
        tauri::async_runtime::block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let hits_clone = hits.clone();

            let server = tauri::async_runtime::spawn(async move {
                for _ in 0..2 {
                    let (mut sock, _) = listener.accept().await.unwrap();
                    let mut req_buf = Vec::new();
                    let mut tmp = [0u8; 2048];
                    loop {
                        let n = sock.read(&mut tmp).await.unwrap();
                        if n == 0 { break; }
                        req_buf.extend_from_slice(&tmp[..n]);
                        if let Some(header_end_pos) = req_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let header_end = header_end_pos + 4;
                            let hdrs = String::from_utf8_lossy(&req_buf[..header_end]).to_string();
                            let mut clen = 0usize;
                            for line in hdrs.lines() {
                                let low = line.to_lowercase();
                                if low.starts_with("content-length:") {
                                    clen = line[15..].trim().parse().unwrap_or(0);
                                }
                            }
                            if req_buf.len() >= header_end + clen { break; }
                        }
                    }
                    let body_str = String::from_utf8_lossy(&req_buf).to_string();
                    if body_str.contains("\"stream\":false") {
                        hits_clone.fetch_add(10, std::sync::atomic::Ordering::SeqCst);
                        let resp_body = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"兜底恢复正文内容"},"finish_reason":"stop"}]}"#;
                        let raw = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", resp_body.len(), resp_body);
                        sock.write_all(raw.as_bytes()).await.unwrap();
                    } else {
                        hits_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let sse = "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"思考A\"}}]}\n\n\
                                   data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"思考B\"}}]}\n\n\
                                   data: {\"choices\":[{\"index\":0,\"finish_reason\":\"stop\",\"delta\":{}}]}\n\n\
                                   data: [DONE]\n\n";
                        let raw = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", sse.len(), sse);
                        sock.write_all(raw.as_bytes()).await.unwrap();
                    }
                }
            });

            let slot = JobSlot {
                job_id: "job_test".into(),
                session_id: "ses_test".into(),
                events: std::sync::Mutex::new(Vec::new()),
                done: std::sync::atomic::AtomicBool::new(false),
                cancel: CancellationToken::new(),
            };
            let http = http_client_for_llm();
            let base = format!("http://127.0.0.1:{port}");
            let turn = stream_turn(
                None, &http, &base, "fake-key", "test-model", "ses_test",
                &[json!({"role":"user","content":"hi"})], &json!([]),
                &CancellationToken::new(), &slot,
            ).await.unwrap();
            assert_eq!(turn.text, "");
            assert!(turn.thinking.contains("思考A"));
            let recovered = complete_nonstream_messages(
                &http, &base, "fake-key", "test-model", "ses_test",
                &[json!({"role":"user","content":"hi"})],
            ).await.unwrap();
            assert_eq!(recovered, "兜底恢复正文内容");
            assert!(hits.load(std::sync::atomic::Ordering::SeqCst) >= 11);
            server.await.unwrap();
        });
    }
}

