export interface AgentOpts {
  base: string;
  token: string;
}

export interface AgentSkillDto {
  id: string;
  name: string;
  description: string;
}

export interface SessionSummaryDto {
  id: string;
  title: string;
  created_at: number;
  updated_at: number;
}

export interface SessionDetailDto {
  id: string;
  title: string;
  updated_at: number;
  tokens?: number;
  context_limit?: number;
  messages: Array<{
    role: string;
    content: string;
    compacted?: number | boolean;
    meta?: { alert_ids?: string[]; skills?: string[] };
    created_at?: number;
  }>;
}

async function request<T>(
  opts: AgentOpts,
  path: string,
  init: RequestInit = {},
  timeoutMs = 12000,
): Promise<T> {
  const headers: Record<string, string> = {
    ...(init.headers as Record<string, string> | undefined),
  };
  if (init.body !== undefined) headers["Content-Type"] = "application/json";
  if (opts.token) headers.Authorization = `Bearer ${opts.token}`;
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    const res = await fetch(`${opts.base}${path}`, {
      ...init,
      headers,
      signal: ctrl.signal,
    });
    if (!res.ok) {
      const text = await res.text();
      throw new Error(`${res.status} ${text.slice(0, 200)}`);
    }
    return (await res.json()) as T;
  } finally {
    clearTimeout(timer);
  }
}

export const agentApi = {
  health: (o: AgentOpts) =>
    request<Record<string, unknown>>(o, "/api/health", {}, 6000),
  settings: (o: AgentOpts) =>
    request<Record<string, unknown>>(o, "/api/settings", {}, 8000),
  skills: (o: AgentOpts) =>
    request<{ skills: AgentSkillDto[] }>(o, "/api/skills")
      .then((r) => r.skills),
  sessions: (o: AgentOpts) =>
    request<{ sessions: SessionSummaryDto[] }>(o, "/api/sessions")
      .then((r) => r.sessions),
  session: (o: AgentOpts, id: string) =>
    request<SessionDetailDto>(o, `/api/sessions/${encodeURIComponent(id)}`),
  renameSession: (o: AgentOpts, id: string, title: string) =>
    request(o, `/api/sessions/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify({ title }),
    }),
  deleteSession: (o: AgentOpts, id: string) =>
    request(o, `/api/sessions/${encodeURIComponent(id)}`, { method: "DELETE" }),
  compactSession: (o: AgentOpts, id: string) =>
    request<{ summary: string; before_tokens: number; after_tokens: number; compacted: number }>(
      o,
      `/api/sessions/${encodeURIComponent(id)}/compact`,
      { method: "POST", body: "{}" },
      60000,
    ),
  searchAlerts: (o: AgentOpts, q: string) =>
    request<{ alerts: Array<{ id: string; source: string; title: string; instance: string | null; severity: string }> }>(
      o,
      `/api/alerts/search?q=${encodeURIComponent(q)}&limit=20`,
      {},
      5000,
    ).then((r) => r.alerts || []),
  chat: (
    o: AgentOpts,
    body: { session_id?: string; message: string; alert_ids: string[]; skills: string[] },
  ) =>
    request<{ job_id: string; session_id: string }>(o, "/api/chat", {
      method: "POST",
      body: JSON.stringify(body),
    }, 15000),
  analyze: (o: AgentOpts, body: { alert_id: string; focus?: string }) =>
    request<{ job_id: string }>(o, "/api/analyze", {
      method: "POST",
      body: JSON.stringify(body),
    }, 15000),
  observability: (
    o: AgentOpts,
    kind: "logs" | "metrics" | "traces",
    params: Record<string, string | number>,
  ) => {
    const qs = new URLSearchParams(
      Object.entries(params).map(([k, v]) => [k, String(v)]),
    );
    return request<unknown>(o, `/api/observability/${kind}?${qs.toString()}`, {}, 30000);
  },
};

export async function streamJob(
  opts: AgentOpts,
  jobId: string,
  onEvent: (event: Record<string, any>) => void,
  signal?: AbortSignal,
): Promise<void> {
  const headers: Record<string, string> = {};
  if (opts.token) headers.Authorization = `Bearer ${opts.token}`;
  const res = await fetch(`${opts.base}/api/jobs/${encodeURIComponent(jobId)}/events`, {
    headers,
    signal: signal || null,
  });
  if (!res.ok) throw new Error(`事件流 ${res.status}`);
  if (!res.body) throw new Error("当前环境不支持流式读取");
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  try {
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
          // ignore malformed frame
        }
      }
    }
  } finally {
    try { await reader.cancel(); } catch { /* already closed */ }
  }
}

export function friendlyAgentError(err: unknown): string {
  const text = String((err as Error)?.message || err);
  if (err instanceof DOMException && err.name === "AbortError") {
    return "已停止";
  }
  if (/Failed to fetch|NetworkError|Load failed|ERR_CONNECTION|aborted/i.test(text)) {
    return "无法连接 Agent 服务：请在电脑上运行 agent-service/start.bat，或在「设置与通知」中检查服务地址与 Token。";
  }
  if (/^401|^403/.test(text)) {
    return "Agent 服务鉴权失败：请检查设置中的服务 Token 是否与 agent-service 的 service_token 一致。";
  }
  return text;
}

const TOOL_DESCS: Record<string, string> = {
  search_alerts: "检索符合条件的告警列表",
  alert_detail: "读取告警详情与原始指标信息",
  alert_rule: "查询告警对应的规则配置",
  alert_history: "查询该告警的历史触发与恢复记录",
  related_alerts: "查询时间窗口内的关联告警",
  metrics_around: "查询告警前后的指标曲线",
  traces_around: "检索相关调用链路与慢请求",
  logs_around: "查询时间窗口内的相关日志",
  mq_metrics: "查询 RabbitMQ 队列积压与流量指标",
  mq_consumers: "查询队列消费者在线与消费状态",
  memory_search: "检索历史调查结论 memory，避免重复排查",
  memory_add: "将结论写入 memory 知识库",
  plan_mock_restart: "生成模拟重启计划（需人工审批）",
  apply_mock_plan: "执行已批准的模拟计划",
};

export function toolDescription(name: string): string {
  return TOOL_DESCS[name] || "调用调查工具获取数据";
}

function fmtArgVal(v: unknown): string {
  if (typeof v === "string") {
    const s = v.length > 36 ? v.slice(0, 33) + "…" : v;
    return JSON.stringify(s);
  }
  if (typeof v === "number" || typeof v === "boolean") return String(v);
  const s = JSON.stringify(v);
  return s.length > 40 ? s.slice(0, 37) + "…" : s;
}

export function formatToolCall(name: string, args: unknown): string {
  if (!args || typeof args !== "object") return `${name}()`;
  const entries = Object.entries(args as Record<string, unknown>)
    .filter(([, v]) => v !== undefined && v !== null && v !== "");
  if (!entries.length) return `${name}()`;
  const inner = entries
    .slice(0, 4)
    .map(([k, v]) => `${k}=${fmtArgVal(v)}`)
    .join(", ");
  return `${name}(${inner}${entries.length > 4 ? ", …" : ""})`;
}
