use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredMessage {
    pub role: String, // user | assistant | tool | summary
    pub content: String,
    #[serde(default)]
    pub compacted: bool,
    #[serde(default)]
    pub created_at: f64,
    #[serde(default)]
    pub meta: Value,
    /// Native OpenAI message JSON used when building LLM history.
    #[serde(default)]
    pub llm: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub created_at: f64,
    pub updated_at: f64,
    #[serde(default)]
    pub messages: Vec<StoredMessage>,
}

pub fn now_ts() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn new_id(prefix: &str) -> String {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}_{:x}", n)
}

pub fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn sessions_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("agent_sessions")
}

fn session_path(data_dir: &Path, id: &str) -> Result<PathBuf, String> {
    if !safe_id(id) {
        return Err("非法会话 ID".to_string());
    }
    Ok(sessions_dir(data_dir).join(format!("{id}.json")))
}

pub fn save_session(data_dir: &Path, s: &Session) -> Result<(), String> {
    let path = session_path(data_dir, &s.id)?;
    let dir = path.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建会话目录失败: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string(s).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| format!("写入会话失败: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("替换会话文件失败: {e}"))?;
    Ok(())
}

pub fn load_session(data_dir: &Path, id: &str) -> Result<Session, String> {
    let path = session_path(data_dir, id)?;
    let text = std::fs::read_to_string(&path).map_err(|_| "会话不存在".to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("会话解析失败: {e}"))
}

pub fn list_sessions(data_dir: &Path) -> Vec<Value> {
    let dir = sessions_dir(data_dir);
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(s) = serde_json::from_str::<Session>(&text) {
                    out.push(json!({
                        "id": s.id,
                        "title": s.title,
                        "created_at": s.created_at,
                        "updated_at": s.updated_at,
                    }));
                }
            }
        }
    }
    out.sort_by(|a, b| {
        let ta = a.get("updated_at").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let tb = b.get("updated_at").and_then(|v| v.as_f64()).unwrap_or(0.0);
        tb.partial_cmp(&ta).unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

pub fn delete_session(data_dir: &Path, id: &str) -> Result<(), String> {
    let path = session_path(data_dir, id)?;
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("删除会话失败: {e}"))?;
    }
    Ok(())
}

/// CJK chars ≈ 1 token, others ≈ 1/4 token (same as agent-service tokens.py).
pub fn estimate_tokens(text: &str) -> usize {
    let cjk = text.chars().filter(|&c| ('\u{4e00}'..='\u{9fff}').contains(&c)).count();
    let total = text.chars().count();
    cjk + (total - cjk) / 4
}

pub fn session_tokens(messages: &[StoredMessage], system_prompt: &str) -> usize {
    let mut total = estimate_tokens(system_prompt);
    for m in messages {
        if m.compacted || m.role == "tool" {
            continue;
        }
        total += estimate_tokens(&m.content) + 8;
    }
    total
}

/// Build OpenAI message list from stored session (active messages + latest summary).
pub fn build_llm_history(messages: &[StoredMessage]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    // Only include the most recent summary and messages after it that are not compacted
    let mut start_idx = 0;
    for (i, m) in messages.iter().enumerate() {
        if m.role == "summary" && !m.compacted {
            start_idx = i;
        }
    }
    for m in &messages[start_idx..] {
        if m.compacted || m.role == "tool" {
            continue;
        }
        if m.role == "summary" {
            out.push(json!({"role": "user", "content": format!("[此前调查对话摘要]\n{}", m.content)}));
            continue;
        }
        if m.llm.is_object() && m.llm.get("role").is_some() {
            out.push(m.llm.clone());
        } else if m.role == "user" || m.role == "assistant" {
            out.push(json!({"role": m.role, "content": m.content}));
        }
    }
    // Keep only user/assistant roles with string content to avoid orphan tool_calls
    out.retain(|m| {
        let r = m.get("role").and_then(|v| v.as_str()).unwrap_or("");
        r == "user" || r == "assistant"
    });
    out
}

pub fn memory_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("memory")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_tokens_cjk_and_ascii() {
        assert_eq!(estimate_tokens("你好"), 2);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn session_file_roundtrip_and_llm_history() {
        let tmp = std::env::temp_dir().join(format!("wb-agent-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let s = Session {
            id: "ses_test1".into(),
            title: "测试会话".into(),
            created_at: 1000.0,
            updated_at: 1001.0,
            messages: vec![
                StoredMessage {
                    role: "user".into(), content: "你好".into(), compacted: false,
                    created_at: 1.0, meta: json!({}), llm: json!({"role":"user","content":"你好"}),
                },
                StoredMessage {
                    role: "assistant".into(), content: "结论A".into(), compacted: false,
                    created_at: 2.0, meta: json!({}), llm: json!({"role":"assistant","content":"结论A"}),
                },
            ],
        };
        save_session(&tmp, &s).unwrap();
        let loaded = load_session(&tmp, "ses_test1").unwrap();
        assert_eq!(loaded.title, "测试会话");
        assert_eq!(loaded.messages.len(), 2);
        let hist = build_llm_history(&loaded.messages);
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0]["role"], "user");
        // Path traversal rejected
        assert!(load_session(&tmp, "../../etc/passwd").is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}