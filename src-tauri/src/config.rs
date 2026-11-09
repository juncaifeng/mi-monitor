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
pub struct AppConfig {
    pub ak: String,
    pub sk: String,
    pub region: String,
    pub interval_secs: u64,
    pub window_hours: u32,
    pub enable_arms: bool,
    pub enable_cms: bool,
    pub enable_sls: bool,
    pub autostart: bool,
    pub thresholds: Vec<ThresholdRule>,
    pub window_pos: Option<(i32, i32)>,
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
            ],
            window_pos: None,
        }
    }
}

fn config_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join("settings.json"))
}

pub fn load(app: &tauri::AppHandle) -> AppConfig {
    if let Some(path) = config_path(app) {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&text) {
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
    std::fs::write(&path, text).map_err(|e| format!("写入配置失败: {e}"))
}
