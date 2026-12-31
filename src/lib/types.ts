export interface SourceStats {
  active_p1: number;
  active_p2: number;
  active_p3plus: number;
  total_24h: number;
}

export interface Totals {
  active_p1: number;
  active_p2: number;
  active_p3plus: number;
  active_total: number;
  sls_firing: number;
  sls_rule_errors: number;
  cms_active: number;
}

export interface AlertItem {
  id: string;
  source: string;
  severity: string;
  status: string;
  title: string;
  instance: string | null;
  ts: number;
  detail: string | null;
}

export interface MqQueue {
  queue: string;
  vhost: string;
  value: number;
}

export interface MqStats {
  backlog: number;
  queues: MqQueue[];
}

export interface Dashboard {
  last_poll: string | null;
  poll_ok: boolean;
  error: string | null;
  arms: SourceStats;
  cms: SourceStats;
  sls: SourceStats;
  alerts: AlertItem[];
  totals: Totals;
  mq: MqStats;
}

export interface ThresholdRule {
  id: string;
  name: string;
  metric: string;
  op: string;
  value: number;
  window_min: number;
  cooldown_min: number;
  enabled: boolean;
  notify: boolean;
}

export interface AgentModel {
  id: string;
  context_window: number;
  max_output?: number;
}

export interface AgentProvider {
  id: string;
  name: string;
  type: string;
  base_url: string;
  models: AgentModel[];
  default_context_window?: number;
  models_hint?: string;
  docs?: string;
  custom?: boolean;
}

export interface AgentSettings {
  provider: string;
  model: string;
  base_url: string;
  api_key: string;
  api_key_set: boolean;
  temperature: number;
  max_steps: number;
  context_window_override: number;
  context_window: number;
  service_token: string;
}

export interface AppConfig {
  ak: string;
  sk: string;
  region: string;
  interval_secs: number;
  window_hours: number;
  enable_arms: boolean;
  enable_cms: boolean;
  enable_sls: boolean;
  enable_prom: boolean;
  prom_region: string;
  prom_instance_id: string;
  prom_uid: string;
  prom_product: string;
  prom_query: string;
  prom_top_query: string;
  agent_url: string;
  agent_token: string;
  chat_hotkey: string;
  autostart: boolean;
  thresholds: ThresholdRule[];
  window_pos: [number, number] | null;
  agent_mode?: string;
  llm_base_url?: string;
  llm_model?: string;
  llm_api_key?: string;
  llm_context_window?: number;
  agent_max_steps?: number;
  openapi_whitelist_mode?: string;
  openapi_allowed_products?: string[];
  openapi_allowed_apis?: string[];
}

export const METRIC_LABELS: Record<string, string> = {
  active_p1: "P1 活跃告警数",
  active_p1p2: "P1+P2 活跃告警数",
  active_p3plus: "P3+ 活跃告警数",
  active_total: "活跃告警总数",
  cms_active: "CMS 活跃告警数",
  sls_firing: "SLS 触发中告警数",
  sls_rule_errors: "SLS 规则执行报错数",
  new_p2plus_window: "窗口内新增 P2+ 告警数",
  mq_backlog: "MQ 积压数",
};

export const REGIONS = [
  "cn-hangzhou",
  "cn-shanghai",
  "cn-beijing",
  "cn-shenzhen",
  "cn-chengdu",
  "cn-qingdao",
  "cn-hongkong",
];

export function severityClass(severity: string): string {
  switch (severity) {
    case "P1":
      return "sev-p1";
    case "P2":
      return "sev-p2";
    case "P3":
      return "sev-p3";
    case "P4":
      return "sev-p4";
    default:
      return "sev-info";
  }
}

export function sourceLabel(source: string): string {
  switch (source) {
    case "arms":
      return "ARMS";
    case "cms":
      return "CMS";
    case "sls":
      return "SLS";
    default:
      return source.toUpperCase();
  }
}

export function fmtTs(ts: number): string {
  if (!ts) return "--";
  const d = new Date(ts * 1000);
  const now = new Date();
  const sameDay = d.toDateString() === now.toDateString();
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  if (sameDay) return `${hh}:${mm}`;
  const mo = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  return `${mo}-${dd} ${hh}:${mm}`;
}

export function fmtQty(n: number | null | undefined): string {
  if (n == null || Number.isNaN(n)) return "0";
  if (n >= 10000) return `${(n / 1000).toFixed(1)}k`;
  return String(Math.round(n));
}
