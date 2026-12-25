import type {
  AlertFilters,
  AppConfig,
  Category,
  ChatMsg,
  Dashboard,
  HistorySample,
  RangeKey,
  SkillItem,
  ViewName,
  WbAlert,
} from "./types";
import type { SessionSummaryDto } from "./agent-api";

export interface AgentPickerState {
  kind: "alert" | "skill";
  query: string;
  remoteAlerts: Array<{
    id: string;
    title: string;
    severity: string;
    source: string;
    instance: string | null;
  }> | null;
}

export interface AgentViewState {
  online: boolean;
  checked: boolean;
  model: string;
  provider: string;
  contextTokens: number;
  contextLimit: number;
  skills: SkillItem[];
  summaries: SessionSummaryDto[];
  messagesCache: Record<string, ChatMsg[]>;
  draftMessages: ChatMsg[];
  activeId: string | null;
  attachedUids: string[];
  selectedSkillIds: string[];
  picker: AgentPickerState | null;
  abortMap: Record<string, AbortController>;
  runningLocal: boolean;
  inspTab: "logs" | "metrics" | "traces";
  inspAlertUid: string | null;
  obsResult: string;
  obsLoading: boolean;
}

export interface WbState {
  view: ViewName;
  range: RangeKey;
  dash: Dashboard | null;
  config: AppConfig | null;
  wbAlerts: WbAlert[];
  filters: AlertFilters;
  mutedUntil: Record<string, number>;
  history: HistorySample[];
  drawerUid: string | null;
  lastFocusAlertUid: string | null;
  agent: AgentViewState;
  settingsDraft: {
    enableArms: boolean;
    enableCms: boolean;
    enableSls: boolean;
    enableProm: boolean;
    autostart: boolean;
    agentMode: "local" | "external";
    dirty: boolean;
  };
  cryptoMode: "export" | "import";
  importBytes: number[] | null;
}

export const CATEGORY_KEYS: Category[] = [
  "cpu",
  "memory",
  "disk",
  "network",
  "mq",
  "db",
  "app",
];
