//! QR-code based configuration transfer (pure logic, no Tauri dependencies).
//!
//! Two modes:
//! 1. Offline PIN QR: `MIMONQR1:<base64url(MIMONCFG ciphertext)>`, 6-digit random PIN,
//!    Argon2id(32 MiB, t=3) + XChaCha20-Poly1305, embedded expiry (default 5 min).
//!    Only essential monitoring + LLM fields are carried; no LAN needed.
//! 2. LAN one-time link QR: `http://<lan-ip>:<port>/q/<random-token>#k=<base64url-32B-key>`.
//!    PC serves the full `AppConfig` encrypted with a raw 256-bit XChaCha20-Poly1305 key.
//!    The `#k=...` fragment stays client-side (never sent in HTTP requests). The token
//!    path is single-use and the listener stops right after serving once or on TTL expiry.

use crate::config::AppConfig;
use crate::crypto;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use getrandom::getrandom;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zeroize::Zeroize;

pub const OFFLINE_QR_PREFIX: &str = "MIMONQR1:";
pub const DEFAULT_OFFLINE_TTL_SECS: i64 = 300;
const OFFLINE_M_COST_KIB: u32 = 32 * 1024;
const OFFLINE_T_COST: u32 = 3;

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut buf = [0u8; N];
    getrandom(&mut buf).map_err(|e| format!("随机数生成失败: {e}"))?;
    Ok(buf)
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub struct OfflineQr {
    pub qr_text: String,
    pub pin: String,
    pub expires_in_secs: u64,
}

/// Build an offline QR string carrying core credentials + LLM settings.
/// Fields equal to defaults (base URL / model / prom_region) are omitted to keep
/// the QR matrix sparse and easy to scan.
pub fn build_offline_qr(
    cfg: &AppConfig,
    ttl_secs: i64,
) -> Result<OfflineQr, String> {
    let ttl = if ttl_secs > 0 { ttl_secs } else { DEFAULT_OFFLINE_TTL_SECS };
    let exp = now_unix() + ttl;

    let pin_num = u32::from_le_bytes(random_bytes::<4>()?) % 1_000_000;
    let pin = format!("{pin_num:06}");

    let def = AppConfig::default();
    let mut map = serde_json::Map::new();
    map.insert("v".into(), serde_json::json!(1));
    map.insert("exp".into(), serde_json::json!(exp));
    map.insert("ak".into(), serde_json::json!(cfg.ak));
    map.insert("sk".into(), serde_json::json!(cfg.sk));
    map.insert("r".into(), serde_json::json!(cfg.region));

    if !cfg.llm_api_key.is_empty() {
        map.insert("lk".into(), serde_json::json!(cfg.llm_api_key));
    }
    if !cfg.llm_base_url.is_empty() && cfg.llm_base_url != def.llm_base_url {
        map.insert("lb".into(), serde_json::json!(cfg.llm_base_url));
    }
    if !cfg.llm_model.is_empty() && cfg.llm_model != def.llm_model {
        map.insert("lm".into(), serde_json::json!(cfg.llm_model));
    }
    if !cfg.prom_region.is_empty() && cfg.prom_region != def.prom_region {
        map.insert("pr".into(), serde_json::json!(cfg.prom_region));
    }
    if !cfg.prom_instance_id.is_empty() {
        map.insert("pi".into(), serde_json::json!(cfg.prom_instance_id));
    }
    if !cfg.prom_uid.is_empty() {
        map.insert("pu".into(), serde_json::json!(cfg.prom_uid));
    }

    let mut json = serde_json::to_vec(&serde_json::Value::Object(map))
        .map_err(|e| format!("序列化配置失败: {e}"))?;
    let blob = crypto::encrypt_with_params(&json, &pin, OFFLINE_M_COST_KIB, OFFLINE_T_COST)?;
    json.zeroize();

    let qr_text = format!("{}{}", OFFLINE_QR_PREFIX, URL_SAFE_NO_PAD.encode(&blob));
    Ok(OfflineQr {
        qr_text,
        pin,
        expires_in_secs: ttl as u64,
    })
}

/// Decrypt and validate an offline QR string. Returns the JSON object payload
/// after checking prefix, base64, AEAD tag and embedded expiry.
pub fn decrypt_offline_qr(qr_text: &str, pin: &str, now_secs: i64) -> Result<serde_json::Value, String> {
    let trimmed = qr_text.trim();
    let body = trimmed
        .strip_prefix(OFFLINE_QR_PREFIX)
        .ok_or("不是离线口令二维码（缺少 MIMONQR1 标识）")?;
    let pin_trim = pin.trim();
    if pin_trim.len() != 6 || !pin_trim.bytes().all(|b| b.is_ascii_digit()) {
        return Err("请输入电脑屏幕上显示的 6 位数字口令".to_string());
    }
    let blob = URL_SAFE_NO_PAD
        .decode(body)
        .map_err(|_| "二维码内容编码无效".to_string())?;
    if blob.len() > 8192 {
        return Err("二维码数据异常（过大）".to_string());
    }
    let mut json = crypto::decrypt(&blob, pin_trim)?;
    let parsed = serde_json::from_slice::<serde_json::Value>(&json)
        .map_err(|_| "口令正确，但配置数据格式不正确".to_string());
    json.zeroize();
    let val = parsed?;

    let version = val.get("v").and_then(|v| v.as_i64()).unwrap_or(0);
    if version != 1 {
        return Err("不支持的离线二维码版本".to_string());
    }
    let exp = val.get("exp").and_then(|v| v.as_i64()).unwrap_or(0);
    if exp <= 0 || now_secs > exp {
        return Err("该口令二维码已过期（5 分钟有效），请在电脑端重新生成".to_string());
    }
    Ok(val)
}

fn non_empty_str<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Merge decrypted offline fields into the target's current config.
/// Device-local fields (window_pos, chat_hotkey, autostart, agent_mode) are preserved.
pub fn apply_offline_fields(base: &mut AppConfig, v: &serde_json::Value) -> Vec<&'static str> {
    let mut updated = Vec::new();
    if let Some(s) = non_empty_str(v, "ak") {
        base.ak = s.to_string();
        updated.push("AccessKey ID");
    }
    if let Some(s) = non_empty_str(v, "sk") {
        base.sk = s.to_string();
        updated.push("AccessKey Secret");
    }
    if let Some(s) = non_empty_str(v, "r") {
        base.region = s.to_string();
        updated.push("Region");
    }
    if let Some(s) = non_empty_str(v, "lk") {
        base.llm_api_key = s.to_string();
        updated.push("大模型 API Key");
    }
    if let Some(s) = non_empty_str(v, "lb") {
        base.llm_base_url = s.to_string();
    }
    if let Some(s) = non_empty_str(v, "lm") {
        base.llm_model = s.to_string();
        updated.push("大模型名称");
    }
    if let Some(s) = non_empty_str(v, "pr") {
        base.prom_region = s.to_string();
    }
    if let Some(s) = non_empty_str(v, "pi") {
        base.prom_instance_id = s.to_string();
        updated.push("Prometheus 实例");
    }
    if let Some(s) = non_empty_str(v, "pu") {
        base.prom_uid = s.to_string();
    }
    if cfg!(target_os = "android") && !base.llm_api_key.is_empty() {
        base.agent_mode = "local".to_string();
    }
    updated
}

fn is_loopback_agent_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("://127.0.0.1")
        || lower.contains("://localhost")
        || lower.contains("://[::1]")
}

/// Apply safeguards when importing a full config onto another device.
pub fn sanitize_full_import_for_target(
    cfg: &mut AppConfig,
    current: &AppConfig,
    source_lan_ip: Option<IpAddr>,
) {
    cfg.window_pos = current.window_pos;
    cfg.chat_hotkey = current.chat_hotkey.clone();

    if cfg!(target_os = "android") && is_loopback_agent_url(&cfg.agent_url) {
        // A phone's 127.0.0.1 is the phone itself, not the PC's Python agent.
        // Use the built-in Rust agent with the imported LLM key, and point
        // agent_url at the PC's LAN IP in case the user switches later.
        cfg.agent_mode = "local".to_string();
        if let Some(ip) = source_lan_ip {
            let replacement = if ip.is_ipv6() {
                format!("[{ip}]")
            } else {
                ip.to_string()
            };
            cfg.agent_url = cfg
                .agent_url
                .replace("127.0.0.1", &replacement)
                .replace("localhost", &replacement)
                .replace("[::1]", &replacement);
        }
    }
}

// ── LAN one-time HTTP share server ───────────────────────────────────────────

pub struct LanShareServer {
    pub url: String,
    pub port: u16,
    pub expires_at: i64,
    deadline: Instant,
    stop: Arc<AtomicBool>,
    served: Arc<AtomicBool>,
}

impl LanShareServer {
    pub fn is_served(&self) -> bool {
        self.served.load(Ordering::SeqCst)
    }

    pub fn seconds_left(&self) -> u64 {
        self.deadline
            .saturating_duration_since(Instant::now())
            .as_secs()
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for LanShareServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn detect_lan_ip() -> IpAddr {
    // UDP connect() sends no packets; it only asks the OS routing table which
    // local interface address would reach the destination.
    for target in ["192.0.2.1:80", "223.5.5.5:80", "192.168.1.1:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    if !addr.ip().is_unspecified() && !addr.ip().is_loopback() {
                        return addr.ip();
                    }
                }
            }
        }
    }
    IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))
}

pub fn start_lan_share_server(
    cfg: &AppConfig,
    ttl_secs: u64,
) -> Result<LanShareServer, String> {
    let ttl = if ttl_secs == 0 { 120 } else { ttl_secs.min(600) };
    let mut clean = cfg.clone();
    clean.window_pos = None;
    let mut plaintext = serde_json::to_vec(&clean).map_err(|e| format!("序列化配置失败: {e}"))?;
    drop(clean);

    let mut key = random_bytes::<32>()?;
    let token_bytes = random_bytes::<16>()?;
    let token_hex = hex_lower(&token_bytes);
    let expected_path = format!("/q/{token_hex}");

    let blob = crypto::encrypt_raw_key(&plaintext, &key)?;
    plaintext.zeroize();

    let listener = TcpListener::bind("0.0.0.0:0").map_err(|e| format!("无法开启临时局域网端口: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("设置端口非阻塞失败: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("读取临时端口失败: {e}"))?
        .port();

    let ip = detect_lan_ip();
    let host_part = if ip.is_ipv6() {
        format!("[{ip}]")
    } else {
        ip.to_string()
    };
    let key_b64 = URL_SAFE_NO_PAD.encode(key);
    key.zeroize();
    let url = format!("http://{host_part}:{port}{expected_path}#k={key_b64}");

    let stop = Arc::new(AtomicBool::new(false));
    let served = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);
    let served_thread = Arc::clone(&served);
    let body_arc = Arc::new(blob);
    let deadline = Instant::now() + Duration::from_secs(ttl);
    let deadline_thread = deadline;

    std::thread::Builder::new()
        .name("mi-qr-lan-share".into())
        .spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) && Instant::now() < deadline_thread {
                match listener.accept() {
                    Ok((stream, _)) => {
                        handle_lan_conn(
                            stream,
                            &expected_path,
                            &body_arc,
                            &served_thread,
                            &stop_thread,
                        );
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(80));
                    }
                }
            }
        })
        .map_err(|e| format!("启动局域网临时服务线程失败: {e}"))?;

    Ok(LanShareServer {
        url,
        port,
        expires_at: now_unix() + ttl as i64,
        deadline,
        stop,
        served,
    })
}

fn write_http_response(stream: &mut TcpStream, status_line: &str, body: &[u8], content_type: &str) {
    let head = format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: {content_type}\r\nCache-Control: no-store, no-cache, must-revalidate\r\nPragma: no-cache\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    if !body.is_empty() {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

fn handle_lan_conn(
    mut stream: TcpStream,
    expected_path: &str,
    body: &[u8],
    served: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let mut buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 1024];
    let header_done = loop {
        if buf.len() >= 8192 {
            break false;
        }
        match stream.read(&mut tmp) {
            Ok(0) => break false,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break true;
                }
            }
            Err(_) => break false,
        }
    };

    let first_line = std::str::from_utf8(&buf)
        .ok()
        .and_then(|s| s.split("\r\n").next())
        .unwrap_or("")
        .to_string();
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");

    // Exact path equality: fragments are never sent by HTTP clients, and any
    // query string or wrong token fails closed with an indistinguishable 404.
    if header_done && method == "GET" && target == expected_path {
        if !served.swap(true, Ordering::SeqCst) {
            write_http_response(&mut stream, "200 OK", body, "application/octet-stream");
            stop.store(true, Ordering::SeqCst);
            return;
        }
    }
    write_http_response(&mut stream, "404 Not Found", b"Not Found", "text/plain");
}

fn is_allowed_lan_host(host_raw: &str) -> bool {
    let h = host_raw.trim();
    if h.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let unbracketed = h.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(h);
    match unbracketed.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_private() || v4.is_loopback(),
        Ok(IpAddr::V6(v6)) => v6.is_loopback() || v6.is_unique_local(),
        Err(_) => false,
    }
}

/// Parse a LAN QR URL, extract the `#k=` key and return (fetch URL without fragment, 32-byte key).
pub fn parse_lan_qr_url(raw_url: &str) -> Result<(String, [u8; 32]), String> {
    let mut parsed = reqwest::Url::parse(raw_url.trim()).map_err(|_| "不是有效的局域网链接".to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("局域网链接协议必须是 http".to_string());
    }
    let host = parsed.host_str().ok_or("局域网链接缺少主机地址")?;
    if !is_allowed_lan_host(host) {
        return Err("为保护安全，局域网扫码仅支持内网/本机地址".to_string());
    }
    if !parsed.path().starts_with("/q/") || parsed.path().len() <= 3 {
        return Err("局域网链接路径不正确".to_string());
    }

    let frag = parsed.fragment().ok_or("局域网链接缺少 #k= 解密密钥片段")?;
    let mut key_b64: Option<&str> = None;
    for pair in frag.split('&') {
        if let Some(v) = pair.strip_prefix("k=") {
            key_b64 = Some(v);
            break;
        }
    }
    let kstr = key_b64.filter(|s| !s.is_empty()).ok_or("局域网链接缺少解密密钥 k")?;
    let kb = URL_SAFE_NO_PAD
        .decode(kstr)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(kstr))
        .map_err(|_| "局域网链接中的密钥格式不正确")?;
    if kb.len() != 32 {
        return Err("局域网链接中的密钥长度不正确".to_string());
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&kb);

    parsed.set_fragment(None);
    let fetch_url = parsed.to_string();
    Ok((fetch_url, key))
}

pub fn decrypt_lan_payload(bytes: &[u8], key: &[u8; 32]) -> Result<AppConfig, String> {
    if bytes.len() > 1_048_576 {
        return Err("下载的配置数据过大".to_string());
    }
    let mut json = crypto::decrypt_raw_key(bytes, key)?;
    let parsed = serde_json::from_slice::<AppConfig>(&json);
    json.zeroize();
    parsed.map_err(|_| "解密成功但配置内容格式不正确".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    fn sample_cfg() -> AppConfig {
        let mut cfg = AppConfig::default();
        cfg.ak = "LTAI5tSampleAkValue123".to_string();
        cfg.sk = "sampleSecretKeyValueForUnitTest456".to_string();
        cfg.region = "cn-shanghai".to_string();
        cfg.llm_api_key = "sk-llm-key-sample-abcdef1234567890".to_string();
        cfg.llm_model = "deepseek-chat".to_string();
        cfg.agent_mode = "local".to_string();
        cfg.window_pos = Some((321, 654));
        cfg.thresholds[0].value = 99;
        cfg
    }

    fn raw_http_get(port: u16, path: &str) -> (String, Vec<u8>) {
        let mut stream = match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => s,
            Err(_) => return (String::new(), Vec::new()),
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).unwrap();
        let mut all = Vec::new();
        stream.read_to_end(&mut all).unwrap();
        let split = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        (
            String::from_utf8_lossy(&all[..split]).to_string(),
            all[split..].to_vec(),
        )
    }

    #[test]
    fn offline_qr_round_trip_and_expiry_and_pin() {
        let cfg = sample_cfg();
        let qr = build_offline_qr(&cfg, 300).unwrap();
        assert!(qr.qr_text.starts_with(OFFLINE_QR_PREFIX));
        assert_eq!(qr.pin.len(), 6);
        assert!(qr.pin.bytes().all(|b| b.is_ascii_digit()));

        let now = now_unix();
        let val = decrypt_offline_qr(&qr.qr_text, &qr.pin, now).unwrap();
        let mut target = AppConfig::default();
        target.window_pos = Some((11, 22));
        target.autostart = true;
        let updated = apply_offline_fields(&mut target, &val);
        assert!(updated.contains(&"大模型 API Key"));
        assert_eq!(target.ak, cfg.ak);
        assert_eq!(target.sk, cfg.sk);
        assert_eq!(target.region, "cn-shanghai");
        assert_eq!(target.llm_api_key, cfg.llm_api_key);
        assert_eq!(target.llm_model, "deepseek-chat");
        assert_eq!(target.prom_instance_id, cfg.prom_instance_id);
        assert_eq!(target.window_pos, Some((11, 22)));
        assert!(target.autostart);

        // Wrong PIN rejected
        let wrong_pin = if qr.pin == "000000" { "000001" } else { "000000" };
        assert!(decrypt_offline_qr(&qr.qr_text, wrong_pin, now).is_err());
        // Non-6-digit rejected
        assert!(decrypt_offline_qr(&qr.qr_text, "12345678", now).is_err());
        // Expired rejected
        assert!(decrypt_offline_qr(&qr.qr_text, &qr.pin, now + 301).is_err());
        // Tampered payload rejected
        let mut tampered = qr.qr_text.clone().into_bytes();
        let last = tampered.len() - 1;
        tampered[last] = if tampered[last] == b'A' { b'B' } else { b'A' };
        let tstr = String::from_utf8(tampered).unwrap();
        assert!(decrypt_offline_qr(&tstr, &qr.pin, now).is_err());
    }

    #[test]
    fn offline_qr_size_fits_reasonable_qr_version() {
        let cfg = sample_cfg();
        let qr = build_offline_qr(&cfg, 300).unwrap();
        // Version 16-M holds 580 byte-mode chars. Keep typical payloads below that.
        assert!(qr.qr_text.len() <= 580, "qr too long: {}", qr.qr_text.len());
    }

    #[test]
    fn lan_share_end_to_end_single_use_and_fragment_safety() {
        let cfg = sample_cfg();
        let server = start_lan_share_server(&cfg, 60).unwrap();
        assert!(server.url.contains("#k="));

        let (fetch_url, mut key) = parse_lan_qr_url(&server.url).unwrap();
        // Fragment must be stripped from what we actually fetch.
        assert!(!fetch_url.contains('#'), "fragment leaked into fetch url");
        assert!(!fetch_url.contains("k="), "key leaked into fetch url");

        let parsed = reqwest::Url::parse(&fetch_url).unwrap();
        let path = parsed.path().to_string();

        // Wrong token gets 404 (and does NOT consume the valid one).
        let (bad_head, _) = raw_http_get(server.port, "/q/00000000000000000000000000000000");
        assert!(bad_head.starts_with("HTTP/1.1 404"), "bad token: {bad_head}");
        assert!(!server.is_served());

        // First valid GET returns 200 and ciphertext.
        let (ok_head, body) = raw_http_get(server.port, &path);
        assert!(ok_head.starts_with("HTTP/1.1 200"), "good token: {ok_head}");
        assert!(server.is_served());

        let mut imported = decrypt_lan_payload(&body, &key).unwrap();
        let current = AppConfig::default();
        sanitize_full_import_for_target(&mut imported, &current, Some("127.0.0.1".parse().unwrap()));
        assert_eq!(imported.ak, cfg.ak);
        assert_eq!(imported.sk, cfg.sk);
        assert_eq!(imported.llm_api_key, cfg.llm_api_key);
        assert_eq!(imported.thresholds[0].value, 99);
        assert_eq!(imported.window_pos, current.window_pos);
        key.zeroize();

        // Replay of same token fails (server stopped / already consumed).
        std::thread::sleep(Duration::from_millis(120));
        let replay = raw_http_get(server.port, &path);
        assert!(
            replay.0.starts_with("HTTP/1.1 404") || replay.1.is_empty(),
            "replay should fail: {}",
            replay.0
        );
    }

    #[test]
    fn lan_url_parser_rejects_non_lan_and_bad_keys() {
        assert!(parse_lan_qr_url("http://169.254.169.254/q/abc#k=AAAA").is_err());
        assert!(parse_lan_qr_url("http://8.8.8.8/q/abc#k=AAAA").is_err());
        assert!(parse_lan_qr_url("http://192.168.1.2:8080/q/abc").is_err());
        assert!(parse_lan_qr_url("ftp://192.168.1.2/q/abc#k=AAAA").is_err());
        assert!(parse_lan_qr_url("http://192.168.1.2:8080/other/abc#k=AAAA").is_err());
        let good_key = URL_SAFE_NO_PAD.encode([1u8; 32]);
        assert!(parse_lan_qr_url(&format!("http://192.168.1.2:8080/q/abcdef#k={good_key}")).is_ok());
        assert!(parse_lan_qr_url(&format!("http://127.0.0.1:8080/q/abcdef#foo=1&k={good_key}")).is_ok());
    }
}