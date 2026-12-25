use crate::config::AppConfig;
use crate::model::{Dashboard, WorkbenchIntent};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, RwLock};
use std::time::Duration;

pub struct AppState {
    pub config: RwLock<AppConfig>,
    pub dashboard: RwLock<Dashboard>,
    /// rule id -> last fired unix seconds
    pub last_fired: Mutex<HashMap<String, i64>>,
    /// auto-discovered SLS alert-center project
    pub sls_project: RwLock<Option<String>>,
    /// SLS alert names seen firing in the last 24h (name -> last seen unix secs)
    pub sls_firing_names_24h: Mutex<HashMap<String, i64>>,
    pub http: reqwest::Client,
    /// cached Prometheus API token: (token, fetched unix secs)
    pub prom_token: RwLock<Option<(String, i64)>>,
    /// latest navigation intent for the workbench window (survives cold start)
    pub workbench_intent: Mutex<WorkbenchIntent>,
    /// guards against overlapping manual dashboard refreshes
    pub refreshing: AtomicBool,
    /// in-memory jobs for the built-in Rust agent (event log + cancellation token)
    pub agent_jobs: crate::agent::JobsMap,
}

impl AppState {
    pub fn new(config: AppConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            config: RwLock::new(config),
            dashboard: RwLock::new(Dashboard::default()),
            last_fired: Mutex::new(HashMap::new()),
            sls_project: RwLock::new(None),
            sls_firing_names_24h: Mutex::new(HashMap::new()),
            http,
            prom_token: RwLock::new(None),
            workbench_intent: Mutex::new(WorkbenchIntent::default()),
            refreshing: AtomicBool::new(false),
            agent_jobs: crate::agent::default_jobs_map(),
        }
    }
}
