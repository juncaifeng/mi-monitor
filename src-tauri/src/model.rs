use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SourceStats {
    pub active_p1: u32,
    pub active_p2: u32,
    pub active_p3plus: u32,
    pub total_24h: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertItem {
    pub id: String,
    /// arms | cms | sls
    pub source: String,
    /// P1 | P2 | P3 | P4 | info
    pub severity: String,
    /// active | firing | resolved | silenced | error
    pub status: String,
    pub title: String,
    pub instance: Option<String>,
    /// unix seconds
    pub ts: i64,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Totals {
    pub active_p1: u32,
    pub active_p2: u32,
    pub active_p3plus: u32,
    pub active_total: u32,
    pub sls_firing: u32,
    pub sls_rule_errors: u32,
    pub cms_active: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MqQueue {
    pub queue: String,
    pub vhost: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MqStats {
    /// total backlog (sum of rabbitmq_queue_messages_ready)
    pub backlog: f64,
    /// top queues by backlog
    pub queues: Vec<MqQueue>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Dashboard {
    pub last_poll: Option<String>,
    pub poll_ok: bool,
    pub error: Option<String>,
    pub arms: SourceStats,
    pub cms: SourceStats,
    pub sls: SourceStats,
    pub alerts: Vec<AlertItem>,
    pub totals: Totals,
    pub mq: MqStats,
}

/// Navigation intent used when opening the workbench window.
/// `seq` increments on every open request so the webview can dedupe events.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkbenchIntent {
    pub view: Option<String>,
    pub alert: Option<String>,
    pub skill: Option<String>,
    pub prompt: Option<String>,
    pub seq: u64,
}
