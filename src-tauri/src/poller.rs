use crate::aliyun::{
    cst_now, cst_start, pick_alert_project, prom_queues, prom_scalar, sls_error_row_to_item,
    sls_row_to_item, AliyunClient, SLS_ERROR_QUERY, SLS_FIRING_QUERY,
};
use crate::config::AppConfig;
use crate::model::{Dashboard, MqStats, SourceStats, Totals};
use crate::state::AppState;
use crate::threshold;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

pub async fn run(app: AppHandle) {
    loop {
        let cfg = {
            let state = app.state::<AppState>();
            let guard = state.config.read().unwrap();
            guard.clone()
        };
        let started = std::time::Instant::now();
        poll_once(&app, &cfg).await;
        let interval = cfg.interval_secs.clamp(15, 3600);
        let elapsed = started.elapsed().as_secs();
        tokio::time::sleep(std::time::Duration::from_secs(
            interval.saturating_sub(elapsed),
        ))
        .await;
    }
}

fn set_error(app: &AppHandle, msg: String) {
    let state = app.state::<AppState>();
    let snapshot = {
        let mut dash = state.dashboard.write().unwrap();
        dash.error = Some(msg);
        dash.poll_ok = false;
        dash.last_poll = Some(chrono::Local::now().format("%H:%M:%S").to_string());
        dash.clone()
    };
    let _ = app.emit("dashboard-update", snapshot);
}

pub async fn poll_once(app: &AppHandle, cfg: &AppConfig) {
    if cfg.ak.is_empty() || cfg.sk.is_empty() {
        set_error(app, "未配置 AK/SK，请在设置中填写".into());
        return;
    }

    let state = app.state::<AppState>();
    let client = AliyunClient::new(state.http.clone(), cfg.ak.clone(), cfg.sk.clone());
    let now_secs = chrono::Utc::now().timestamp();
    let window_hours = cfg.window_hours.clamp(1, 168) as i64;
    let start_ms = (now_secs - window_hours * 3600) * 1000;
    let end_ms = now_secs * 1000;

    let mut errors: Vec<String> = Vec::new();
    let mut all_alerts = Vec::new();
    let mut arms_stats = SourceStats::default();
    let mut cms_stats = SourceStats::default();
    let mut sls_stats = SourceStats::default();
    let mut sls_firing_names: Vec<String> = Vec::new();
    let mut sls_error_names: Vec<String> = Vec::new();

    // ---- ARMS ----
    if cfg.enable_arms {
        let start = cst_start(window_hours);
        let end = cst_now();
        match client.arms_events(&cfg.region, &start, &end).await {
            Ok((items, total)) => {
                // ARMS returns one row per evaluation/event, so dedupe by
                // (alert name, severity) to count distinct active alerts.
                let mut seen: std::collections::HashSet<(String, String)> =
                    std::collections::HashSet::new();
                for item in &items {
                    if item.status == "active"
                        && seen.insert((item.title.clone(), item.severity.clone()))
                    {
                        match item.severity.as_str() {
                            "P1" => arms_stats.active_p1 += 1,
                            "P2" => arms_stats.active_p2 += 1,
                            "P3" | "P4" => arms_stats.active_p3plus += 1,
                            _ => {}
                        }
                    }
                }
                arms_stats.total_24h = total;
                all_alerts.extend(items);
            }
            Err(e) => errors.push(format!("ARMS: {e}")),
        }
    }

    // ---- CMS ----
    if cfg.enable_cms {
        match client.cms_alert_logs(&cfg.region, start_ms, end_ms).await {
            Ok((items, mut stats)) => {
                if let Ok(levels) = client.cms_alert_counts(&cfg.region, start_ms, end_ms).await {
                    let total: u32 = levels
                        .iter()
                        .filter(|(level, _)| level != "OK")
                        .map(|(_, count)| *count)
                        .sum();
                    if total > 0 {
                        stats.total_24h = total;
                    }
                }
                cms_stats = stats;
                all_alerts.extend(items);
            }
            Err(e) => errors.push(format!("CMS: {e}")),
        }
    }

    // ---- SLS ----
    if cfg.enable_sls {
        let cached = state.sls_project.read().unwrap().clone();
        let project = match cached {
            Some(p) => Some(p),
            None => match client.sls_list_projects(&cfg.region).await {
                Ok(names) => {
                    let found = pick_alert_project(&names, &cfg.region);
                    if let Some(ref p) = found {
                        *state.sls_project.write().unwrap() = Some(p.clone());
                    }
                    found
                }
                Err(e) => {
                    errors.push(format!("SLS 项目发现: {e}"));
                    None
                }
            },
        };

        if let Some(project) = project {
            let from = now_secs - 900;
            let to = now_secs;
            match client
                .sls_get_logs(&project, &cfg.region, from, to, SLS_FIRING_QUERY, 50)
                .await
            {
                Ok(rows) => {
                    for row in rows {
                        if let Some(item) = sls_row_to_item(&row, now_secs) {
                            match item.severity.as_str() {
                                "P1" => sls_stats.active_p1 += 1,
                                "P2" => sls_stats.active_p2 += 1,
                                "P3" | "P4" => sls_stats.active_p3plus += 1,
                                _ => {}
                            }
                            sls_firing_names.push(item.title.clone());
                            all_alerts.push(item);
                        }
                    }
                }
                Err(e) => errors.push(format!("SLS 触发告警: {e}")),
            }
            match client
                .sls_get_logs(&project, &cfg.region, from, to, SLS_ERROR_QUERY, 20)
                .await
            {
                Ok(rows) => {
                    for row in rows {
                        if let Some(item) = sls_error_row_to_item(&row, now_secs) {
                            sls_error_names.push(item.title.clone());
                            all_alerts.push(item);
                        }
                    }
                }
                Err(e) => errors.push(format!("SLS 规则报错: {e}")),
            }
        }
    }

    // ---- MQ backlog via ARMS Prometheus ----
    let mut mq_stats = MqStats::default();
    if cfg.enable_prom && !cfg.prom_instance_id.trim().is_empty() && !cfg.prom_uid.trim().is_empty()
    {
        match fetch_mq(&client, &state, &cfg).await {
            Ok(mq) => mq_stats = mq,
            Err(e) => errors.push(format!("MQ: {e}")),
        }
    }

    // Rolling 24h firing-name set for SLS activity stats.
    {
        let mut seen = state.sls_firing_names_24h.lock().unwrap();
        for name in &sls_firing_names {
            seen.insert(name.clone(), now_secs);
        }
        let cutoff = now_secs - 86400;
        seen.retain(|_, ts| *ts >= cutoff);
        sls_stats.total_24h = seen.len() as u32;
    }
    let sls_firing_total = sls_firing_names.len() as u32;
    let sls_error_total = sls_error_names.len() as u32;
    let cms_active = cms_stats.active_p1 + cms_stats.active_p2 + cms_stats.active_p3plus;

    let active_p1 = arms_stats.active_p1 + cms_stats.active_p1 + sls_stats.active_p1;
    let active_p2 = arms_stats.active_p2 + cms_stats.active_p2 + sls_stats.active_p2;
    let active_p3plus =
        arms_stats.active_p3plus + cms_stats.active_p3plus + sls_stats.active_p3plus;
    let totals = Totals {
        active_p1,
        active_p2,
        active_p3plus,
        active_total: active_p1 + active_p2 + active_p3plus,
        sls_firing: sls_firing_total,
        sls_rule_errors: sls_error_total,
        cms_active,
    };

    all_alerts.sort_by(|a, b| b.ts.cmp(&a.ts));
    // Keep only the latest row per (source, alert name, severity) so the
    // feed shows current state per alert rule instead of duplicate events.
    let mut seen_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    all_alerts.retain(|item| {
        seen_keys.insert(format!("{}|{}|{}", item.source, item.title, item.severity))
            && seen_ids.insert(item.id.clone())
    });
    all_alerts.truncate(80);

    let tray_text = format!(
        "mi-monitor | P1:{} P2:{} P3+:{} | SLS 触发:{} | MQ 积压:{:.0}",
        totals.active_p1, totals.active_p2, totals.active_p3plus, sls_firing_total,
        mq_stats.backlog
    );

    let dashboard = Dashboard {
        last_poll: Some(chrono::Local::now().format("%H:%M:%S").to_string()),
        poll_ok: errors.is_empty(),
        error: if errors.is_empty() {
            None
        } else {
            Some(errors.join("；"))
        },
        arms: arms_stats,
        cms: cms_stats,
        sls: sls_stats,
        alerts: all_alerts,
        totals,
        mq: mq_stats,
    };

    // ---- threshold engine ----
    let triggered = {
        let mut last_fired = state.last_fired.lock().unwrap();
        threshold::evaluate(cfg, &dashboard, &dashboard.alerts, &mut last_fired, now_secs)
    };
    for t in triggered {
        let _ = app
            .notification()
            .builder()
            .title(format!("mi-monitor | {}", t.rule.name))
            .body(format!(
                "当前值 {}，阈值 {} {}",
                t.current, t.rule.op, t.rule.value
            ))
            .show();
    }

    let snapshot = dashboard.clone();
    *state.dashboard.write().unwrap() = dashboard;
    let _ = app.emit("dashboard-update", snapshot);

    #[cfg(not(target_os = "android"))]
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(tray_text));
    }
    #[cfg(target_os = "android")]
    let _ = tray_text;
}

/// Fetch the MQ backlog total plus top queues from the ARMS Prometheus API.
/// The API token is cached in AppState for 30 minutes.
async fn fetch_mq(
    client: &AliyunClient,
    state: &AppState,
    cfg: &AppConfig,
) -> Result<MqStats, String> {
    let now = chrono::Utc::now().timestamp();
    let token = {
        let cached = state.prom_token.read().unwrap().clone();
        match cached {
            Some((token, fetched_at)) if now - fetched_at < 1800 => token,
            _ => {
                let token = client.prom_token(&cfg.prom_region).await?;
                *state.prom_token.write().unwrap() = Some((token.clone(), now));
                token
            }
        }
    };

    let total = client
        .prom_query(
            &cfg.prom_region,
            &cfg.prom_instance_id,
            &cfg.prom_uid,
            &cfg.prom_product,
            &token,
            &cfg.prom_query,
        )
        .await?;
    let backlog = prom_scalar(&total).unwrap_or(0.0);

    let mut queues = Vec::new();
    if !cfg.prom_top_query.trim().is_empty() {
        if let Ok(value) = client
            .prom_query(
                &cfg.prom_region,
                &cfg.prom_instance_id,
                &cfg.prom_uid,
                &cfg.prom_product,
                &token,
                &cfg.prom_top_query,
            )
            .await
        {
            queues = prom_queues(&value);
        }
    }

    Ok(MqStats { backlog, queues })
}
