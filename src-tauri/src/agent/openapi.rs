//! Metadata-driven read-only OpenAPI tools for the built-in Rust agent.
//!
//! Three tools (`search_api_meta`, `get_api_schema`, `call_aliyun_api`) let the agent
//! discover and call 700+ whitelisted read-only RPC interfaces without handwritten
//! per-interface code. Metadata comes from an embedded offline pack (works on Android
//! without external files) plus an optional local `canonical/` checkout on desktop.
//!
//! Security model:
//! - Action must start with List/Describe/Get/Query and contain no write/exec keywords.
//! - Interface metadata must exist in the builtin pack or local canonical checkout.
//! - `api_style` must be RPC and parameters must be `query`-located.
//! - Product/region strings are strictly validated and resolved hosts must end with
//!   `.aliyuncs.com` (prevents host injection / credential-signature exfiltration).
//! - GET is retried once via POST automatically on UnsupportedHTTPMethod.

use crate::aliyun::AliyunClient;
use crate::config::AppConfig;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const PACK_JSON: &str = include_str!("../../assets/openapi_meta_pack.json");
const RESPONSE_CHAR_BUDGET: usize = 24_000;
const MAX_STRING_CHARS: usize = 1_200;

const WRITE_WORDS: &[&str] = &[
    "create", "delete", "modify", "update", "restart", "execute", "exec", "apply", "grant", "revoke",
    "attach", "detach", "bind", "unbind", "commit", "resize", "copy", "release",
];

#[derive(Clone, Debug, Default)]
pub struct ParamField {
    pub name: String,
    pub raw_name: String,
    pub ty: String,
    pub required: bool,
    pub help: String,
}

#[derive(Clone, Debug, Default)]
pub struct ParamSpec {
    pub name: String,
    pub raw_name: String,
    pub ty: String,
    pub required: bool,
    pub style: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub help: String,
    pub example: Option<String>,
    pub fields: Vec<ParamField>,
}

#[derive(Clone, Debug)]
pub struct ApiSpec {
    pub product: String,
    pub version: String,
    pub action: String,
    pub desc: String,
    pub method: String,
    pub api_style: String,
    pub params: Vec<ParamSpec>,
    pub endpoints: HashMap<String, String>,
    pub tips: Vec<String>,
    pub from_builtin: bool,
}

#[derive(Debug)]
pub struct PreparedCall {
    pub host: String,
    pub action: String,
    pub version: String,
    pub method: String,
    pub params: BTreeMap<String, String>,
    pub endpoint_source: &'static str,
}

fn pack() -> &'static Value {
    static PACK: OnceLock<Value> = OnceLock::new();
    PACK.get_or_init(|| serde_json::from_str(PACK_JSON).expect("builtin openapi_meta_pack.json must be valid JSON"))
}

fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str()).filter(|s| !s.is_empty())
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn norm_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn valid_product(p: &str) -> bool {
    if p.is_empty() || p.len() > 40 {
        return false;
    }
    let mut chars = p.chars();
    let first_ok = matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit());
    first_ok && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn valid_region(r: &str) -> bool {
    !r.is_empty()
        && r.len() <= 40
        && r.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !r.contains("--")
}

fn action_shape_safe(action: &str) -> bool {
    if action.is_empty() || action.len() > 90 || !action.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    let lower = action.to_ascii_lowercase();
    let prefix_ok = ["list", "describe", "get", "query"]
        .iter()
        .any(|p| lower.starts_with(p) && lower.len() > p.len());
    if !prefix_ok {
        return false;
    }
    !WRITE_WORDS.iter().any(|w| lower.contains(w))
}

/// Strict canonical check applied to the resolved specification's official Action name.
pub fn is_read_only_action(action: &str) -> bool {
    let prefix_ok = ["List", "Describe", "Get", "Query"]
        .iter()
        .any(|p| action.starts_with(p));
    prefix_ok && action_shape_safe(action)
}

fn parse_field(v: &Value) -> ParamField {
    ParamField {
        name: s(v, "name").unwrap_or("").to_string(),
        raw_name: s(v, "raw_name").or_else(|| s(v, "name")).unwrap_or("").to_string(),
        ty: s(v, "type").unwrap_or("string").to_string(),
        required: v.get("required").and_then(|b| b.as_bool()).unwrap_or(false),
        help: truncate_chars(s(v, "help").or_else(|| s(v, "help_zh")).unwrap_or(""), 120),
    }
}

fn spec_from_pack_entry(product: &str, action: &str, prod_val: &Value, entry: &Value) -> ApiSpec {
    let params = entry
        .get("params")
        .and_then(|p| p.as_array())
        .map(|arr| {
            arr.iter()
                .map(|p| ParamSpec {
                    name: s(p, "name").unwrap_or("").to_string(),
                    raw_name: s(p, "raw_name").unwrap_or("").to_string(),
                    ty: s(p, "type").unwrap_or("string").to_string(),
                    required: p.get("required").and_then(|b| b.as_bool()).unwrap_or(false),
                    style: s(p, "style").map(str::to_string),
                    min: p.get("min").and_then(|n| n.as_f64()),
                    max: p.get("max").and_then(|n| n.as_f64()),
                    help: s(p, "help").unwrap_or("").to_string(),
                    example: p.get("example").and_then(|e| match e {
                        Value::String(t) => Some(t.clone()),
                        other if other.is_number() => Some(other.to_string()),
                        _ => None,
                    }),
                    fields: p
                        .get("fields")
                        .and_then(|f| f.as_array())
                        .map(|fa| fa.iter().map(parse_field).collect())
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();

    let mut endpoints = HashMap::new();
    if let Some(obj) = prod_val.get("endpoints").and_then(|e| e.as_object()) {
        for (k, v) in obj {
            if let Some(ep) = v.as_str() {
                endpoints.insert(k.clone(), ep.to_string());
            }
        }
    }

    ApiSpec {
        product: product.to_string(),
        version: s(prod_val, "version").unwrap_or("").to_string(),
        action: action.to_string(),
        desc: s(entry, "desc").unwrap_or("").to_string(),
        method: s(entry, "method").unwrap_or("POST").to_string(),
        api_style: "RPC".to_string(),
        params,
        endpoints,
        tips: entry
            .get("tips")
            .and_then(|t| t.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default(),
        from_builtin: true,
    }
}

fn extract_endpoints_from_version(vj: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Some(arr) = vj.get("endpoints").and_then(|e| e.as_array()) {
        for e in arr {
            if let (Some(rid), Some(ep)) = (s(e, "region_id"), s(e, "endpoint")) {
                let rname = s(e, "region_name_zh").unwrap_or("");
                if ep.ends_with(".aliyuncs.com") && !rname.contains("关停") && !rname.contains("关闭") {
                    out.insert(rid.to_string(), ep.to_string());
                }
            }
        }
    }
    out
}

fn spec_from_canonical_file(product: &str, version: &str, m: &Value, endpoints: HashMap<String, String>) -> Result<ApiSpec, String> {
    let api_style = s(m.get("operation").unwrap_or(&Value::Null), "api_style").unwrap_or("RPC").to_string();
    if !api_style.eq_ignore_ascii_case("RPC") {
        return Err(format!("接口 {} 是 {} 风格，当前通用工具仅支持 RPC 风格", s(m, "name").unwrap_or(""), api_style));
    }
    let raw_params = m.get("parameters").and_then(|p| p.as_array()).cloned().unwrap_or_default();
    let mut params = Vec::new();
    for p in &raw_params {
        let loc = s(p, "location").unwrap_or("query").to_ascii_lowercase();
        if loc != "query" {
            return Err(format!("接口含非 query 位置参数（{}: {}），不支持通用 RPC 调用", s(p, "raw_name").unwrap_or(""), loc));
        }
        let fields = p
            .get("element")
            .and_then(|el| el.get("fields"))
            .and_then(|f| f.as_array())
            .map(|fa| fa.iter().map(parse_field).collect())
            .unwrap_or_default();
        params.push(ParamSpec {
            name: s(p, "name").unwrap_or("").to_string(),
            raw_name: s(p, "raw_name").unwrap_or("").to_string(),
            ty: s(p, "type").unwrap_or("string").to_string(),
            required: p.get("required").and_then(|b| b.as_bool()).unwrap_or(false),
            style: s(p, "param_style").map(str::to_string),
            min: p.get("minimum").and_then(|n| n.as_f64()),
            max: p.get("maximum").and_then(|n| n.as_f64()),
            help: truncate_chars(s(p, "help_zh").unwrap_or(""), 180),
            example: p.get("example").and_then(|e| match e {
                Value::String(t) => Some(truncate_chars(t, 80)),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            }),
            fields,
        });
    }

    Ok(ApiSpec {
        product: product.to_string(),
        version: version.to_string(),
        action: s(m, "name").unwrap_or("").to_string(),
        desc: s(m, "description_zh").unwrap_or("").to_string(),
        method: s(m, "method").unwrap_or("POST").to_string(),
        api_style,
        params,
        endpoints,
        tips: Vec::new(),
        from_builtin: false,
    })
}

fn find_local_file_case_insensitive(dir: &Path, stem: &str) -> Option<PathBuf> {
    let direct = dir.join(format!("{stem}.json"));
    if direct.is_file() {
        return Some(direct);
    }
    let target_lower = format!("{}.json", stem.to_ascii_lowercase());
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.to_ascii_lowercase() == target_lower {
            let p = entry.path();
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn find_spec(product: &str, action: &str, version: Option<&str>, local_canonical: Option<&Path>) -> Result<ApiSpec, String> {
    if !valid_product(product) {
        return Err(format!("非法 product 参数: {product:?}（仅允许小写字母、数字和连字符）"));
    }
    if !action_shape_safe(action) {
        return Err(format!("安全限制：{action} 不是允许的只读查询接口（须以 List/Describe/Get/Query 开头且不含写操作/执行关键词）"));
    }

    // 1) Built-in pack lookup (product & action case-tolerant)
    if let Some(prod_val) = pack().get("products").and_then(|p| p.get(product)) {
        let version_ok = version.map(|v| prod_val.get("version").and_then(|x| x.as_str()) == Some(v)).unwrap_or(true);
        if version_ok {
            if let Some(apis) = prod_val.get("apis").and_then(|a| a.as_object()) {
                if let Some(entry) = apis.get(action).or_else(|| {
                    apis.iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(action))
                        .map(|(_, v)| v)
                }) {
                    let real_action = s(entry, "name").unwrap_or(action).to_string();
                    let key_name = apis
                        .keys()
                        .find(|k| k.as_str() == action || k.eq_ignore_ascii_case(action))
                        .cloned()
                        .unwrap_or_else(|| real_action.clone());
                    let spec = spec_from_pack_entry(product, &key_name, prod_val, entry);
                    if !is_read_only_action(&spec.action) {
                        return Err(format!("元数据中的接口名 {} 未通过只读安全校验", spec.action));
                    }
                    return Ok(spec);
                }
            }
        }
    }

    // 2) Optional local canonical checkout fallback (desktop development / custom checkout)
    if let Some(root) = local_canonical {
        let pdir = root.join(product);
        if pdir.is_dir() {
            let mut vdirs: Vec<(String, PathBuf, PathBuf)> = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&pdir) {
                for e in entries.flatten() {
                    let vd = e.path();
                    if !vd.is_dir() {
                        continue;
                    }
                    let vname = e.file_name().to_string_lossy().to_string();
                    if let Some(v) = version {
                        if vname != v {
                            continue;
                        }
                    }
                    if let Some(jf) = find_local_file_case_insensitive(&vd, action) {
                        if vd.join("version.json").is_file() {
                            vdirs.push((vname, vd, jf));
                        }
                    }
                }
            }
            // Prefer newest version string (deterministic)
            vdirs.sort_by(|a, b| b.0.cmp(&a.0));
            if let Some((vname, vd, jf)) = vdirs.into_iter().next() {
                let m: Value = serde_json::from_str(
                    &std::fs::read_to_string(&jf).map_err(|e| format!("读取本地元数据失败: {e}"))?,
                )
                .map_err(|e| format!("解析本地元数据失败: {e}"))?;
                let vj: Value = serde_json::from_str(
                    &std::fs::read_to_string(vd.join("version.json")).unwrap_or_default(),
                )
                .unwrap_or(Value::Null);
                let endpoints = extract_endpoints_from_version(&vj);
                let spec = spec_from_canonical_file(product, &vname, &m, endpoints)?;
                if !is_read_only_action(&spec.action) {
                    return Err(format!("本地元数据中的接口名 {} 未通过只读安全校验", spec.action));
                }
                return Ok(spec);
            }
        }
    }

    Err(format!(
        "未在只读元数据中找到 {product}/{action}（仅支持已收录的 RPC 风格只读接口）。请先调用 search_api_meta 搜索可用接口名。"
    ))
}

pub fn local_canonical_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("MI_OPENAPI_META_DIR") {
        let p = PathBuf::from(custom.trim());
        if p.join("canonical").is_dir() {
            return Some(p.join("canonical"));
        }
        if p.is_dir() {
            return Some(p);
        }
    }
    // Default developer checkout path on this machine
    let default_dev = PathBuf::from(r"E:\git\aliyun-openapi-meta\canonical");
    if default_dev.is_dir() {
        return Some(default_dev);
    }
    None
}

fn resolve_host(spec: &ApiSpec, region: &str) -> Result<(String, &'static str), String> {
    if !valid_region(region) {
        return Err(format!("非法 region 参数: {region:?}（仅允许小写字母、数字和连字符，如 cn-shanghai）"));
    }
    let ep = spec
        .endpoints
        .get(region)
        .map(|s| s.as_str())
        .filter(|e| !e.is_empty());
    let (host, src) = match ep {
        Some(e) => (e.to_string(), "official_endpoint_table"),
        None => (format!("{}.{}.aliyuncs.com", spec.product, region), "regional_pattern"),
    };
    // Strict host allowlist check: prevents host injection and signature exfiltration
    let valid_host = host.len() <= 100
        && host.ends_with(".aliyuncs.com")
        && !host.starts_with('.')
        && !host.contains("..")
        && host.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.');
    if !valid_host {
        return Err(format!("解析出的 endpoint 未通过安全校验: {host}"));
    }
    Ok((host, src))
}

fn coerce_bool(v: &Value, name: &str) -> Result<String, String> {
    match v {
        Value::Bool(b) => Ok(if *b { "true".into() } else { "false".into() }),
        Value::String(t) => match t.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok("true".into()),
            "false" | "0" | "no" | "off" => Ok("false".into()),
            _ => Err(format!("参数 {name} 需要布尔值 true/false，收到 {t:?}")),
        },
        other => Err(format!("参数 {name} 需要布尔值，收到 {other}")),
    }
}

fn rel_time_seconds_offset(val: &Value) -> Option<i64> {
    let t = val.as_str()?.trim();
    let (sign, rest) = t.split_at(1);
    let mult = match sign {
        "-" => -1i64,
        "+" => 1i64,
        _ => return None,
    };
    if rest.len() < 2 || !rest.is_ascii() {
        return None;
    }
    let (num_str, unit) = rest.split_at(rest.len() - 1);
    if !num_str.chars().all(|c| c.is_ascii_digit()) || num_str.is_empty() {
        return None;
    }
    let n: i64 = num_str.parse().ok()?;
    let unit_sec = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86400,
        "w" => 604800,
        _ => return None,
    };
    Some(mult * n * unit_sec)
}

fn value_to_plain_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "true".into() } else { "false".into() },
        Value::Number(n) => n.to_string(),
        Value::Array(_) | Value::Object(_) => serde_json::to_string(v).unwrap_or_default(),
        Value::Null => String::new(),
    }
}

fn field_lookup<'a>(obj: &'a Map<String, Value>, f: &ParamField) -> Option<&'a Value> {
    if let Some(v) = obj.get(&f.name).or_else(|| obj.get(&f.raw_name)) {
        return Some(v);
    }
    let nf = norm_key(&f.name);
    let nr = norm_key(&f.raw_name);
    obj.iter()
        .find(|(k, _)| {
            let nk = norm_key(k);
            nk == nf || nk == nr
        })
        .map(|(_, v)| v)
}

fn emit_param(p: &ParamSpec, val: &Value, now_sec: i64, out: &mut BTreeMap<String, String>) -> Result<(), String> {
    let raw = p.raw_name.as_str();
    let t = p.ty.to_ascii_lowercase();

    if t == "array" {
        let items: Vec<Value> = match val {
            Value::Array(a) => a.clone(),
            Value::String(sv) => {
                let trimmed = sv.trim();
                if trimmed.is_empty() {
                    return Ok(());
                }
                if trimmed.starts_with('[') {
                    serde_json::from_str::<Value>(trimmed)
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                        .ok_or_else(|| format!("数组参数 {raw} 的 JSON 字符串格式不正确"))?
                } else {
                    vec![val.clone()]
                }
            }
            other => vec![other.clone()],
        };
        if items.is_empty() {
            return Ok(());
        }
        if p.style.as_deref() == Some("repeatList") {
            for (idx, item) in items.iter().enumerate() {
                let n = idx + 1;
                if !p.fields.is_empty() {
                    let obj = match item {
                        Value::Object(m) => m.clone(),
                        Value::String(sv) if sv.trim().starts_with('{') => serde_json::from_str::<Map<String, Value>>(sv)
                            .map_err(|_| format!("数组参数 {raw} 第 {n} 个元素不是合法 JSON 对象"))?,
                        _ => return Err(format!("数组参数 {raw} 第 {n} 个元素需为对象（含子字段 {}）", p.fields.iter().map(|f| f.name.clone()).collect::<Vec<_>>().join(","))),
                    };
                    for f in &p.fields {
                        if let Some(fv) = field_lookup(&obj, f) {
                            if fv.is_null() || (fv.as_str() == Some("")) {
                                continue;
                            }
                            let sval = if f.ty.to_ascii_lowercase().starts_with("bool") {
                                coerce_bool(fv, &f.name)?
                            } else {
                                value_to_plain_str(fv)
                            };
                            out.insert(format!("{raw}.{n}.{}", f.raw_name), sval);
                        } else if f.required {
                            return Err(format!("数组参数 {raw} 第 {n} 个元素缺少必填子字段 {}", f.raw_name));
                        }
                    }
                } else {
                    out.insert(format!("{raw}.{n}"), value_to_plain_str(item));
                }
            }
            return Ok(());
        }
        out.insert(raw.to_string(), serde_json::to_string(&Value::Array(items)).unwrap_or_default());
        return Ok(());
    }

    if t == "object" || val.is_object() || val.is_array() {
        out.insert(raw.to_string(), value_to_plain_str(val));
        return Ok(());
    }

    if t.starts_with("bool") {
        out.insert(raw.to_string(), coerce_bool(val, &p.name)?);
        return Ok(());
    }

    if let Some(offset) = rel_time_seconds_offset(val) {
        if raw.to_ascii_lowercase().contains("time") {
            let is_ms = p.example.as_deref().map(|e| e.trim().len() >= 11).unwrap_or(false)
                || p.help.contains("毫秒");
            let ts = if is_ms { (now_sec + offset) * 1000 } else { now_sec + offset };
            out.insert(raw.to_string(), ts.to_string());
            return Ok(());
        }
    }

    if matches!(t.as_str(), "int" | "integer" | "int32" | "int64" | "long") {
        let parsed: i64 = value_to_plain_str(val)
            .trim()
            .parse()
            .map_err(|_| format!("参数 {raw}（{}）需要整数，收到 {}", p.name, value_to_plain_str(val)))?;
        if let Some(min) = p.min {
            if (parsed as f64) < min {
                return Err(format!("参数 {raw} 最小值为 {min}，收到 {parsed}"));
            }
        }
        if let Some(max) = p.max {
            if (parsed as f64) > max {
                return Err(format!("参数 {raw} 最大值为 {max}，收到 {parsed}"));
            }
        }
        out.insert(raw.to_string(), parsed.to_string());
        return Ok(());
    }

    out.insert(raw.to_string(), value_to_plain_str(val));
    Ok(())
}

fn build_params(spec: &ApiSpec, user_params: &Value, default_region: &str, now_sec: i64) -> Result<BTreeMap<String, String>, String> {
    let obj: Map<String, Value> = match user_params {
        Value::Null => Map::new(),
        Value::Object(m) => m.clone(),
        Value::String(sv) if sv.trim().is_empty() => Map::new(),
        Value::String(sv) => serde_json::from_str::<Value>(sv)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .ok_or("params 字符串必须是合法的 JSON 对象")?,
        _ => return Err("params 必须是 JSON 对象".to_string()),
    };

    let mut exact: HashMap<&str, &ParamSpec> = HashMap::new();
    let mut normed: HashMap<String, &ParamSpec> = HashMap::new();
    for p in &spec.params {
        exact.insert(p.name.as_str(), p);
        exact.insert(p.raw_name.as_str(), p);
        normed.entry(norm_key(&p.name)).or_insert(p);
        normed.entry(norm_key(&p.raw_name)).or_insert(p);
    }

    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut unknown: Vec<String> = Vec::new();
    for (k, v) in &obj {
        if v.is_null() || (v.as_str() == Some("")) {
            continue;
        }
        let found = exact.get(k.as_str()).copied().or_else(|| normed.get(&norm_key(k)).copied());
        match found {
            Some(p) => emit_param(p, v, now_sec, &mut out)?,
            None if k == "RegionId" || k == "Format" => {
                out.insert(k.clone(), value_to_plain_str(v));
            }
            None => unknown.push(k.clone()),
        }
    }
    if !unknown.is_empty() {
        let avail: Vec<String> = spec.params.iter().map(|p| format!("{}({})", p.name, p.raw_name)).collect();
        return Err(format!(
            "存在未声明的参数 {unknown:?}。{} 接口可用参数：{}",
            spec.action,
            avail.join(", ")
        ));
    }

    if spec.params.iter().any(|p| p.raw_name == "RegionId") && !out.contains_key("RegionId") {
        if !valid_region(default_region) {
            return Err(format!("默认 region 不合法: {default_region}"));
        }
        out.insert("RegionId".into(), default_region.to_string());
    }

    let missing: Vec<String> = spec
        .params
        .iter()
        .filter(|p| p.required)
        .filter(|p| {
            !out.contains_key(&p.raw_name)
                && !out.keys().any(|k| k.starts_with(&format!("{}.", p.raw_name)))
        })
        .map(|p| format!("{}({})", p.name, p.raw_name))
        .collect();
    if !missing.is_empty() {
        return Err(format!("缺少必填参数: {}", missing.join(", ")));
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct WhitelistFilter {
    pub mode: String,
    pub products: Vec<String>,
    pub apis: Vec<String>,
    pub session_keys: Vec<String>,
}

pub fn is_in_whitelist_filter(wl: &WhitelistFilter, product: &str, action: &str) -> bool {
    if wl.mode.eq_ignore_ascii_case("open") {
        return true;
    }
    let p_compact: String = product.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    let p_lower = product.to_ascii_lowercase();
    for prod in &wl.products {
        let pc: String = prod.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
        if pc == p_compact || prod.to_ascii_lowercase() == p_lower {
            return true;
        }
    }
    let norm_act: String = action.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    let target1 = format!("{}/{}", p_compact, norm_act);
    let target2 = format!("{}/{}", p_lower, action.to_ascii_lowercase());
    for a in &wl.apis {
        let parts: Vec<&str> = a.split('/').collect();
        if parts.len() >= 2 {
            let ep: String = parts[0].chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
            let ea: String = parts[parts.len() - 1].chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
            if format!("{}/{}", ep, ea) == target1 {
                return true;
            }
        }
        let a_low = a.to_ascii_lowercase();
        if a_low == target2 || a_low.replace('-', "_") == target1 {
            return true;
        }
    }
    // Check session-approved "product/ActionLower" keys
    let s_key1 = format!("{}/{}", p_lower, action.to_ascii_lowercase());
    if wl.session_keys.iter().any(|k| k.eq_ignore_ascii_case(&s_key1)) {
        return true;
    }
    false
}

pub fn build_prepared(spec: &ApiSpec, args: &Value, default_region: &str) -> Result<PreparedCall, String> {
    let now_sec = chrono::Utc::now().timestamp();
    prepare_call(spec, args, default_region, now_sec)
}

pub async fn send_prepared(
    client: &AliyunClient,
    prepared: &PreparedCall,
    max_items: usize,
    product: &str,
    from_builtin: bool,
    tips: &[String],
) -> Result<Value, String> {
    let mut used_method = prepared.method.clone();
    let mut result = client
        .rpc_method(&prepared.host, &prepared.action, &prepared.version, prepared.params.clone(), &used_method)
        .await;

    if used_method == "GET" {
        if let Err(e) = &result {
            let el = e.to_ascii_lowercase();
            if el.contains("unsupportedhttpmethod") || el.contains("http method is not supported") {
                used_method = "POST".to_string();
                result = client
                    .rpc_method(&prepared.host, &prepared.action, &prepared.version, prepared.params.clone(), "POST")
                    .await;
            }
        }
    }

    let raw = result.map_err(|e| {
        format!("{e}（接口 {} 实际请求 host={} method={}，请结合 get_api_schema 的参数约束检查参数值）", prepared.action, prepared.host, used_method)
    })?;

    let meta_extra = json!({
        "product": product,
        "action": prepared.action,
        "region": prepared.params.get("RegionId").cloned().unwrap_or_default(),
        "http_method_used": used_method,
        "endpoint_source": prepared.endpoint_source,
        "request_id": raw.get("RequestId").cloned().unwrap_or(Value::Null),
        "source": if from_builtin { "builtin_pack" } else { "local_canonical" },
    });
    let mut out = format_result_json(&raw, max_items, RESPONSE_CHAR_BUDGET, meta_extra);
    if !tips.is_empty() {
        if let Some(obj) = out.as_object_mut() {
            obj.insert("_tips".into(), Value::Array(tips.iter().map(|t| json!(t)).collect()));
        }
    }
    Ok(out)
}

pub fn prepare_call(
    spec: &ApiSpec,
    params_arg: &Value,
    default_region: &str,
    now_sec: i64,
) -> Result<PreparedCall, String> {
    if !is_read_only_action(&spec.action) {
        return Err(format!("拒绝非只读接口调用: {}", spec.action));
    }
    if !spec.api_style.eq_ignore_ascii_case("RPC") {
        return Err(format!("仅支持 RPC 风格接口，{} 是 {}", spec.action, spec.api_style));
    }
    let params = build_params(spec, params_arg, default_region, now_sec)?;
    let region = params
        .get("RegionId")
        .cloned()
        .unwrap_or_else(|| default_region.to_string());
    let (host, endpoint_source) = resolve_host(spec, &region)?;
    let top_method = spec.method.to_uppercase();
    let method = if top_method == "POST" { "POST" } else { "GET" };
    Ok(PreparedCall {
        host,
        action: spec.action.clone(),
        version: spec.version.clone(),
        method: method.to_string(),
        params,
        endpoint_source,
    })
}

// ── Response formatting (keep valid JSON, parse Datapoints, shrink to budget) ──

fn preprocess_value(v: &Value, string_cap: usize) -> Value {
    match v {
        Value::Array(arr) => Value::Array(arr.iter().map(|x| preprocess_value(x, string_cap)).collect()),
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, val) in map {
                if k == "Datapoints" {
                    if let Some(sv) = val.as_str() {
                        let t = sv.trim();
                        if t.starts_with('[') || t.starts_with('{') {
                            if let Ok(parsed) = serde_json::from_str::<Value>(t) {
                                out.insert(k.clone(), preprocess_value(&parsed, string_cap));
                                continue;
                            }
                        }
                    }
                }
                if let Value::String(sv) = val {
                    if sv.chars().count() > string_cap {
                        out.insert(k.clone(), Value::String(format!("{}...[长字符串已截断]", truncate_chars(sv, string_cap))));
                        continue;
                    }
                }
                out.insert(k.clone(), preprocess_value(val, string_cap));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn shrink_arrays(v: &Value, limit: usize, truncated: &mut bool) -> Value {
    match v {
        Value::Array(arr) => {
            if arr.len() > limit {
                *truncated = true;
            }
            Value::Array(arr.iter().take(limit).map(|x| shrink_arrays(x, limit, truncated)).collect())
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, val) in map {
                out.insert(k.clone(), shrink_arrays(val, limit, truncated));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn format_result_json(raw: &Value, max_items: usize, budget: usize, meta_extra: Value) -> Value {
    for (limit, str_cap) in [(max_items, MAX_STRING_CHARS), (max_items / 2, MAX_STRING_CHARS), (12, 800), (6, 600), (3, 400), (1, 300)] {
        let mut truncated = false;
        let base = shrink_arrays(&preprocess_value(raw, str_cap), limit.max(1), &mut truncated);
        let mut obj = match base {
            Value::Object(m) => m,
            other => {
                let mut m = Map::new();
                m.insert("result".into(), other);
                m
            }
        };
        let mut meta = match &meta_extra {
            Value::Object(m) => m.clone(),
            _ => Map::new(),
        };
        meta.insert(
            "note".into(),
            json!(if truncated {
                "部分结果数组已按条数上限截取（可能已自动缩减）。请用更精确的过滤条件、limit 或 NextToken 分页查询。"
            } else {
                ""
            }),
        );
        obj.insert("_meta".into(), Value::Object(meta));
        let candidate = Value::Object(obj);
        if serde_json::to_string(&candidate).map(|s| s.chars().count()).unwrap_or(usize::MAX) <= budget {
            return candidate;
        }
    }

    // Last resort: keep only top-level keys summary + RequestId to guarantee valid JSON
    let keys: Vec<String> = raw.as_object().map(|m| m.keys().take(20).cloned().collect()).unwrap_or_default();
    json!({
        "request_id": raw.get("RequestId").cloned().unwrap_or(Value::Null),
        "_meta": {
            "detail": meta_extra,
            "truncated": true,
            "top_level_keys": keys,
            "note": "完整响应过大超出单次工具字符预算，仅返回顶层字段名。请缩小查询条件或使用 limit/fields 参数。"
        }
    })
}

/// Domain-level Chinese <-> English terminology aliases for searching OpenAPI action names.
const DOMAIN_SYNONYMS: &[(&str, &[&str])] = &[
    ("容器组", &["containergroup"]),
    ("容器", &["container"]),
    ("实例", &["instance", "containergroup"]),
    ("交换机", &["vswitch"]),
    ("安全组", &["securitygroup"]),
    ("磁盘", &["disk"]),
    ("云盘", &["disk"]),
    ("快照", &["snapshot"]),
    ("镜像", &["image"]),
    ("负载均衡", &["loadbalancer"]),
    ("数据库", &["database", "dbcluster", "dbinstance"]),
    ("标签", &["tag"]),
    ("指标", &["metric"]),
    ("日志", &["log"]),
    ("事件", &["event"]),
    ("网络", &["network", "vpc"]),
    ("网关", &["natgateway", "gateway"]),
    ("弹性网卡", &["eni", "networkinterface"]),
    ("带宽", &["bandwidth"]),
];

fn term_alternatives(term: &str) -> Vec<String> {
    let mut out = vec![term.to_string()];
    for (zh, ens) in DOMAIN_SYNONYMS {
        if term == *zh {
            for e in *ens {
                out.push((*e).to_string());
            }
        }
    }
    out
}

fn match_score(action_l: &str, desc_compact: &str, pname_l: &str, term: &str) -> Option<usize> {
    let alts = term_alternatives(term);
    let mut best: Option<usize> = None;
    for a in &alts {
        let sc = if action_l.contains(a.as_str()) {
            12
        } else if desc_compact.contains(a.as_str()) {
            6
        } else if pname_l.contains(a.as_str()) {
            1
        } else {
            0
        };
        if sc > 0 {
            best = Some(best.map_or(sc, |b: usize| b.max(sc)));
        }
    }
    best
}

pub fn run_search(args: &Value, local_canonical: Option<&Path>, wl: Option<&WhitelistFilter>) -> Value {
    let query = s(args, "query").unwrap_or("").trim().to_string();
    let prod_filter = s(args, "product").map(|p| p.trim().to_ascii_lowercase());
    let limit = match args.get("limit") {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(10).clamp(1, 30) as usize,
        Some(Value::String(t)) => t.parse::<i64>().unwrap_or(10).clamp(1, 30) as usize,
        _ => 10,
    };
    // Split on whitespace AND Chinese generic filler words so "ECI 容器组列表查询" -> ["eci", "容器组"]
    let mut expanded = query.to_ascii_lowercase();
    for stop in ["查询", "列表", "信息", "详情", "获取", "查看", "接口", "批量", "describe", "list", "get", "query"] {
        expanded = expanded.replace(stop, " ");
    }
    let mut terms: Vec<String> = expanded
        .split_whitespace()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    if terms.is_empty() && !query.trim().is_empty() {
        terms.push(query.trim().to_ascii_lowercase());
    }
    let compact_query: String = query.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();

    let mut scored: Vec<(usize, Value)> = Vec::new();
    let mut matched_products: Vec<String> = Vec::new();

    if let Some(products) = pack().get("products").and_then(|p| p.as_object()) {
        for (pname, prod_val) in products {
            if let Some(pf) = &prod_filter {
                if &pname.to_ascii_lowercase() != pf {
                    continue;
                }
            }
            let version = s(prod_val, "version").unwrap_or("");
            if let Some(apis) = prod_val.get("apis").and_then(|a| a.as_object()) {
                for (action, entry) in apis {
                    if !is_read_only_action(action) {
                        continue;
                    }
                    let desc = s(entry, "desc").unwrap_or("");
                    let desc_compact: String = desc.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
                    let action_l = action.to_ascii_lowercase();
                    let pname_l = pname.to_ascii_lowercase();
                    let mut score = 0usize;
                    let mut all_match = true;
                    for term in &terms {
                        match match_score(&action_l, &desc_compact, &pname_l, term) {
                            Some(sc) => score += sc,
                            None => { all_match = false; }
                        }
                    }
                    if !compact_query.is_empty() && desc_compact.contains(&compact_query) {
                        score += 20;
                    }
                    // If query empty and product filter given, list top entries by key order
                    if terms.is_empty() && prod_filter.is_some() {
                        score = 1;
                        all_match = true;
                    }
                    if all_match {
                        if !matched_products.iter().any(|p| p == pname) {
                            matched_products.push(pname.clone());
                        }
                        let params = entry.get("params").and_then(|p| p.as_array()).cloned().unwrap_or_default();
                        let req: Vec<String> = params.iter()
                            .filter(|p| p.get("required").and_then(|b| b.as_bool()).unwrap_or(false))
                            .map(|p| s(p, "raw_name").unwrap_or("").to_string())
                            .collect();
                        let in_wl = wl.map(|w| is_in_whitelist_filter(w, pname, action)).unwrap_or(true);
                        let scope_all = args.get("scope").and_then(|v| v.as_str()) == Some("all");
                        if wl.map(|w| w.mode != "open").unwrap_or(false) && !scope_all && !in_wl {
                            continue;
                        }
                        scored.push((score, json!({
                            "product": pname,
                            "version": version,
                            "action": action,
                            "description_zh": desc,
                            "http_method_meta": s(entry, "method").unwrap_or("POST"),
                            "required_params": req,
                            "score": score,
                            "in_whitelist": in_wl,
                        })));
                    }
                }
            }
        }
    }

    // Also list matching local canonical products if product filter specified or query matches product names
    if let Some(root) = local_canonical {
        if let Ok(pdirs) = std::fs::read_dir(root) {
            for pd in pdirs.flatten() {
                if !pd.path().is_dir() {
                    continue;
                }
                let pname = pd.file_name().to_string_lossy().to_string();
                if !valid_product(&pname) {
                    continue;
                }
                if pack().get("products").and_then(|p| p.get(&pname)).is_some() {
                    continue; // already covered by builtin pack
                }
                if let Some(pf) = &prod_filter {
                    if &pname.to_ascii_lowercase() != pf {
                        continue;
                    }
                }
                if let Ok(vdirs) = std::fs::read_dir(pd.path()) {
                    for vd in vdirs.flatten() {
                        let vpath = vd.path();
                        if !vpath.is_dir() || !vpath.join("version.json").is_file() {
                            continue;
                        }
                        if let Ok(files) = std::fs::read_dir(&vpath) {
                            for f in files.flatten() {
                                let fname = f.file_name().to_string_lossy().to_string();
                                let Some(action) = fname.strip_suffix(".json") else { continue };
                                if action == "version" || !is_read_only_action(action) {
                                    continue;
                                }
                                let al = action.to_ascii_lowercase();
                                let hay = format!("{} {}", pname.to_ascii_lowercase(), al);
                                let all_match = terms.iter().all(|t| hay.contains(t.as_str()));
                                if all_match && (!terms.is_empty() || prod_filter.is_some()) {
                                    let in_wl = wl.map(|w| is_in_whitelist_filter(w, &pname, action)).unwrap_or(true);
                                    let scope_all = args.get("scope").and_then(|v| v.as_str()) == Some("all");
                                    if wl.map(|w| w.mode != "open").unwrap_or(false) && !scope_all && !in_wl {
                                        continue;
                                    }
                                    scored.push((1, json!({
                                        "product": pname,
                                        "version": vd.file_name().to_string_lossy(),
                                        "action": action,
                                        "note": "本地扩展元数据（调用 get_api_schema 查看参数详情）",
                                        "source": "local_canonical",
                                        "in_whitelist": in_wl,
                                    })));
                                }
                            }
                        }
                        break; // one version per product is enough for discovery hints
                    }
                }
            }
        }
    }

    if scored.is_empty() && terms.len() > 1 {
        if let Some(products) = pack().get("products").and_then(|p| p.as_object()) {
            for (pname, prod_val) in products {
                if let Some(pf) = &prod_filter {
                    if &pname.to_ascii_lowercase() != pf { continue; }
                }
                let version = s(prod_val, "version").unwrap_or("");
                if let Some(apis) = prod_val.get("apis").and_then(|a| a.as_object()) {
                    for (action, entry) in apis {
                        if !is_read_only_action(action) { continue; }
                        let desc = s(entry, "desc").unwrap_or("");
                        let desc_compact: String = desc.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
                        let action_l = action.to_ascii_lowercase();
                        let pname_l = pname.to_ascii_lowercase();
                        let mut score = 0usize;
                        for term in &terms {
                            if let Some(sc) = match_score(&action_l, &desc_compact, &pname_l, term) {
                                score += sc;
                            }
                        }
                        if score > 0 {
                            let params = entry.get("params").and_then(|p| p.as_array()).cloned().unwrap_or_default();
                            let req: Vec<String> = params.iter()
                                .filter(|p| p.get("required").and_then(|b| b.as_bool()).unwrap_or(false))
                                .map(|p| s(p, "raw_name").unwrap_or("").to_string())
                                .collect();
                            let in_wl = wl.map(|w| is_in_whitelist_filter(w, pname, action)).unwrap_or(true);
                            let scope_all = args.get("scope").and_then(|v| v.as_str()) == Some("all");
                            if wl.map(|w| w.mode != "open").unwrap_or(false) && !scope_all && !in_wl {
                                continue;
                            }
                            scored.push((score, json!({
                                "product": pname, "version": version, "action": action,
                                "description_zh": desc, "http_method_meta": s(entry, "method").unwrap_or("POST"),
                                "required_params": req, "score": score, "relaxed_match": true, "in_whitelist": in_wl,
                            })));
                        }
                    }
                }
            }
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| {
        let na = a.1.get("action").and_then(|x| x.as_str()).unwrap_or("");
        let nb = b.1.get("action").and_then(|x| x.as_str()).unwrap_or("");
        // Tie-break: shorter action names are usually the primary list API vs sub-resource APIs
        na.len().cmp(&nb.len()).then_with(|| na.cmp(nb))
    }));
    let total_matches = scored.len();
    let items: Vec<Value> = scored.into_iter().take(limit).map(|(_, v)| v).collect();
    json!({
        "query": query,
        "product_filter": prod_filter,
        "count": items.len(),
        "total_matches": total_matches,
        "builtin_products": pack().get("products").and_then(|p| p.as_object()).map(|o| o.keys().cloned().collect::<Vec<_>>()),
        "matches": items,
        "whitelist_mode": wl.map(|w| w.mode.as_str()).unwrap_or("open"),
        "scope": args.get("scope").and_then(|v| v.as_str()).unwrap_or("whitelist"),
        "next_step": "选定接口后调用 get_api_schema(product, action) 获取参数约束，再用 call_aliyun_api 发起只读调用。默认 scope 仅搜白名单内接口；传 scope='all' 可搜全部只读接口（in_whitelist=false 的接口调用时会在界面弹出审批卡片，用户批准后才会执行）。",
    })
}

pub fn run_schema(product: &str, action: &str, version: Option<&str>, local_canonical: Option<&Path>) -> Result<Value, String> {
    let spec = find_spec(product, action, version, local_canonical)?;
    let params: Vec<Value> = spec.params.iter().map(|p| {
        let mut o = Map::new();
        o.insert("name".into(), json!(p.name));
        o.insert("raw_name".into(), json!(p.raw_name));
        o.insert("type".into(), json!(p.ty));
        o.insert("required".into(), json!(p.required));
        if let Some(st) = &p.style {
            o.insert("param_style".into(), json!(st));
        }
        if let Some(mn) = p.min {
            o.insert("min".into(), json!(mn));
        }
        if let Some(mx) = p.max {
            o.insert("max".into(), json!(mx));
        }
        if !p.help.is_empty() {
            o.insert("help".into(), json!(p.help));
        }
        if let Some(ex) = &p.example {
            o.insert("example".into(), json!(ex));
        }
        if !p.fields.is_empty() {
            o.insert("repeat_fields".into(), Value::Array(p.fields.iter().map(|f| json!({
                "name": f.name, "raw_name": f.raw_name, "type": f.ty, "required": f.required
            })).collect()));
        }
        Value::Object(o)
    }).collect();

    let sample_region = "cn-shanghai";
    let host_hint = resolve_host(&spec, sample_region).map(|x| x.0).unwrap_or_default();
    Ok(json!({
        "product": spec.product,
        "version": spec.version,
        "action": spec.action,
        "description_zh": spec.desc,
        "http_method_meta": spec.method,
        "api_style": spec.api_style,
        "endpoint_example": host_hint,
        "parameters": params,
        "required_params": spec.params.iter().filter(|p| p.required).map(|p| p.name.clone()).collect::<Vec<_>>(),
        "tips": spec.tips,
        "call_notes": [
            "call_aliyun_api 的 params 键可写 name 或 raw_name（忽略大小写与下划线），工具自动转换为实际 RPC 参数名。",
            "repeatList 数组参数（如 Tag）直接传 JSON 对象数组（如 [{\"Key\":\"app\",\"Value\":\"x\"}]），工具自动展开为 Tag.1.Key/Tag.1.Value；普通 string 参数若要求 JSON 字符串格式也可直接传数组/对象，工具会自动 JSON 序列化。",
            "分页接口多用 NextToken/Limit（注意部分接口 Limit 上限为 20），时间参数注意格式（秒/毫秒时间戳或 RFC3339，以参数说明为准）；相对时间 -30m 会自动转换为对应 time 类参数的时间戳。",
            "call_aliyun_api 只读安全，会自动选择正确的 GET/POST 方法（POST-only 接口直接用 POST，GET 被服务器以 UnsupportedHTTPMethod 拒绝时自动用 POST 重试一次）。"
        ],
    }))
}

pub async fn run_call(
    client: &AliyunClient,
    cfg: &AppConfig,
    args: &Value,
    local_canonical: Option<&Path>,
) -> Result<Value, String> {
    let product = s(args, "product").ok_or("product 必填（如 eci / rds / vpc / ecs / cms）")?;
    let action = s(args, "action").ok_or("action 必填（如 DescribeContainerGroups）")?;
    let version = s(args, "version");
    let region = s(args, "region").unwrap_or(&cfg.region).to_string();
    if !valid_region(&region) {
        return Err(format!("非法 region 参数: {region}"));
    }
    let max_items = match args.get("max_items") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(50).clamp(1, 200) as usize,
        Some(Value::String(t)) => t.parse::<u64>().unwrap_or(50).clamp(1, 200) as usize,
        _ => 50,
    };

    let spec = find_spec(product, action, version, local_canonical)?;
    let prepared = build_prepared(&spec, args.get("params").unwrap_or(&Value::Null), &region)?;
    send_prepared(client, &prepared, max_items, &spec.product, spec.from_builtin, &spec.tips).await
}

pub fn tool_definitions(tool_fn: fn(&str, &str, Value, &[&str]) -> Value) -> Vec<Value> {
    vec![
        tool_fn(
            "search_api_meta",
            "按关键词搜索内置只读 OpenAPI 元数据（覆盖 ECS/ECI/RDS/VPC/CMS/SLB/ALB/Redis/MQ/NAS/PolarDB/DTS/ARMS 等 700+ 个只读 RPC 接口，桌面端还支持本地全量元数据目录扩展）。当你需要查内置专用工具未覆盖的云资源信息（如 ECI 实例列表与状态、ECS 实例、RDS 实例详情、VPC/交换机/安全组、负载均衡等）时，先用它找到接口名。",
            json!({
                "query": {"type": "string", "description": "搜索关键词，支持中文描述或英文接口名片段（如 'ECI 实例'、'DescribeMetric'、'VPC 交换机'）"},
                "product": {"type": "string", "description": "可选，限定产品目录名（如 eci, ecs, rds, vpc, cms, r-kvstore, amqp-open）"},
                "limit": {"type": "integer", "description": "最多返回候选数，默认 10（1-30）"},
                "scope": {"type": "string", "description": "whitelist（默认，仅搜索白名单内接口） | all（搜索所有只读接口并用 in_whitelist 标记是否已放行）"}
            }),
            &[],
        ),
        tool_fn(
            "get_api_schema",
            "获取指定只读 OpenAPI 接口的完整参数说明（参数名、类型、必填、取值范围、repeatList 数组子字段、调用提示）。在调用 call_aliyun_api 前建议先查看本说明以确保参数正确。",
            json!({
                "product": {"type": "string", "description": "产品目录名（来自 search_api_meta 返回的 product，如 eci）"},
                "action": {"type": "string", "description": "接口名（如 DescribeContainerGroups）"},
                "version": {"type": "string", "description": "可选 API 版本号，默认使用元数据对应版本"}
            }),
            &["product", "action"],
        ),
        tool_fn(
            "call_aliyun_api",
            "按元数据调用已收录的只读阿里云 RPC 接口（严格只读，域名仅限 *.aliyuncs.com）。受用户白名单管控：若目标接口不在白名单内，工具会挂起等待用户在弹出的审批卡片上选择（仅本次允许/本会话允许/永久加入白名单），批准后会原地继续执行并返回真实结果；若用户拒绝或超时则不发起请求。请耐心使用返回结果作答，不要在拒绝后反复重试。",
            json!({
                "product": {"type": "string", "description": "产品目录名，如 eci、ecs、rds、vpc、cms"},
                "action": {"type": "string", "description": "只读接口名，如 DescribeContainerGroups"},
                "params": {"type": "object", "description": "接口参数键值对（如 {\"RegionId\":\"cn-shanghai\",\"Limit\":10}），支持 snake_case 或 PascalCase 键名"},
                "region": {"type": "string", "description": "目标地域（默认使用当前配置的 region，会补齐 RegionId）"},
                "version": {"type": "string", "description": "可选指定 API 版本号"},
                "max_items": {"type": "integer", "description": "返回结果中数组字段最多保留条数，默认 50（1-200）"}
            }),
            &["product", "action"],
        ),
    ]
}

pub async fn run_tool(client: &AliyunClient, cfg: &AppConfig, name: &str, args: &Value) -> Result<Value, String> {
    let local = local_canonical_dir();
    match name {
        "search_api_meta" => Ok(run_search(args, local.as_deref(), None)),
        "get_api_schema" => {
            let p = s(args, "product").ok_or("product 必填")?;
            let a = s(args, "action").ok_or("action 必填")?;
            run_schema(p, a, s(args, "version"), local.as_deref())
        }
        "call_aliyun_api" => run_call(client, cfg, args, local.as_deref()).await,
        other => Err(format!("非元数据工具: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_pack_integrity_and_key_apis() {
        let prods = pack().get("products").unwrap().as_object().unwrap();
        assert!(prods.len() >= 12);
        let total: usize = prods.values().map(|p| p.get("apis").unwrap().as_object().unwrap().len()).sum();
        assert!(total >= 650, "expected >=650 builtin read-only APIs, got {total}");

        let spec = find_spec("eci", "DescribeContainerGroups", None, None).unwrap();
        assert_eq!(spec.version, "2018-08-08");
        assert_eq!(spec.method.to_uppercase(), "GET|POST");

        let st = find_spec("eci", "DescribeContainerGroupStatus", None, None).unwrap();
        assert_eq!(st.method, "POST");

        let cms = find_spec("cms", "DescribeMetricList", None, None).unwrap();
        assert_eq!(cms.version, "2019-01-01");
        assert!(cms.endpoints.values().any(|e| e.contains("metrics")));

        let pol = find_spec("polardb", "DescribeDBClusters", None, None).unwrap();
        let (host, src) = resolve_host(&pol, "cn-shanghai").unwrap();
        assert_eq!(host, "polardb.aliyuncs.com");
        assert_eq!(src, "official_endpoint_table");
    }

    #[test]
    fn read_only_guard_and_injection_rejected() {
        assert!(is_read_only_action("DescribeInstances"));
        assert!(is_read_only_action("ListTagResources"));
        assert!(!is_read_only_action("CreateInstance"));
        assert!(!is_read_only_action("ExecContainerCommand"));
        assert!(!is_read_only_action("DeleteEipAddress"));
        assert!(!is_read_only_action("../../etc/passwd"));
        assert!(find_spec("eci", "DeleteContainerGroup", None, None).is_err());
        assert!(find_spec("../evil", "DescribeInstances", None, None).is_err());

        let spec = find_spec("ecs", "DescribeInstances", None, None).unwrap();
        assert!(resolve_host(&spec, "cn-shanghai.evil.com").is_err());
        assert!(resolve_host(&spec, "cn-shanghai/foo").is_err());
        assert!(resolve_host(&spec, "cn-shanghai").unwrap().0.ends_with(".aliyuncs.com"));
    }

    #[test]
    fn repeatlist_and_param_serialization() {
        let spec = find_spec("eci", "DescribeContainerGroups", None, None).unwrap();
        let args = json!({
            "region_id": "cn-shanghai",
            "limit": "5",
            "withEvent": true,
            "container_group_ids": ["eci-a", "eci-b"],
            "tag": [{"Key": "env", "Value": "prod"}, {"key": "team", "value": "infra"}]
        });
        let prep = prepare_call(&spec, &args, "cn-shanghai", 1_700_000_000).unwrap();
        assert_eq!(prep.method, "GET"); // GET|POST defaults to GET, with automatic POST retry on 403
        assert_eq!(prep.params.get("RegionId").map(String::as_str), Some("cn-shanghai"));
        assert_eq!(prep.params.get("Limit").map(String::as_str), Some("5"));
        assert_eq!(prep.params.get("WithEvent").map(String::as_str), Some("true"));
        assert_eq!(prep.params.get("Tag.1.Key").map(String::as_str), Some("env"));
        assert_eq!(prep.params.get("Tag.2.Value").map(String::as_str), Some("infra"));
        assert_eq!(prep.params.get("ContainerGroupIds").map(String::as_str), Some(r#"["eci-a","eci-b"]"#));

        // POST-only spec picks POST directly
        let st = find_spec("eci", "DescribeContainerGroupStatus", None, None).unwrap();
        let sprep = prepare_call(&st, &json!({"Limit": 10}), "cn-shanghai", 1_700_000_000).unwrap();
        assert_eq!(sprep.method, "POST");
    }

    #[test]
    fn unknown_param_and_missing_required_and_range_checks() {
        let spec = find_spec("eci", "DescribeContainerLog", None, None).unwrap();
        let err = prepare_call(&spec, &json!({"ContainerGroupId": "eci-1"}), "cn-shanghai", 0).unwrap_err();
        assert!(err.contains("缺少必填参数"), "unexpected err: {err}");

        let err2 = prepare_call(&spec, &json!({"ContainerGroupId": "eci-1", "ContainerName": "app", "BogusKey": 1}), "cn-shanghai", 0).unwrap_err();
        assert!(err2.contains("未声明的参数"), "unexpected err: {err2}");
    }

    #[test]
    fn relative_time_only_for_time_params() {
        let spec = find_spec("cms", "DescribeMetricList", None, None).unwrap();
        let prep = prepare_call(&spec, &json!({"MetricName": "cpu", "Namespace": "acs_ecs_dashboard", "StartTime": "-30m"}), "cn-shanghai", 1_700_000_000).unwrap();
        let st = prep.params.get("StartTime").unwrap().parse::<i64>().unwrap();
        // cms StartTime is millisecond epoch: (now - 1800) * 1000
        assert_eq!(st, (1_700_000_000 - 1800) * 1000);

        let spec2 = find_spec("eci", "DescribeContainerGroups", None, None).unwrap();
        assert!(prepare_call(&spec2, &json!({"Limit": "-30m"}), "cn-shanghai", 1_700_000_000).is_err());
    }

    #[test]
    fn response_formatting_parses_datapoints_and_keeps_valid_json() {
        let mut big_items = Vec::new();
        for i in 0..200 {
            big_items.push(json!({"id": i, "payload": "x".repeat(4000)}));
        }
        let raw = json!({
            "RequestId": "req-123",
            "Datapoints": "[{\"Average\": 12.5, \"timestamp\": 123456}]",
            "Items": big_items,
        });
        let out = format_result_json(&raw, 50, RESPONSE_CHAR_BUDGET, json!({"ok": true}));
        assert!(out.get("Datapoints").and_then(|d| d.as_array()).is_some(), "Datapoints should be parsed array");
        let serialized = serde_json::to_string(&out).unwrap();
        assert!(serialized.chars().count() <= RESPONSE_CHAR_BUDGET, "size={} exceeds budget", serialized.chars().count());
        assert!(serde_json::from_str::<Value>(&serialized).is_ok(), "output must stay valid JSON");
    }

    #[test]
    fn natural_chinese_query_recalls_container_groups_first_try() {
        let res = run_search(&json!({"query": "ECI 容器组列表查询", "limit": 5}), None, None);
        let matches = res.get("matches").and_then(|m| m.as_array()).unwrap();
        assert!(!matches.is_empty(), "Chinese query should return candidates");
        assert_eq!(matches[0]["action"], "DescribeContainerGroups", "expected DescribeContainerGroups first, got {matches:?}");
        // Also relaxed multi-term without stopwords
        let res2 = run_search(&json!({"query": "ecs instance 实例 foo-unknown-word", "limit": 3}), None, None);
        assert!(res2.get("total_matches").and_then(|x| x.as_u64()).unwrap_or(0) > 0);
    }

    #[test]
    fn whitelist_filter_limits_search_and_scope_all_marks() {
        let wl = WhitelistFilter {
            mode: "whitelist".to_string(),
            products: vec!["ecs".to_string()],
            apis: vec!["rds/DescribeDBInstances".to_string()],
            session_keys: vec![],
        };
        // Default scope: searching rds only returns whitelisted exact API
        let res = run_search(&json!({"product": "rds", "query": "", "limit": 10}), None, Some(&wl));
        let items = res["matches"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["action"], "DescribeDBInstances");
        assert_eq!(items[0]["in_whitelist"], true);

        // scope=all returns unwhitelisted items marked in_whitelist=false
        let res2 = run_search(&json!({"product": "rds", "query": "", "limit": 30, "scope": "all"}), None, Some(&wl));
        let items2 = res2["matches"].as_array().unwrap();
        assert!(items2.len() > 1);
        assert!(items2.iter().any(|x| x["in_whitelist"] == false));
        assert!(is_in_whitelist_filter(&wl, "ecs", "DescribeVpcs"));
        assert!(!is_in_whitelist_filter(&wl, "nas", "DescribeFileSystems"));
    }
}
