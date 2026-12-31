import type { AlertItem, AppConfig, Dashboard } from "../lib/types";

export type { AlertItem, AppConfig, Dashboard };

export type ViewName = "overview" | "alerts" | "agent" | "settings" | "ops" | "tools";
export type Category = "cpu" | "memory" | "disk" | "network" | "mq" | "db" | "app";
export type SevGroup = "P1" | "P2" | "P3" | "P4" | "ERR";
export type RangeKey = "1h" | "24h" | "7d";

export interface MetricReading {
  num: number;
  thr: number;
  unit: string;
  valueText: string;
  thresholdText: string;
}

export interface WbAlert {
  raw: AlertItem;
  uid: string;
  groupKey: string;
  sevGroup: SevGroup;
  sevText: string;
  category: Category;
  sourceUpper: string;
  statusLabel: string;
  activeLike: boolean;
  ruleError: boolean;
  instanceText: string;
  subText: string;
  valueText: string | null;
  thresholdText: string | null;
  reading: MetricReading | null;
  durationText: string;
  tsText: string;
}

export interface AlertFilters {
  cat: Category | "all";
  sevs: Set<SevGroup>;
  source: "all" | "arms" | "cms" | "sls";
  status: "all" | "firing" | "resolved" | "silenced";
  q: string;
  sort: "severity" | "duration" | "recent";
}

export interface HistorySample {
  ts: number;
  p1: number;
  p2: number;
  p3plus: number;
  mq: number;
}

export interface ToolStep {
  id: string;
  name: string;
  args: unknown;
  status: "pending" | "running" | "success" | "error" | "cancelled";
  startedAt: number;
  duration_ms?: number | null;
  error?: string | null;
}

export interface ChatMsg {
  key: string;
  role: "user" | "assistant";
  content: string;
  thinking?: string;
  tools: ToolStep[];
  streaming?: boolean;
  stopped?: boolean;
  error?: string;
  timeText: string;
  alertRefs?: string[];
  skillsUsed?: string[];
  savedFile?: string;
  stepsOpen?: boolean;
  thinkingOpen?: boolean;
}

export interface LocalSession {
  id: string;
  title: string;
  updated_at: number;
  messages: ChatMsg[];
  loaded: boolean;
}

export interface SkillItem {
  id: string;
  name: string;
  description: string;
}

export interface AgentModelInfo {
  provider: string;
  model: string;
  baseUrl: string;
}

export interface WorkbenchIntent {
  view: string | null;
  alert: string | null;
  skill: string | null;
  prompt: string | null;
  seq: number;
}
