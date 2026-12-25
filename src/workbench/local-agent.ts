import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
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
  return new Promise<void>((resolve, reject) => {
    const buffer = new Map<number, Record<string, any>>();
    let processedSeq = 0;
    let finished = false;
    let unlisten: (() => void) | null = null;
    let syncTimer: ReturnType<typeof setInterval> | null = null;
    let syncInFlight = false;

    const cleanup = () => {
      if (syncTimer) { clearInterval(syncTimer); syncTimer = null; }
      if (unlisten) { unlisten(); unlisten = null; }
      signal?.removeEventListener("abort", onAbort);
    };

    const onAbort = () => {
      if (finished) return;
      finished = true;
      cleanup();
      invoke("local_agent_cancel", { job_id: jobId }).catch(() => {});
      reject(new DOMException("Aborted", "AbortError"));
    };
    if (signal?.aborted) { onAbort(); return; }
    signal?.addEventListener("abort", onAbort, { once: true });

    const drain = () => {
      while (!finished && buffer.has(processedSeq)) {
        const ev = buffer.get(processedSeq)!;
        buffer.delete(processedSeq);
        processedSeq += 1;
        onEvent(ev);
        if (ev.type === "end") {
          finished = true;
          cleanup();
          resolve();
          return;
        }
      }
    };

    const pullMissing = async () => {
      if (finished || syncInFlight) return;
      syncInFlight = true;
      try {
        const r = await invoke<{ events: Array<Record<string, any>>; done: boolean; next_seq: number }>(
          "local_agent_job_events",
          { job_id: jobId, after_seq: processedSeq },
        );
        for (const ev of r.events || []) {
          const seq = typeof ev.seq === "number" ? ev.seq : processedSeq;
          if (seq >= processedSeq && !buffer.has(seq)) buffer.set(seq, ev);
        }
        drain();
        if (!finished && r.done) {
          finished = true;
          cleanup();
          onEvent({ type: "end" });
          resolve();
        }
      } catch {
        // Transient IPC pull errors ignored; listen channel remains active
      } finally {
        syncInFlight = false;
      }
    };

    listen<Record<string, any>>("local-agent-event", (event) => {
      const payload = event.payload;
      if (!payload || payload.job_id !== jobId || finished) return;
      const seq = payload.seq;
      if (typeof seq === "number") {
        if (seq >= processedSeq && !buffer.has(seq)) buffer.set(seq, payload);
        drain();
      } else {
        onEvent(payload);
      }
    }).then((un) => {
      if (finished) { un(); return; }
      unlisten = un;
      pullMissing().then(() => {
        if (!finished) syncTimer = setInterval(pullMissing, 600);
      });
    }).catch((err) => {
      finished = true;
      cleanup();
      reject(err);
    });
  });
}
