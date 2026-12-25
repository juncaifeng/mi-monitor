import { invoke } from "@tauri-apps/api/core";
import type { AgentOpts } from "./agent-api";
import type { SkillItem } from "./types";
import type { SessionDetailDto, SessionSummaryDto } from "./agent-api";

export function isLocalAgentAvailable(): boolean {
  return Boolean(window.__TAURI_INTERNALS__);
}

export const localAgentApi = {
  health: (_o: AgentOpts) =>
    invoke<Record<string, unknown>>("local_agent_health"),
  settings: (_o: AgentOpts) =>
    invoke<Record<string, unknown>>("local_agent_settings"),
  skills: async (_o: AgentOpts): Promise<SkillItem[]> => {
    const r = await invoke<{ skills: SkillItem[] }>("local_agent_skills");
    return r.skills || [];
  },
  sessions: async (_o: AgentOpts): Promise<SessionSummaryDto[]> => {
    const r = await invoke<{ sessions: SessionSummaryDto[] }>("local_agent_sessions");
    return r.sessions || [];
  },
  session: (_o: AgentOpts, id: string): Promise<SessionDetailDto> =>
    invoke<SessionDetailDto>("local_agent_session", { session_id: id }),
  renameSession: (_o: AgentOpts, id: string, title: string) =>
    invoke("local_agent_rename_session", { session_id: id, title }),
  deleteSession: (_o: AgentOpts, id: string) =>
    invoke("local_agent_delete_session", { session_id: id }),
  compactSession: (_o: AgentOpts, id: string) =>
    invoke<{ summary: string; before_tokens: number; after_tokens: number; compacted: number }>(
      "local_agent_compact",
      { session_id: id },
    ),
  searchAlerts: async (
    _o: AgentOpts,
    _q: string,
  ): Promise<Array<{ id: string; source: string; title: string; instance: string | null; severity: string }>> => {
    // Local Rust tools accept native IDs and names directly; context text carries full details.
    return [];
  },
  chat: (
    _o: AgentOpts,
    body: { session_id?: string; message: string; alert_ids: string[]; skills: string[] },
  ) =>
    invoke<{ job_id: string; session_id: string }>("local_agent_chat", {
      session_id: body.session_id || null,
      message: body.message,
      alert_ids: body.alert_ids || [],
      skills: body.skills || [],
    }),
  observability: (
    _o: AgentOpts,
    kind: "logs" | "metrics" | "traces",
    params: Record<string, string | number>,
  ) =>
    invoke<unknown>("local_agent_observability", { kind, params }),
};

export async function localStreamJob(
  _opts: AgentOpts,
  jobId: string,
  onEvent: (event: Record<string, any>) => void,
  signal?: AbortSignal,
): Promise<void> {
  let afterSeq = 0;
  const sleep = (ms: number) =>
    new Promise<void>((resolve, reject) => {
      const t = setTimeout(resolve, ms);
      if (signal) {
        signal.addEventListener(
          "abort",
          () => {
            clearTimeout(t);
            reject(new DOMException("Aborted", "AbortError"));
          },
          { once: true },
        );
      }
    });

  while (true) {
    if (signal?.aborted) {
      invoke("local_agent_cancel", { job_id: jobId }).catch(() => {});
      throw new DOMException("Aborted", "AbortError");
    }
    const r = await invoke<{ events: Array<Record<string, any>>; done: boolean; next_seq: number }>(
      "local_agent_job_events",
      { job_id: jobId, after_seq: afterSeq },
    );
    let sawEnd = false;
    for (const ev of r.events || []) {
      if (signal?.aborted) {
        invoke("local_agent_cancel", { job_id: jobId }).catch(() => {});
        throw new DOMException("Aborted", "AbortError");
      }
      onEvent(ev);
      if (ev.type === "end") sawEnd = true;
    }
    afterSeq = r.next_seq ?? afterSeq + (r.events?.length || 0);
    if (sawEnd) return;
    if (r.done) {
      onEvent({ type: "end" });
      return;
    }
    await sleep(120);
  }
}