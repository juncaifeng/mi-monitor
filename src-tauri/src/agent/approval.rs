//! Pure whitelist matching, session-scoped approvals and pending-request state machine.
//! Zero Tauri dependencies so this module can be unit-tested standalone.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::Notify;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    Once,
    Session,
    Whitelist,
    Reject,
    Timeout,
}

pub fn normalize_product(p: &str) -> String {
    p.trim().to_ascii_lowercase()
}

pub fn normalize_action_key(product: &str, action: &str) -> String {
    format!("{}/{}", normalize_product(product), action.trim().to_ascii_lowercase())
}

fn norm_cmp(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

/// Pure check: is a read-only interface inside the configured whitelist?
pub fn is_api_whitelisted(
    mode: &str,
    allowed_products: &[String],
    allowed_apis: &[String],
    product: &str,
    action: &str,
) -> bool {
    if mode.eq_ignore_ascii_case("open") {
        return true;
    }
    let p_norm = normalize_product(product);
    let p_compact = norm_cmp(product);
    for prod in allowed_products {
        if normalize_product(prod) == p_norm || norm_cmp(prod) == p_compact {
            return true;
        }
    }
    for entry in allowed_apis {
        let parts: Vec<&str> = entry.trim().split('/').collect();
        if parts.len() >= 2 {
            let e_prod = norm_cmp(parts[0]);
            let e_act = norm_cmp(parts[parts.len() - 1]);
            let p_c = norm_cmp(product);
            let a_c = norm_cmp(action);
            if e_prod == p_c && e_act == a_c {
                return true;
            }
        }
    }
    false
}

// ── Session-scoped temporary approvals (in-memory only) ──────────────────────

fn session_set() -> &'static Mutex<HashSet<String>> {
    static S: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashSet::new()))
}

fn lock_session() -> std::sync::MutexGuard<'static, HashSet<String>> {
    session_set().lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_session_approved(product: &str, action: &str) -> bool {
    lock_session().contains(&normalize_action_key(product, action))
}

pub fn add_session_approval(product: &str, action: &str) {
    lock_session().insert(normalize_action_key(product, action));
}

pub fn clear_session_approvals() {
    lock_session().clear();
}

pub fn session_approved_list() -> Vec<String> {
    let mut v: Vec<String> = lock_session().iter().cloned().collect();
    v.sort();
    v
}

// ── Pending request slots & real-time wake-up state machine ──────────────────

pub struct PendingSlot {
    pub state: Arc<Mutex<Option<ApprovalDecision>>>,
    pub notify: Arc<Notify>,
    pub product: String,
    pub action: String,
}

fn pending_map() -> &'static Mutex<HashMap<String, Arc<PendingSlot>>> {
    static P: OnceLock<Mutex<HashMap<String, Arc<PendingSlot>>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_pending() -> std::sync::MutexGuard<'static, HashMap<String, Arc<PendingSlot>>> {
    pending_map().lock().unwrap_or_else(|e| e.into_inner())
}

#[allow(dead_code)]
pub fn pending_count() -> usize {
    lock_pending().len()
}

pub fn create_pending(product: &str, action: &str) -> (String, Arc<PendingSlot>) {
    let request_id = format!("req-{}", uuid::Uuid::new_v4().simple());
    let slot = Arc::new(PendingSlot {
        state: Arc::new(Mutex::new(None)),
        notify: Arc::new(Notify::new()),
        product: product.to_string(),
        action: action.to_string(),
    });
    {
        let mut map = lock_pending();
        if map.len() > 50 {
            if let Some(first_key) = map.keys().next().cloned() {
                map.remove(&first_key);
            }
        }
        map.insert(request_id.clone(), slot.clone());
    }
    (request_id, slot)
}

pub fn remove_pending(request_id: &str) {
    lock_pending().remove(request_id);
}

/// Look up product/action for a pending request id (used before persisting whitelist).
pub fn pending_target(request_id: &str) -> Option<(String, String)> {
    let map = lock_pending();
    map.get(request_id).map(|s| (s.product.clone(), s.action.clone()))
}

pub fn resolve_request(request_id: &str, decision: ApprovalDecision) -> bool {
    let slot = {
        let map = lock_pending();
        map.get(request_id).cloned()
    };
    if let Some(slot) = slot {
        if let Ok(mut st) = slot.state.lock() {
            if st.is_some() {
                return false; // already resolved
            }
            *st = Some(decision);
        }
        slot.notify.notify_waiters();
        true
    } else {
        false
    }
}

pub async fn await_decision(slot: &Arc<PendingSlot>, timeout_secs: u64) -> ApprovalDecision {
    let deadline = Duration::from_secs(timeout_secs);
    let start = std::time::Instant::now();
    loop {
        if let Ok(g) = slot.state.lock() {
            if let Some(d) = g.clone() {
                return d;
            }
        }
        let remaining = deadline.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return ApprovalDecision::Timeout;
        }
        let slice = remaining.min(Duration::from_millis(250));
        tokio::select! {
            _ = slot.notify.notified() => {}
            _ = tokio::time::sleep(slice) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelist_matching_rules() {
        let prods = vec!["ecs".to_string(), "r-kvstore".to_string()];
        let apis = vec!["polardb/DescribeDBClusters".to_string()];
        assert!(is_api_whitelisted("whitelist", &prods, &apis, "ecs", "DescribeInstances"));
        assert!(is_api_whitelisted("whitelist", &prods, &apis, "polardb", "DescribeDBClusters"));
        assert!(is_api_whitelisted("whitelist", &prods, &apis, "PolarDB", "describedbclusters"));
        assert!(!is_api_whitelisted("whitelist", &prods, &apis, "bssopenapi", "DescribeInstanceBill"));
        assert!(is_api_whitelisted("open", &[], &[], "bssopenapi", "DescribeInstanceBill"));
    }

    #[test]
    fn session_approvals_work() {
        clear_session_approvals();
        assert!(!is_session_approved("nas", "DescribeFileSystems"));
        add_session_approval("nas", "DescribeFileSystems");
        assert!(is_session_approved("NAS", "describefilesystems"));
        assert_eq!(session_approved_list().len(), 1);
        clear_session_approvals();
        assert!(session_approved_list().is_empty());
    }

    #[tokio::test]
    async fn async_await_decision_wakes_immediately_and_once_only() {
        let (id, slot) = create_pending("rds", "DescribeDBInstances");
        let slot_clone = slot.clone();
        let waiter = tokio::spawn(async move { await_decision(&slot_clone, 10).await });

        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(resolve_request(&id, ApprovalDecision::Session));
        // Second resolve returns false (already resolved, first decision wins)
        assert!(!resolve_request(&id, ApprovalDecision::Reject));
        let got = waiter.await.unwrap();
        assert_eq!(got, ApprovalDecision::Session);
        remove_pending(&id);
        assert!(pending_target(&id).is_none());
    }

    #[tokio::test]
    async fn async_await_timeout_returns_timeout() {
        let (id, slot) = create_pending("nas", "DescribeFileSystems");
        let t0 = std::time::Instant::now();
        let got = await_decision(&slot, 1).await;
        assert_eq!(got, ApprovalDecision::Timeout);
        assert!(t0.elapsed() >= Duration::from_millis(950));
        remove_pending(&id);
    }
}