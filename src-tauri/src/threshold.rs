use crate::config::{AppConfig, ThresholdRule};
use crate::model::{AlertItem, Dashboard};
use std::collections::HashMap;

pub struct Triggered {
    pub rule: ThresholdRule,
    pub current: i64,
}

pub fn metric_value(
    metric: &str,
    window_min: u32,
    dash: &Dashboard,
    alerts: &[AlertItem],
    now: i64,
) -> i64 {
    match metric {
        "active_p1" => dash.totals.active_p1 as i64,
        "active_p1p2" => (dash.totals.active_p1 + dash.totals.active_p2) as i64,
        "active_p3plus" => dash.totals.active_p3plus as i64,
        "active_total" => dash.totals.active_total as i64,
        "cms_active" => dash.totals.cms_active as i64,
        "sls_firing" => dash.totals.sls_firing as i64,
        "sls_rule_errors" => dash.totals.sls_rule_errors as i64,
        "mq_backlog" => dash.mq.backlog.round() as i64,
        "new_p2plus_window" => {
            let cutoff = now - (window_min.max(1) as i64) * 60;
            alerts
                .iter()
                .filter(|a| a.ts >= cutoff && (a.severity == "P1" || a.severity == "P2"))
                .count() as i64
        }
        _ => 0,
    }
}

pub fn evaluate(
    cfg: &AppConfig,
    dash: &Dashboard,
    alerts: &[AlertItem],
    last_fired: &mut HashMap<String, i64>,
    now: i64,
) -> Vec<Triggered> {
    let mut out = Vec::new();
    for rule in cfg.thresholds.iter().filter(|r| r.enabled && r.notify) {
        let current = metric_value(&rule.metric, rule.window_min, dash, alerts, now);
        let hit = match rule.op.as_str() {
            "gte" => current >= rule.value,
            "gt" => current > rule.value,
            _ => false,
        };
        if !hit {
            continue;
        }
        let cooldown = (rule.cooldown_min as i64).max(0) * 60;
        let last = last_fired.get(&rule.id).copied().unwrap_or(0);
        if now - last < cooldown {
            continue;
        }
        last_fired.insert(rule.id.clone(), now);
        out.push(Triggered {
            rule: rule.clone(),
            current,
        });
    }
    out
}
