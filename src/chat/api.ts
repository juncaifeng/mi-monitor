import type { AgentAlert, AgentSkill, ChatSession } from "./types";

export interface ApiOptions {
  base: string;
  token: string;
}

async function request<T>(
  opts: ApiOptions,
  path: string,
  init: RequestInit = {},
): Promise<T> {
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
    ...(init.headers as Record<string, string> | undefined),
  };
  if (opts.token) headers.Authorization = `Bearer ${opts.token}`;
  const res = await fetch(`${opts.base}${path}`, { ...init, headers });
  if (!res.ok) {
    throw new Error(`${res.status} ${(await res.text()).slice(0, 200)}`);
  }
  return (await res.json()) as T;
}

export const api = {
  skills: (o: ApiOptions) =>
    request<{ skills: AgentSkill[] }>(o, "/api/skills").then((r) => r.skills),
  sessions: (o: ApiOptions) =>
    request<{ sessions: ChatSession[] }>(o, "/api/sessions").then((r) => r.sessions),
  session: (o: ApiOptions, id: string) =>
    request<{
      id: string;
      title: string;
      tokens?: number;
      context_limit?: number;
      compacted_count?: number;
      messages: Array<{ role: string; content: string; compacted?: boolean }>;
    }>(o, `/api/sessions/${id}`),
  compactSession: (o: ApiOptions, id: string) =>
    request<{
      summary: string;
      before_tokens: number;
      after_tokens: number;
      compacted: number;
    }>(o, `/api/sessions/${id}/compact`, { method: "POST" }),
  createSession: (o: ApiOptions) =>
    request<ChatSession>(o, "/api/sessions", { method: "POST", body: "{}" }),
  deleteSession: (o: ApiOptions, id: string) =>
    request<{ ok: boolean }>(o, `/api/sessions/${id}`, { method: "DELETE" }),
  renameSession: (o: ApiOptions, id: string, title: string) =>
    request<ChatSession>(o, `/api/sessions/${id}`, {
      method: "PATCH",
      body: JSON.stringify({ title }),
    }),
  searchAlerts: (o: ApiOptions, q: string) =>
    request<{ alerts: AgentAlert[] }>(
      o,
      `/api/alerts/search?q=${encodeURIComponent(q)}&limit=20`,
    ).then((r) => r.alerts),
  observability: (
    o: ApiOptions,
    kind: "logs" | "metrics" | "traces",
    params: Record<string, string | number>,
  ) => {
    const qs = new URLSearchParams(
      Object.entries(params).map(([key, value]) => [key, String(value)]),
    );
    return request<any>(o, `/api/observability/${kind}?${qs}`);
  },
  chat: (
    o: ApiOptions,
    body: { session_id?: string; message: string; alert_ids: string[]; skills: string[] },
  ) =>
    request<{ job_id: string; session_id: string }>(o, "/api/chat", {
      method: "POST",
      body: JSON.stringify(body),
    }),
};

export async function streamJob(
  opts: ApiOptions,
  jobId: string,
  onEvent: (event: any) => void,
): Promise<void> {
  const headers: Record<string, string> = {};
  if (opts.token) headers.Authorization = `Bearer ${opts.token}`;
  const res = await fetch(`${opts.base}/api/jobs/${jobId}/events`, { headers });
  if (!res.ok) throw new Error(`事件流 ${res.status}`);
  if (!res.body) throw new Error("当前环境不支持流式读取");
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    const chunks = buffer.split("\n\n");
    buffer = chunks.pop() || "";
    for (const chunk of chunks) {
      const line = chunk.split("\n").find((l) => l.startsWith("data: "));
      if (!line) continue;
      try {
        const event = JSON.parse(line.slice(6));
        onEvent(event);
        if (event.type === "end") return;
      } catch {
        // ignore malformed events
      }
    }
  }
}
