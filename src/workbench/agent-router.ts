import {
  agentApi as remoteApi,
  streamJob as remoteStream,
  type AgentOpts,
} from "./agent-api";
import { localAgentApi, localStreamJob, isLocalAgentAvailable } from "./local-agent";
import type { SkillItem } from "./types";
import type { SessionSummaryDto, SessionDetailDto } from "./agent-api";

let localMode = false;

export function setLocalAgentMode(enabled: boolean): void {
  localMode = Boolean(enabled && isLocalAgentAvailable());
}

export function isLocalAgentMode(): boolean {
  return localMode;
}

export const routedAgentApi = {
  health: (o: AgentOpts) => (localMode ? localAgentApi.health(o) : remoteApi.health(o)),
  settings: (o: AgentOpts) => (localMode ? localAgentApi.settings(o) : remoteApi.settings(o)),
  skills: (o: AgentOpts): Promise<SkillItem[]> => (localMode ? localAgentApi.skills(o) : remoteApi.skills(o)),
  sessions: (o: AgentOpts): Promise<SessionSummaryDto[]> => (localMode ? localAgentApi.sessions(o) : remoteApi.sessions(o)),
  session: (o: AgentOpts, id: string): Promise<SessionDetailDto> => (localMode ? localAgentApi.session(o, id) : remoteApi.session(o, id)),
  renameSession: (o: AgentOpts, id: string, title: string) => (localMode ? localAgentApi.renameSession(o, id, title) : remoteApi.renameSession(o, id, title)),
  deleteSession: (o: AgentOpts, id: string) => (localMode ? localAgentApi.deleteSession(o, id) : remoteApi.deleteSession(o, id)),
  compactSession: (o: AgentOpts, id: string) => (localMode ? localAgentApi.compactSession(o, id) : remoteApi.compactSession(o, id)),
  searchAlerts: (o: AgentOpts, q: string) => (localMode ? localAgentApi.searchAlerts(o, q) : remoteApi.searchAlerts(o, q)),
  chat: (
    o: AgentOpts,
    body: { session_id?: string; message: string; alert_ids: string[]; skills: string[] },
  ) => (localMode ? localAgentApi.chat(o, body) : remoteApi.chat(o, body)),
  observability: (
    o: AgentOpts,
    kind: "logs" | "metrics" | "traces",
    params: Record<string, string | number>,
  ) => (localMode ? localAgentApi.observability(o, kind, params) : remoteApi.observability(o, kind, params)),
};

export function routedStreamJob(
  o: AgentOpts,
  jobId: string,
  onEvent: (event: Record<string, any>) => void,
  signal?: AbortSignal,
): Promise<void> {
  return localMode
    ? localStreamJob(o, jobId, onEvent, signal)
    : remoteStream(o, jobId, onEvent, signal);
}