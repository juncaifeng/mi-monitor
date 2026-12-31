use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::Manager;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThresholdRule {
    pub id: String,
    pub name: String,
    /// active_p1 | active_p1p2 | active_p3plus | active_total | cms_active
    /// | sls_firing | sls_rule_errors | new_p2plus_window
    pub metric: String,
    /// gte | gt
    pub op: String,
    pub value: i64,
    pub window_min: u32,
    pub cooldown_min: u32,
    pub enabled: bool,
    pub notify: bool,
}

impl ThresholdRule {
    fn new(
        id: &str,
        name: &str,
        metric: &str,
        op: &str,
        value: i64,
        window_min: u32,
        cooldown_min: u32,
    ) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            metric: metric.to_string(),
            op: op.to_string(),
            value,
            window_min,
            cooldown_min,
            enabled: true,
            notify: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub ak: String,
    pub sk: String,
    pub region: String,
    pub interval_secs: u64,
    pub window_hours: u32,
    pub enable_arms: bool,
    pub enable_cms: bool,
    pub enable_sls: bool,
    /// ARMS Prometheus MQ backlog source
    pub enable_prom: bool,
    pub prom_region: String,
    pub prom_instance_id: String,
    pub prom_uid: String,
    pub prom_product: String,
    pub prom_query: String,
    pub prom_top_query: String,
    /// Agent service used by the "deep analysis" drawer.
    pub agent_url: String,
    pub agent_token: String,
    /// Global hotkey that summons the standalone chat window.
    pub chat_hotkey: String,
    pub config_version: u32,
    pub autostart: bool,
    pub thresholds: Vec<ThresholdRule>,
    pub window_pos: Option<(i32, i32)>,
    /// Agent mode: "external" (Python agent-service over HTTP) or "local" (built-in Rust agent).
    #[serde(default = "default_agent_mode")]
    pub agent_mode: String,
    #[serde(default = "default_llm_base_url")]
    pub llm_base_url: String,
    #[serde(default = "default_llm_model")]
    pub llm_model: String,
    #[serde(default)]
    pub llm_api_key: String,
    #[serde(default = "default_llm_context_window")]
    pub llm_context_window: u32,
    #[serde(default = "default_agent_max_steps")]
    pub agent_max_steps: u32,
    /// Runbook auto-execution authorization for the built-in Agent (off by default).
    #[serde(default)]
    pub runbook_auto_enabled: bool,
    /// Runbook IDs the agent is allowed to execute without manual confirmation.
    #[serde(default)]
    pub runbook_auto_ids: Vec<String>,
    /// Target allowlist in "namespace/deployment" format (empty = allow none automatically).
    #[serde(default)]
    pub runbook_auto_targets: Vec<String>,
    /// Unix timestamp when current auto-execution grant expires (0 = expired/none).
    #[serde(default)]
    pub runbook_auto_expire_at: i64,
    /// Hard ceiling for auto-scaled replica count.
    #[serde(default = "default_rb_max_replicas")]
    pub runbook_scale_max_replicas: i64,
    /// Max replica increase per single auto-scaling runbook execution.
    #[serde(default = "default_rb_max_delta")]
    pub runbook_scale_max_delta: i64,
    /// Cooldown minutes between auto-scaling runs on the same deployment.
    #[serde(default = "default_rb_cooldown")]
    pub runbook_scale_cooldown_min: i64,
    /// Auto mode only allows scale-up (never scale down). Always true for safety.
    #[serde(default = "default_rb_deny_scale_down")]
    pub runbook_scale_deny_scale_down: bool,
    /// OpenAPI meta tool scope mode: "whitelist" (default) or "open" (all read-only RPC allowed).
    #[serde(default = "default_openapi_whitelist_mode")]
    pub openapi_whitelist_mode: String,
    /// Whole products allowed in whitelist mode (product directory names, lowercase).
    #[serde(default = "default_openapi_allowed_products")]
    pub openapi_allowed_products: Vec<String>,
    /// Exact "product/Action" entries allowed in whitelist mode.
    #[serde(default)]
    pub openapi_allowed_apis: Vec<String>,
}

pub fn default_agent_mode() -> String {
    if cfg!(target_os = "android") {
        "local".to_string()
    } else {
        "external".to_string()
    }
}

pub fn default_llm_base_url() -> String {
    "https://opencode.ai/inference/go/openai/v1".to_string()
}

pub fn default_llm_model() -> String {
    "deepseek-v4.1-flash".to_string()
}

pub fn default_llm_context_window() -> u32 {
    131072
}

pub fn default_agent_max_steps() -> u32 {
    20
}
pub fn default_rb_max_replicas() -> i64 { 30 }
pub fn default_rb_max_delta() -> i64 { 10 }
pub fn default_rb_cooldown() -> i64 { 10 }
pub fn default_rb_deny_scale_down() -> bool { true }
pub fn default_openapi_whitelist_mode() -> String { "whitelist".to_string() }
pub fn default_openapi_allowed_products() -> Vec<String> {
    ["ecs", "eci", "rds", "vpc", "cms", "slb", "alb", "r-kvstore", "amqp-open"]
        .iter().map(|s| s.to_string()).collect()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ak: String::new(),
            sk: String::new(),
            region: "cn-hangzhou".to_string(),
            interval_secs: 60,
            window_hours: 24,
            enable_arms: true,
            enable_cms: true,
            enable_sls: true,
            enable_prom: true,
            prom_region: "cn-shanghai".to_string(),
            prom_instance_id: "9947fc4dfc4fb4bdc34ef721b59fca2f".to_string(),
            prom_uid: "1692851808312668".to_string(),
            prom_product: "cloud-product-amqp".to_string(),
            prom_query: "sum(rabbitmq_queue_messages_ready)".to_string(),
            prom_top_query:
                "topk(10, sum by (queueName, vHost) (rabbitmq_queue_messages_ready) > 0)"
                    .to_string(),
            agent_url: "http://127.0.0.1:8787".to_string(),
            agent_token: String::new(),
            chat_hotkey: "Ctrl+Alt+M".to_string(),
            config_version: 1,
            autostart: false,
            thresholds: vec![
                ThresholdRule::new("p1-active", "P1 活跃告警", "active_p1", "gte", 1, 0, 30),
                ThresholdRule::new(
                    "p2plus-window",
                    "30 分钟内新增 P2+ 告警",
                    "new_p2plus_window",
                    "gte",
                    5,
                    30,
                    30,
                ),
                ThresholdRule::new("sls-firing", "SLS 触发中告警", "sls_firing", "gte", 1, 0, 30),
                ThresholdRule::new(
                    "sls-rule-error",
                    "SLS 规则执行报错",
                    "sls_rule_errors",
                    "gte",
                    1,
                    0,
                    60,
                ),
                ThresholdRule::new("mq-backlog", "MQ 积压数", "mq_backlog", "gte", 100, 0, 30),
            ],
            window_pos: None,
            agent_mode: default_agent_mode(),
            llm_base_url: default_llm_base_url(),
            llm_model: default_llm_model(),
            llm_api_key: String::new(),
            llm_context_window: default_llm_context_window(),
            agent_max_steps: default_agent_max_steps(),
            runbook_auto_enabled: false,
            runbook_auto_ids: Vec::new(),
            runbook_auto_targets: Vec::new(),
            runbook_auto_expire_at: 0,
            runbook_scale_max_replicas: default_rb_max_replicas(),
            runbook_scale_max_delta: default_rb_max_delta(),
            runbook_scale_cooldown_min: default_rb_cooldown(),
            runbook_scale_deny_scale_down: true,
            openapi_whitelist_mode: default_openapi_whitelist_mode(),
            openapi_allowed_products: default_openapi_allowed_products(),
            openapi_allowed_apis: Vec::new(),
        }
    }
}

fn config_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join("settings.json"))
}

/// Settings path used before the identifier was made Android-safe
/// (`com.juncaifeng.mi-monitor` -> `com.juncaifeng.mimonitor`).
fn legacy_config_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    let current = config_path(app)?;
    let dir = current.parent()?;
    let root = dir.parent()?;
    Some(root.join("com.juncaifeng.mi-monitor").join("settings.json"))
}

pub fn load(app: &tauri::AppHandle) -> AppConfig {
    if let Some(path) = config_path(app) {
        // First run with the new identifier: copy settings from the old path.
        if !path.exists() {
            if let Some(legacy) = legacy_config_path(app) {
                if legacy.exists() {
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::copy(&legacy, &path);
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&text) {
                // v0 -> v1: add the MQ backlog threshold rule.
                if cfg.config_version == 0 {
                    if !cfg.thresholds.iter().any(|r| r.metric == "mq_backlog") {
                        cfg.thresholds.push(ThresholdRule::new(
                            "mq-backlog",
                            "MQ 积压数",
                            "mq_backlog",
                            "gte",
                            100,
                            0,
                            30,
                        ));
                    }
                    cfg.config_version = 1;
                }
                return cfg;
            }
        }
    }
    AppConfig::default()
}

pub fn save(app: &tauri::AppHandle, cfg: &AppConfig) -> Result<(), String> {
    let path = config_path(app).ok_or("无法定位配置目录")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let text = serde_json::to_string_pretty(cfg).map_err(|e| format!("序列化配置失败: {e}"))?;
    std::fs::write(&path, &text).map_err(|e| format!("写入配置失败: {e}"))?;
    // Android: the foreground service reads settings.json from the app data
    // dir (filesDir) directly, so keep a copy there.
    #[cfg(target_os = "android")]
    {
        if let Ok(dir) = app.path().app_data_dir() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("settings.json"), &text);
        }
    }
    Ok(())
}
