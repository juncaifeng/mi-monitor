mod agent;
mod aliyun;
mod config;
mod crypto;
mod qrshare;
mod runbook_cmds;
mod runbooks;
use agent::approval_gate::{agent_meta_approve, agent_session_approvals_clear, openapi_whitelist_get, openapi_whitelist_set};
use agent::obs_cmds::{
    agent_meta_search, agent_meta_upstream_detail, agent_tool_catalog, agent_tool_obs,
    agent_tool_obs_clear, agent_tool_try_run,
};
use runbook_cmds::{
    list_runbooks, runbook_exec_status, runbook_execute, runbook_get_auth,
    runbook_list_clusters, runbook_precheck, runbook_set_auth,
};
mod model;
mod poller;
mod state;
mod threshold;

use state::AppState;
#[cfg(not(target_os = "android"))]
use tauri::menu::{Menu, MenuItem};
#[cfg(not(target_os = "android"))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
#[cfg(not(target_os = "android"))]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WindowEvent};

#[tauri::command]
fn get_dashboard(state: tauri::State<AppState>) -> model::Dashboard {
    state.dashboard.read().unwrap().clone()
}

#[tauri::command]
fn get_config(state: tauri::State<AppState>) -> config::AppConfig {
    state.config.read().unwrap().clone()
}

#[tauri::command]
fn save_config(
    app: AppHandle,
    state: tauri::State<AppState>,
    config: config::AppConfig,
) -> Result<(), String> {
    let mut cfg = config;
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_autostart::ManagerExt;
        if cfg.autostart {
            let _ = app.autolaunch().enable();
        } else {
            let _ = app.autolaunch().disable();
        }
        let previous_hotkey = state.config.read().unwrap().chat_hotkey.clone();
        if previous_hotkey != cfg.chat_hotkey {
            register_hotkey(&app, &cfg.chat_hotkey);
        }
    }
    if cfg.window_pos.is_none() {
        cfg.window_pos = state.config.read().unwrap().window_pos;
    }
    let region_changed = state.config.read().unwrap().region != cfg.region;
    config::save(&app, &cfg)?;
    *state.config.write().unwrap() = cfg;
    if region_changed {
        *state.sls_project.write().unwrap() = None;
    }
    Ok(())
}

#[tauri::command]
async fn test_connection(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let cfg = state.config.read().unwrap().clone();
    if cfg.ak.is_empty() || cfg.sk.is_empty() {
        return Err("请先填写 AK/SK 并保存".into());
    }
    let client = aliyun::AliyunClient::new(state.http.clone(), cfg.ak.clone(), cfg.sk.clone());
    let mut parts: Vec<String> = Vec::new();

    if cfg.enable_arms {
        let start = aliyun::cst_start(cfg.window_hours.max(1) as i64);
        let end = aliyun::cst_now();
        match client.arms_events(&cfg.region, &start, &end).await {
            Ok((v, _)) => parts.push(format!("ARMS 正常（{} 条事件）", v.len())),
            Err(e) => parts.push(format!("ARMS 失败：{e}")),
        }
    }
    if cfg.enable_cms {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let start_ms = now_ms - cfg.window_hours.max(1) as i64 * 3600 * 1000;
        match client.cms_alert_logs(&cfg.region, start_ms, now_ms).await {
            Ok((v, _)) => parts.push(format!("CMS 正常（{} 条日志）", v.len())),
            Err(e) => parts.push(format!("CMS 失败：{e}")),
        }
    }
    if cfg.enable_sls {
        match client.sls_list_projects(&cfg.region).await {
            Ok(names) => match aliyun::pick_alert_project(&names, &cfg.region) {
                Some(p) => parts.push(format!("SLS 正常（告警中心 {p}）")),
                None => parts.push("SLS 正常，但未找到 sls-alert-* 告警中心项目".to_string()),
            },
            Err(e) => parts.push(format!("SLS 失败：{e}")),
        }
    }
    if cfg.enable_prom {
        match client.prom_token(&cfg.prom_region).await {
            Ok(token) => {
                match client
                    .prom_query(
                        &cfg.prom_region,
                        &cfg.prom_instance_id,
                        &cfg.prom_uid,
                        &cfg.prom_product,
                        &token,
                        &cfg.prom_query,
                    )
                    .await
                {
                    Ok(value) => parts.push(format!(
                        "MQ 正常（积压 {:.0}）",
                        aliyun::prom_scalar(&value).unwrap_or(0.0)
                    )),
                    Err(e) => parts.push(format!("MQ 查询失败：{e}")),
                }
            }
            Err(e) => parts.push(format!("MQ Token 失败：{e}")),
        }
    }
    if parts.is_empty() {
        parts.push("未启用任何数据源".into());
    }
    Ok(parts.join("；"))
}

/// Export the current configuration as a passphrase-encrypted file.
/// The file is written to the user's Downloads directory.
#[tauri::command]
fn export_config_encrypted(
    app: AppHandle,
    state: tauri::State<AppState>,
    passphrase: String,
) -> Result<String, String> {
    use zeroize::Zeroize;

    let mut cfg = state.config.read().unwrap().clone();
    cfg.window_pos = None;
    let mut json = serde_json::to_vec(&cfg).map_err(|e| format!("序列化配置失败: {e}"))?;
    let blob = crypto::encrypt(&json, &passphrase)?;
    json.zeroize();

    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| format!("无法定位导出目录: {e}"))?;
    let path = dir.join("mi-monitor-config.mienc");
    std::fs::write(&path, &blob).map_err(|e| format!("写入文件失败: {e}"))?;
    Ok(path.display().to_string())
}

/// Import a passphrase-encrypted configuration file.
#[tauri::command]
fn import_config_encrypted(
    app: AppHandle,
    state: tauri::State<AppState>,
    bytes: Vec<u8>,
    passphrase: String,
) -> Result<(), String> {
    use zeroize::Zeroize;

    if bytes.len() > 1_048_576 {
        return Err("文件过大（上限 1 MB）".to_string());
    }

    let mut json = crypto::decrypt(&bytes, &passphrase)?;
    let parsed = serde_json::from_slice::<config::AppConfig>(&json);
    json.zeroize();
    let mut cfg = parsed.map_err(|_| "配置文件内容不正确".to_string())?;

    // Keep the local window position; it is device-specific.
    cfg.window_pos = state.config.read().unwrap().window_pos;

    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_autostart::ManagerExt;
        if cfg.autostart {
            let _ = app.autolaunch().enable();
        } else {
            let _ = app.autolaunch().disable();
        }
    }

    let region_changed = state.config.read().unwrap().region != cfg.region;
    config::save(&app, &cfg)?;
    *state.config.write().unwrap() = cfg;
    if region_changed {
        *state.sls_project.write().unwrap() = None;
    }
    Ok(())
}

// ── QR code config transfer (offline PIN code + LAN one-time link) ──────────

static QR_LAN_SERVER: std::sync::OnceLock<
    std::sync::Mutex<Option<std::sync::Arc<qrshare::LanShareServer>>>,
> = std::sync::OnceLock::new();

fn qr_lan_slot(
) -> std::sync::MutexGuard<'static, Option<std::sync::Arc<qrshare::LanShareServer>>> {
    let cell = QR_LAN_SERVER.get_or_init(|| std::sync::Mutex::new(None));
    cell.lock().unwrap_or_else(|e| e.into_inner())
}

fn apply_qr_config(
    app: &AppHandle,
    state: &tauri::State<AppState>,
    mut cfg: config::AppConfig,
) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_autostart::ManagerExt;
        if cfg.autostart {
            let _ = app.autolaunch().enable();
        } else {
            let _ = app.autolaunch().disable();
        }
        let prev_hotkey = state.config.read().unwrap().chat_hotkey.clone();
        if prev_hotkey != cfg.chat_hotkey {
            register_hotkey(app, &cfg.chat_hotkey);
        }
    }
    if cfg.window_pos.is_none() {
        cfg.window_pos = state.config.read().unwrap().window_pos;
    }
    let region_changed = state.config.read().unwrap().region != cfg.region;
    config::save(app, &cfg)?;
    *state.config.write().unwrap() = cfg;
    if region_changed {
        *state.sls_project.write().unwrap() = None;
    }
    Ok(())
}

#[derive(serde::Serialize)]
struct QrOfflineResult {
    qr_text: String,
    pin: String,
    expires_in_secs: u64,
}

#[tauri::command]
fn generate_qr_offline(
    state: tauri::State<AppState>,
) -> Result<QrOfflineResult, String> {
    let cfg = state.config.read().unwrap().clone();
    let qr = qrshare::build_offline_qr(&cfg, qrshare::DEFAULT_OFFLINE_TTL_SECS)?;
    Ok(QrOfflineResult {
        qr_text: qr.qr_text,
        pin: qr.pin,
        expires_in_secs: qr.expires_in_secs,
    })
}

#[tauri::command]
fn import_qr_offline(
    app: AppHandle,
    state: tauri::State<AppState>,
    text: String,
    pin: String,
) -> Result<String, String> {
    let val = qrshare::decrypt_offline_qr(&text, &pin, qrshare::now_unix())?;
    let mut cfg = state.config.read().unwrap().clone();
    let updated = qrshare::apply_offline_fields(&mut cfg, &val);
    if updated.is_empty() {
        return Err("二维码中没有可导入的配置字段".to_string());
    }
    apply_qr_config(&app, &state, cfg)?;
    Ok(format!("已导入 {}，下一轮轮询生效", updated.join("、")))
}

#[derive(serde::Serialize)]
struct QrLanStartResult {
    url: String,
    port: u16,
    expires_in_secs: u64,
    expires_at: i64,
}

#[tauri::command]
fn start_qr_lan_share(state: tauri::State<AppState>) -> Result<QrLanStartResult, String> {
    let cfg = state.config.read().unwrap().clone();
    let server = qrshare::start_lan_share_server(&cfg, 120)?;
    let result = QrLanStartResult {
        url: server.url.clone(),
        port: server.port,
        expires_in_secs: 120,
        expires_at: server.expires_at,
    };
    let mut slot = qr_lan_slot();
    if let Some(old) = slot.take() {
        old.stop();
    }
    *slot = Some(std::sync::Arc::new(server));
    Ok(result)
}

#[derive(serde::Serialize)]
struct QrLanStatusResult {
    active: bool,
    served: bool,
    seconds_left: u64,
}

#[tauri::command]
fn get_qr_lan_share_status() -> QrLanStatusResult {
    let mut slot = qr_lan_slot();
    if let Some(s) = slot.as_ref() {
        let left = s.seconds_left();
        if s.is_served() {
            return QrLanStatusResult {
                active: true,
                served: true,
                seconds_left: left,
            };
        }
        if left > 0 {
            return QrLanStatusResult {
                active: true,
                served: false,
                seconds_left: left,
            };
        }
    }
    if let Some(old) = slot.take() {
        old.stop();
    }
    QrLanStatusResult {
        active: false,
        served: false,
        seconds_left: 0,
    }
}

#[tauri::command]
fn stop_qr_lan_share() {
    let mut slot = qr_lan_slot();
    if let Some(s) = slot.take() {
        s.stop();
    }
}

#[tauri::command]
async fn import_qr_lan_url(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    url: String,
) -> Result<String, String> {
    use zeroize::Zeroize;

    let (fetch_url, mut key) = qrshare::parse_lan_qr_url(&url)?;
    let source_ip = reqwest::Url::parse(&url)
        .ok()
        .and_then(|u| {
            u.host_str().and_then(|h| {
                let clean = h.trim_start_matches('[').trim_end_matches(']');
                clean.parse::<std::net::IpAddr>().ok()
            })
        });

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| format!("初始化下载客户端失败: {e}"))?;

    let resp = client
        .get(&fetch_url)
        .header("Cache-Control", "no-store")
        .send()
        .await
        .map_err(|e| format!("无法连接电脑局域网服务（请确认手机与电脑在同一 Wi-Fi、链接未过期且未被领取过；一次性链接被领取后端口会自动关闭，电脑防火墙拦截也会连不上）：{e}"))?;

    if resp.status() != reqwest::StatusCode::OK {
        return Err(format!(
            "电脑端拒绝了请求（HTTP {}），二维码可能已被使用或已过期，请在电脑端重新生成",
            resp.status().as_u16()
        ));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("下载配置数据失败: {e}"))?;
    let mut cfg = qrshare::decrypt_lan_payload(&bytes, &key)?;
    key.zeroize();

    let current = state.config.read().unwrap().clone();
    qrshare::sanitize_full_import_for_target(&mut cfg, &current, source_ip);
    apply_qr_config(&app, &state, cfg)?;
    Ok("已通过局域网导入完整配置（含 AK/SK、模型与阈值规则），下一轮轮询生效".to_string())
}

#[tauri::command]
fn test_notification(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    app.notification()
        .builder()
        .title("mi-monitor 测试通知")
        .body("通知链路正常")
        .show()
        .map_err(|e| e.to_string())
}

/// Place the panel window right under the bar window, clamped to the monitor.
#[cfg(not(target_os = "android"))]
fn position_panel(bar: &tauri::WebviewWindow, panel: &tauri::WebviewWindow) {
    let scale = bar.scale_factor().unwrap_or(1.0);
    let (bar_x, bar_y, bar_h) = match (bar.outer_position(), bar.outer_size()) {
        (Ok(p), Ok(s)) => (p.x, p.y, s.height as i32),
        _ => return,
    };
    let (panel_w, panel_h) = match panel.outer_size() {
        Ok(s) => (s.width as i32, s.height as i32),
        Err(_) => ((320.0 * scale) as i32, (540.0 * scale) as i32),
    };
    let gap = (6.0 * scale) as i32;
    let mut x = bar_x;
    let mut y = bar_y + bar_h + gap;
    if let Ok(Some(monitor)) = panel.current_monitor() {
        let mpos = monitor.position();
        let msize = monitor.size();
        let right = mpos.x + msize.width as i32;
        let bottom = mpos.y + msize.height as i32;
        if x + panel_w > right {
            x = right - panel_w;
        }
        if x < mpos.x {
            x = mpos.x;
        }
        if y + panel_h > bottom {
            y = bar_y - panel_h - gap;
        }
        if y < mpos.y {
            y = mpos.y;
        }
    }
    let _ = panel.set_position(PhysicalPosition::new(x, y));
}

#[tauri::command]
fn show_panel(app: AppHandle) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    {
        let bar = app.get_webview_window("main").ok_or("主窗口不存在")?;
        let panel = app.get_webview_window("panel").ok_or("面板窗口不存在")?;
        position_panel(&bar, &panel);
        panel.show().map_err(|e| e.to_string())?;
        panel.set_focus().map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "android")]
    let _ = app;
    Ok(())
}

#[tauri::command]
fn open_chat(app: AppHandle) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    if let Some(win) = app.get_webview_window("chat") {
        win.show().map_err(|e| e.to_string())?;
        win.set_focus().map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "android")]
    let _ = app;
    Ok(())
}

#[tauri::command]
fn hide_chat(app: AppHandle) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    if let Some(win) = app.get_webview_window("chat") {
        win.hide().map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "android")]
    let _ = app;
    Ok(())
}

#[tauri::command]
fn hide_panel(app: AppHandle) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    if let Some(panel) = app.get_webview_window("panel") {
        panel.hide().map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "android")]
    let _ = app;
    Ok(())
}

#[tauri::command]
fn open_workbench(
    app: AppHandle,
    view: Option<String>,
    alert: Option<String>,
    skill: Option<String>,
    prompt: Option<String>,
) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    {
        if let Some(state) = app.try_state::<AppState>() {
            let mut guard = state.workbench_intent.lock().unwrap();
            guard.seq += 1;
            guard.view = view;
            guard.alert = alert;
            guard.skill = skill;
            guard.prompt = prompt;
        }
        if let Some(win) = app.get_webview_window("workbench") {
            let intent = {
                let state = app.state::<AppState>();
                let value = state.workbench_intent.lock().unwrap().clone();
                value
            };
            let _ = win.emit("workbench-navigate", intent);
            win.show().map_err(|e| e.to_string())?;
            let _ = win.unminimize();
            win.set_focus().map_err(|e| e.to_string())?;
            return Ok(());
        }
        Err("工作台窗口未初始化".into())
    }
    #[cfg(target_os = "android")]
    {
        let _ = (view, alert, skill, prompt);
        let _ = app;
        Err("工作台仅在桌面端提供".into())
    }
}

#[tauri::command]
fn get_workbench_intent(state: tauri::State<AppState>) -> model::WorkbenchIntent {
    state.workbench_intent.lock().unwrap().clone()
}

#[tauri::command]
async fn refresh_dashboard(app: AppHandle) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    let cfg = {
        let state = app.state::<AppState>();
        if state.refreshing.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let value = state.config.read().unwrap().clone();
        value
    };
    tauri::async_runtime::spawn(async move {
        poller::poll_once(&app, &cfg).await;
        let state = app.state::<AppState>();
        state.refreshing.store(false, Ordering::SeqCst);
    });
    Ok(())
}

#[cfg(not(target_os = "android"))]
fn toggle_window(app: &AppHandle) {
    if let Some(bar) = app.get_webview_window("main") {
        if bar.is_visible().unwrap_or(false) {
            let _ = bar.hide();
            if let Some(panel) = app.get_webview_window("panel") {
                let _ = panel.hide();
            }
        } else {
            let _ = bar.show();
            let _ = bar.set_focus();
        }
    }
}

#[cfg(not(target_os = "android"))]
fn show_settings_window(app: &AppHandle) {
    let _ = show_panel(app.clone());
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.emit("open-settings", ());
    }
}

#[cfg(not(target_os = "android"))]
fn clamp_position(bar: &tauri::WebviewWindow, x: i32, y: i32) -> (i32, i32) {
    let width = 320;
    let height = 44;
    if let Ok(monitors) = bar.available_monitors() {
        for monitor in monitors {
            let pos = monitor.position();
            let size = monitor.size();
            let right = pos.x + size.width as i32;
            let bottom = pos.y + size.height as i32;
            if x >= pos.x - width / 2
                && x < right - width / 2
                && y >= pos.y - height / 2
                && y < bottom - height / 2
            {
                return (x.max(pos.x), y.max(pos.y));
            }
        }
    }
    if let Ok(Some(monitor)) = bar.primary_monitor() {
        let pos = monitor.position();
        let size = monitor.size();
        let centered_x = pos.x + ((size.width as i32 - width) / 2).max(0);
        return (centered_x, pos.y + 80);
    }
    (x, y)
}

#[cfg(not(target_os = "android"))]
#[cfg(not(target_os = "android"))]
fn register_hotkey(app: &AppHandle, hotkey: &str) {
    let _ = app.global_shortcut().unregister_all();
    let hotkey = hotkey.trim();
    if hotkey.is_empty() {
        return;
    }
    let _ = app.global_shortcut().on_shortcut(
        hotkey,
        |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                let _ = open_chat(app.clone());
            }
        },
    );
}

#[cfg(not(target_os = "android"))]
fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, "toggle", "显示 / 隐藏", true, None::<&str>)?;
    let workbench = MenuItem::with_id(app, "workbench", "打开工作台", true, None::<&str>)?;
    let chat = MenuItem::with_id(app, "chat", "打开对话", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "设置", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle, &workbench, &chat, &settings, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("mi-monitor")
        .menu(&menu)
        .show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder
        .on_menu_event(|app, event| match event.id.as_ref() {
            "toggle" => toggle_window(app),
            "workbench" => {
                let _ = open_workbench(app.clone(), None, None, None, None);
            }
            "chat" => {
                let _ = open_chat(app.clone());
            }
            "settings" => show_settings_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default().plugin(tauri_plugin_notification::init());
    #[cfg(not(target_os = "android"))]
    {
        builder = builder
            .plugin(tauri_plugin_autostart::init(
                tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                None,
            ))
            .plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }
    builder
        .invoke_handler(tauri::generate_handler![
            get_dashboard,
            get_config,
            save_config,
            test_connection,
            test_notification,
            export_config_encrypted,
            import_config_encrypted,
            generate_qr_offline,
            import_qr_offline,
            start_qr_lan_share,
            get_qr_lan_share_status,
            stop_qr_lan_share,
            import_qr_lan_url,
            list_runbooks,
            runbook_list_clusters,
            runbook_precheck,
            runbook_execute,
            runbook_exec_status,
            runbook_get_auth,
            runbook_set_auth,
            agent_tool_catalog,
            agent_tool_obs,
            agent_tool_obs_clear,
            agent_tool_try_run,
            agent_meta_search,
            agent_meta_upstream_detail,
            openapi_whitelist_get,
            openapi_whitelist_set,
            agent_meta_approve,
            agent_session_approvals_clear,
            show_panel,
            hide_panel,
            open_chat,
            hide_chat,
            open_workbench,
            get_workbench_intent,
            refresh_dashboard,
            agent::local_agent_health,
            agent::local_agent_settings,
            agent::local_agent_skills,
            agent::local_agent_sessions,
            agent::local_agent_session,
            agent::local_agent_rename_session,
            agent::local_agent_delete_session,
            agent::local_agent_chat,
            agent::local_agent_job_events,
            agent::local_agent_cancel,
            agent::local_agent_compact,
            agent::local_agent_observability
        ])
        .setup(|app| {
            let cfg = config::load(app.handle());
            let window_pos = cfg.window_pos;
            let chat_hotkey = cfg.chat_hotkey.clone();
            app.manage(AppState::new(cfg));
            #[cfg(not(target_os = "android"))]
            {
                if let Some(bar) = app.get_webview_window("main") {
                    if let Some((x, y)) = window_pos {
                        let (cx, cy) = clamp_position(&bar, x, y);
                        let _ = bar.set_position(PhysicalPosition::new(cx, cy));
                    }
                }
                register_hotkey(app.handle(), &chat_hotkey);
                setup_tray(app)?;
            }
            #[cfg(target_os = "android")]
            let _ = window_pos;
            #[cfg(target_os = "android")]
            let _ = chat_hotkey;
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                poller::run(handle).await;
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(target_os = "android")]
            {
                let _ = (window, event);
            }
            #[cfg(not(target_os = "android"))]
            match event {
            WindowEvent::Moved(pos) => {
                if window.label() == "main" {
                    let coords = (pos.x, pos.y);
                    if let Some(state) = window.try_state::<AppState>() {
                        let mut guard = state.config.write().unwrap();
                        guard.window_pos = Some(coords);
                    }
                    if let Some(panel) = window.app_handle().get_webview_window("panel") {
                        if panel.is_visible().unwrap_or(false) {
                            if let Some(bar) = window.app_handle().get_webview_window("main") {
                                position_panel(&bar, &panel);
                            }
                        }
                    }
                }
            }
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build mi-monitor")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { .. } = event {
                let state = app.state::<AppState>();
                let cfg = state.config.read().unwrap().clone();
                let _ = config::save(app, &cfg);
            }
        });
}
