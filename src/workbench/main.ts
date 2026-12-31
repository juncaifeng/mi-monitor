import "./styles.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AppConfig, Dashboard } from "../lib/types";
import {
  defaultFilters,
  loadHistory,
  loadMuted,
  saveHistory,
  saveMuted,
  toWbAlert,
  uid as genUid,
  esc,
  clamp,
} from "./model";
import { friendlyAgentError, type AgentOpts } from "./agent-api";
import {
  routedAgentApi as agentApi,
  routedStreamJob as streamJob,
  setLocalAgentMode,
  isLocalAgentMode,
} from "./agent-router";
import { appTemplate } from "./template";
import { openQrExportModal, openQrImportModal } from "../lib/qr-transfer";
import { registerOpsRunbooks, renderOpsView } from "./ops-runbooks";
import { registerToolObservability, renderToolsObsView } from "./tool-observability";
import { initOpenApiApprovalPrompt } from "./openapi-approval";
import type { WbState } from "./state";
import type { ChatMsg, ViewName, WbAlert, WorkbenchIntent, AlertItem } from "./types";
import type { SevGroup } from "./types";
import { renderOverview } from "./views-overview";
import {
  closeDrawer,
  openDrawer,
  renderAlertsView,
  renderDrawerContent,
  renderFilterSheet,
  stepDrawer,
  updateMuteButton,
} from "./views-alerts";
import {
  currentMessages,
  isStreaming,
  renderAgentView,
  renderComposer,
  renderConvOnly,
  renderInspector,
  renderPicker,
  renderSessions,
  renderSkillChips,
} from "./views-agent";
import {
  populateSettings,
  renderSettingsView,
  syncSwitches,
  updateAgentConnUI,
} from "./views-settings";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
    __WB_PUSH_DASH__?: (dash: Dashboard) => void;
  }
}

const isTauri = Boolean(window.__TAURI_INTERNALS__);
const appRoot = document.getElementById("app")!;
appRoot.innerHTML = appTemplate();

const nowSec = () => Math.floor(Date.now() / 1000);
const $ = <T extends HTMLElement = HTMLElement>(id: string): T =>
  document.getElementById(id) as T;

// ── Browser preview mock (used only outside Tauri) ───────────────────────────
function makePreviewDashboard(): Dashboard {
  const t = nowSec();
  const alerts: AlertItem[] = [
    {
      id: "arms:磁盘使用率过高:2026-12-24 13:20:00:P1",
      source: "arms", severity: "P1", status: "active",
      title: "磁盘使用率过高", instance: "ECS-order-db-01",
      ts: t - 4320,
      detail: "分区 /data 使用率当前值: 96.4%，报警阈值: 85%，请检查日志增长",
    },
    {
      id: "arms:MQ队列积压告警:2026-12-24 14:02:00:P1",
      source: "arms", severity: "P1", status: "active",
      title: "MQ队列积压告警", instance: "mq-instance-pro",
      ts: t - 1980,
      detail: "队列 GID_UPDATE_STORE 积压消息数 12480 条，报警阈值 1000 条",
    },
    {
      id: "arms:ECS_CPU使用率:2026-12-24 14:20:00:P1",
      source: "arms", severity: "P1", status: "active",
      title: "ECS CPU 使用率过高", instance: "i-bp1abc123",
      ts: t - 540,
      detail: "CPUUtilization 当前值: 98.6%，阈值: 90%",
    },
    {
      id: "cms:mem:1",
      source: "cms", severity: "P2", status: "active",
      title: "内存使用率告警", instance: "pro-api-03",
      ts: t - 19200,
      detail: "内存使用率当前值 92.1%，阈值 80%",
    },
    {
      id: "cms:rds-cpu:1",
      source: "cms", severity: "P2", status: "active",
      title: "RDS CPU 使用率过高", instance: "rm-uf6sjznis4c942vcr",
      ts: t - 10800,
      detail: "RdsCpuUsageHigh 当前值 95.2%，阈值 80%",
    },
    {
      id: "sls:menu-latency",
      source: "sls", severity: "P2", status: "firing",
      title: "menu-backend-pro 接口延迟告警", instance: "cn-shanghai",
      ts: t - 900, detail: "实例 3 个",
    },
    {
      id: "sls-err:1",
      source: "sls", severity: "info", status: "error",
      title: "规则执行报错: error-log-monitor", instance: null,
      ts: t - 120, detail: "3 次",
    },
    {
      id: "cms:net:ok",
      source: "cms", severity: "P3", status: "resolved",
      title: "出口带宽使用率告警", instance: "pro-api-02",
      ts: t - 7200, detail: "带宽使用率已恢复至正常水平",
    },
  ];
  return {
    last_poll: new Date().toTimeString().slice(0, 8),
    poll_ok: true, error: null,
    arms: { active_p1: 3, active_p2: 0, active_p3plus: 0, total_24h: 128 },
    cms: { active_p1: 0, active_p2: 2, active_p3plus: 0, total_24h: 64 },
    sls: { active_p1: 0, active_p2: 1, active_p3plus: 0, total_24h: 19 },
    alerts,
    totals: { active_p1: 3, active_p2: 3, active_p3plus: 0, active_total: 6, sls_firing: 1, sls_rule_errors: 1, cms_active: 2 },
    mq: {
      backlog: 12480,
      queues: [
        { queue: "GID_UPDATE_STORE", vhost: "/", value: 12480 },
        { queue: "order-sync", vhost: "/prod", value: 860 },
      ],
    },
  };
}

const mockDash = makePreviewDashboard();
const defaultMockCfg: AppConfig = {
  ak: "LTAI5tPreviewDemo1234", sk: "preview-secret-never-shown",
  region: "cn-shanghai", interval_secs: 60, window_hours: 24,
  enable_arms: true, enable_cms: true, enable_sls: true, enable_prom: true,
  prom_region: "cn-shanghai", prom_instance_id: "demo", prom_uid: "demo",
  prom_product: "cloud-product-amqp", prom_query: "sum(rabbitmq_queue_messages_ready)",
  prom_top_query: "", agent_url: "http://127.0.0.1:8787", agent_token: "",
  chat_hotkey: "Ctrl+Alt+M", autostart: false,
  thresholds: [
    { id: "p1-active", name: "P1 活跃告警", metric: "active_p1", op: "gte", value: 1, window_min: 0, cooldown_min: 30, enabled: true, notify: true },
  ],
  window_pos: null,
};

const state: WbState = {
  view: "overview",
  range: "24h",
  dash: null,
  config: null,
  wbAlerts: [],
  filters: defaultFilters(),
  mutedUntil: loadMuted(),
  history: loadHistory(),
  drawerUid: null,
  lastFocusAlertUid: null,
  agent: {
    online: false, checked: false, model: "", provider: "",
    contextTokens: 0, contextLimit: 131072,
    skills: [], summaries: [],
    messagesCache: {}, draftMessages: [],
    activeId: null, attachedUids: [], selectedSkillIds: [],
    picker: null, abortMap: {}, runningLocal: false,
    inspTab: "logs", inspAlertUid: null, obsResult: "", obsLoading: false,
  },
  settingsDraft: {
    enableArms: true, enableCms: true, enableSls: true, enableProm: true,
    autostart: false, agentMode: "external", dirty: false,
  },
  cryptoMode: "export",
  importBytes: null,
};

const extraNotes: string[] = [];
let lastIntentSeq = 0;
let toastTimer: ReturnType<typeof setTimeout> | null = null;

function toast(msg: string): void {
  const el = $("toast");
  el.textContent = msg;
  el.hidden = false;
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.hidden = true; }, 3200);
}

function agentOpts(override?: Partial<AgentOpts>): AgentOpts {
  const cfg = state.config;
  return {
    base: (override?.base || cfg?.agent_url || "http://127.0.0.1:8787").replace(/\/+$/, ""),
    token: override?.token !== undefined ? override.token : (cfg?.agent_token || ""),
  };
}

// ── Dashboard ingestion & history sampling ───────────────────────────────────
function ingestDashboard(dash: Dashboard, allowSample = true): void {
  state.dash = dash;
  const n = nowSec();
  state.wbAlerts = (dash.alerts || []).map((a) => toWbAlert(a, n));

  if (allowSample) {
    const t = dash.totals;
    const sample = {
      ts: n,
      p1: t.active_p1, p2: t.active_p2, p3plus: t.active_p3plus,
      mq: dash.mq.backlog || 0,
    };
    const last = state.history[state.history.length - 1];
    const changed = !last || last.p1 !== sample.p1 || last.p2 !== sample.p2 || last.p3plus !== sample.p3plus;
    if (!last || n - last.ts >= 45 || (changed && n - last.ts >= 10)) {
      state.history.push(sample);
      const cutoff = n - 7 * 86400;
      state.history = state.history.filter((s) => s.ts >= cutoff);
      saveHistory(state.history);
    }
  }
  renderSidebarMeta();
  if (state.view === "overview") renderOverview(state, n);
  else if (state.view === "alerts") renderAlertsView(state, n);
  else if (state.view === "settings") renderSettingsView(state, n);
  if (state.drawerUid) {
    const dlg = $("drawer") as HTMLDialogElement;
    if (dlg.open) renderDrawerContent(state);
  }
}

function renderSidebarMeta(): void {
  const cfg = state.config;
  $("env-region").innerHTML = `<i class="dot"></i>${esc(cfg?.region || "未设置 Region")} · 生产监控`;
  const d = state.dash;
  $("env-status").textContent = d
    ? d.poll_ok
      ? `数据源正常 · 最近轮询 ${d.last_poll || "--"}`
      : `部分数据源异常 · ${d.last_poll || "--"}`
    : "尚未拉取数据";
  const lt = $("live-tag");
  lt.classList.toggle("err", Boolean(d && !d.poll_ok));
  $("live-text").textContent = d?.poll_ok === false ? "轮询存在异常" : "实时监控中";
  $("range-seg").querySelectorAll("button").forEach((b) => {
    b.setAttribute("aria-pressed", String(b.getAttribute("data-range") === state.range));
  });
}

// ── View switching ───────────────────────────────────────────────────────────
const crumbMap: Record<ViewName, string> = {
  overview: "运行大盘", alerts: "告警中心", agent: "Agent 助手", settings: "设置与通知", ops: "快捷运维", tools: "工具观测",
};

function switchView(v: ViewName): void {
  if (!crumbMap[v]) return;
  state.view = v;
  (["overview", "alerts", "agent", "settings", "ops", "tools"] as ViewName[]).forEach((k) => {
    $("view-" + k).hidden = k !== v;
  });
  document.querySelectorAll<HTMLElement>("[data-nav]").forEach((b) => {
    if (b.getAttribute("data-nav") === v) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  });
  document.querySelectorAll<HTMLElement>("[data-mview]").forEach((b) => {
    if (b.getAttribute("data-mview") === v) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  });
  $("crumb-current").textContent = crumbMap[v];

  const n = nowSec();
  if (v === "overview") renderOverview(state, n);
  else if (v === "alerts") renderAlertsView(state, n);
  else if (v === "settings") {
    if (state.config) populateSettings(state);
    renderSettingsView(state, n);
    checkAgent(true);
  } else if (v === "agent") {
    renderAgentView(state);
    scrollConvBottom(true);
    if (!state.agent.checked) checkAgent(true);
  } else if (v === "ops") {
    renderOpsView();
  } else if (v === "tools") {
    renderToolsObsView();
  }
}

// ── Agent connectivity & sessions ────────────────────────────────────────────
let agentCheckSeq = 0;
async function checkAgent(silent = true, override?: Partial<AgentOpts>): Promise<boolean> {
  const seq = ++agentCheckSeq;
  const opts = agentOpts(override);
  if (isLocalAgentMode()) {
    try {
      await agentApi.health(opts);
      if (seq !== agentCheckSeq) return false;
      const s = await agentApi.settings(opts);
      if (seq !== agentCheckSeq) return false;
      state.agent.online = true;
      state.agent.checked = true;
      state.agent.provider = String(s.provider || "local-rust");
      state.agent.model = String(s.model || "local");
      state.agent.contextLimit = Number(s.context_window || state.config?.llm_context_window || 131072);
      agentApi.skills(opts).then((sk) => {
        state.agent.skills = sk;
        if (state.view === "agent") { renderSkillChips(state); renderPicker(state); }
      }).catch(() => {});
      refreshSessionList().catch(() => {});
      updateAgentConnUI(state);
      if (state.view === "agent") renderConvOnly(state);
      if (!silent) toast(s.api_key_set === false ? "内置 Agent 已就绪，但还没填写模型 API Key，请在下方补充后保存" : "本机内置 Rust Agent 已就绪（无需外部服务）");
      return true;
    } catch (e) {
      if (seq !== agentCheckSeq) return false;
      state.agent.online = false;
      state.agent.checked = true;
      updateAgentConnUI(state);
      if (!silent) toast("内置 Agent 初始化失败：" + String(e));
      return false;
    }
  }
  const t0 = performance.now();
  try {
    await agentApi.health(opts);
    if (seq !== agentCheckSeq) return false;
    const latency = Math.round(performance.now() - t0);
    let modelInfo = { provider: "", model: "" };
    try {
      const s = await agentApi.settings(opts);
      if (seq !== agentCheckSeq) return false;
      modelInfo = {
        provider: String(s.provider || ""),
        model: String(s.model || ""),
      };
    } catch (e) {
      if (seq !== agentCheckSeq) return false;
      state.agent.online = false;
      state.agent.checked = true;
      state.agent.obsResult = friendlyAgentError(e);
      updateAgentConnUI(state);
      if (!silent) toast("Agent 在线，但鉴权失败：" + friendlyAgentError(e));
      return false;
    }
    state.agent.online = true;
    state.agent.checked = true;
    state.agent.provider = modelInfo.provider;
    state.agent.model = modelInfo.model;
    agentApi.skills(opts).then((sk) => {
      state.agent.skills = sk;
      if (state.view === "agent") { renderSkillChips(state); renderPicker(state); }
    }).catch(() => {});
    refreshSessionList().catch(() => {});
    updateAgentConnUI(state);
    if (state.view === "agent") renderConvOnly(state);
    if (!silent) toast(`Agent 连接成功（延迟 ${latency}ms）`);
    return true;
  } catch (e) {
    if (seq !== agentCheckSeq) return false;
    state.agent.online = false;
    state.agent.checked = true;
    updateAgentConnUI(state);
    if (state.view === "agent") {
      renderConvOnly(state);
      renderSkillChips(state);
    }
    if (!silent) toast(friendlyAgentError(e));
    return false;
  }
}

async function refreshSessionList(): Promise<void> {
  if (!state.agent.online) return;
  try {
    const list = await agentApi.sessions(agentOpts());
    state.agent.summaries = list;
    if (state.view === "agent") renderSessions(state);
  } catch {
    // ignore transient list failure
  }
}

function mapHistoryMessages(raw: Array<{ role: string; content: string; compacted?: number | boolean; meta?: { alert_ids?: string[]; skills?: string[] }; created_at?: number }>): ChatMsg[] {
  return raw
    .filter((m) => (m.role === "user" || m.role === "assistant") && m.content)
    .map((m) => ({
      key: genUid(),
      role: m.role as "user" | "assistant",
      content: m.content,
      tools: [],
      timeText: m.created_at ? new Date(m.created_at * 1000).toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" }) : "",
      skillsUsed: Array.isArray(m.meta?.skills) ? m.meta!.skills : undefined,
    }));
}

async function selectSession(id: string): Promise<void> {
  state.agent.activeId = id;
  state.agent.picker = null;
  if (!state.agent.messagesCache[id]) {
    try {
      const d = await agentApi.session(agentOpts(), id);
      state.agent.messagesCache[id] = mapHistoryMessages(d.messages || []);
      state.agent.contextTokens = d.tokens || 0;
      state.agent.contextLimit = d.context_limit || state.agent.contextLimit;
    } catch (e) {
      toast("加载会话失败：" + friendlyAgentError(e));
      state.agent.messagesCache[id] = [];
    }
  } else {
    const cached = state.agent.messagesCache[id];
    if (!cached.some((m) => m.streaming)) {
      agentApi.session(agentOpts(), id).then((d) => {
        if (state.agent.activeId === id && !isStreaming(state)) {
          state.agent.contextTokens = d.tokens || state.agent.contextTokens;
          state.agent.contextLimit = d.context_limit || state.agent.contextLimit;
          renderConvOnly(state);
        }
      }).catch(() => {});
    }
  }
  if (state.view !== "agent") switchView("agent");
  renderAgentView(state);
  scrollConvBottom(true);
}

function newDraftSession(keepAttached = false): void {
  state.agent.activeId = null;
  state.agent.draftMessages = [];
  state.agent.contextTokens = 0;
  state.agent.picker = null;
  if (!keepAttached) state.agent.attachedUids = [];
  if (state.view !== "agent") switchView("agent");
  else renderAgentView(state);
  ($("composer-input") as HTMLTextAreaElement).focus();
}

// ── Scroll & rendering helpers ───────────────────────────────────────────────
function scrollConvBottom(force = false): void {
  const el = $("conv-scroll");
  const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 160;
  if (force || nearBottom) el.scrollTop = el.scrollHeight;
}

let streamRenderTimer: ReturnType<typeof setTimeout> | null = null;
function scheduleStreamRender(): void {
  if (streamRenderTimer) return;
  streamRenderTimer = setTimeout(() => {
    streamRenderTimer = null;
    if (state.view === "agent") {
      renderConvOnly(state);
      scrollConvBottom(false);
    }
  }, 90);
}

function timeNowText(): string {
  return new Date().toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
}

// ── Python mi-alert ID resolution for tool compatibility ─────────────────────
async function resolvePythonIds(alerts: WbAlert[]): Promise<string[]> {
  if (!alerts.length || !state.agent.online) return [];
  const opts = agentOpts();
  const tasks = alerts.map(async (wa) => {
    if (wa.raw.source === "arms") {
      return wa.raw.id;
    }
    const rawName = wa.raw.title.replace(/^规则执行报错[:：]\s*/, "").trim();
    try {
      const found = await agentApi.searchAlerts(opts, rawName.slice(0, 24));
      const hit = found.find(
        (f) => f.source === wa.raw.source && (f.title === wa.raw.title || f.title.includes(rawName.slice(0, 10))),
      ) || found.find((f) => f.source === wa.raw.source);
      return hit ? hit.id : null;
    } catch {
      return null;
    }
  });
  const settled = await Promise.race([
    Promise.all(tasks),
    new Promise<Array<string | null>>((r) => setTimeout(() => r(tasks.map(() => null)), 2600)),
  ]);
  const out: string[] = [];
  for (const id of settled) if (id && !out.includes(id)) out.push(id);
  return out.slice(0, 20);
}

function alertContextBlock(alerts: WbAlert[], extra: string[]): string {
  if (!alerts.length && !extra.length) return "";
  const lines = alerts.map((wa) => {
    const a = wa.raw;
    return `- [${wa.sevText}] ${a.title}（来源 ${wa.sourceUpper}，状态 ${wa.statusLabel}，实例/区域 ${a.instance || "—"}，触发时间 ${wa.tsText}，原始信息：${(a.detail || "无").slice(0, 200)}）\n  标识：${a.id}`;
  });
  if (extra.length) lines.push(...extra.map((t) => `- ${t}`));
  return "【关联告警上下文】\n" + lines.join("\n");
}

// ── Sending & streaming chat ─────────────────────────────────────────────────
async function sendMessage(
  rawText: string,
  opts: { forceNew?: boolean; attachedUids?: string[]; skillIds?: string[] } = {},
): Promise<void> {
  const text = rawText.trim();
  if (!text) return;

  if (opts.forceNew) newDraftSession(true);
  const targetSid = opts.forceNew ? null : state.agent.activeId;
  const msgs = targetSid ? (state.agent.messagesCache[targetSid] || (state.agent.messagesCache[targetSid] = [])) : state.agent.draftMessages;
  if (msgs.some((m) => m.streaming)) {
    toast("当前会话正在生成中，请先点击「停止生成」或稍后再发");
    return;
  }

  if (!state.agent.online) {
    toast("Agent 未连接，正在尝试重新检测…");
    const ok = await checkAgent(false);
    if (!ok) return;
  }

  const attachedUids = opts.attachedUids !== undefined
    ? opts.attachedUids
    : [...state.agent.attachedUids];
  const attachedAlerts = attachedUids
    .map((u) => state.wbAlerts.find((x) => x.uid === u))
    .filter((x): x is WbAlert => Boolean(x));
  const skillIds = opts.skillIds !== undefined ? opts.skillIds : [...state.agent.selectedSkillIds];
  const noteSnapshot = [...extraNotes];
  extraNotes.length = 0;

  const pythonIds = await resolvePythonIds(attachedAlerts);

  const timeText = timeNowText();
  const userMsg: ChatMsg = {
    key: genUid(),
    role: "user",
    content: text,
    tools: [],
    timeText,
    alertRefs: [...attachedAlerts.map((a) => a.raw.title), ...noteSnapshot.map((n) => n.slice(0, 30))],
    skillsUsed: skillIds.map((id) => state.agent.skills.find((s) => s.id === id)?.name || id),
  };
  const aiMsg: ChatMsg = {
    key: genUid(),
    role: "assistant",
    content: "",
    thinking: "",
    tools: [],
    streaming: true,
    timeText,
    stepsOpen: true,
  };
  msgs.push(userMsg, aiMsg);

  const ta = $("composer-input") as HTMLTextAreaElement;
  ta.value = "";
  autoGrowTextarea();
  if (!opts.attachedUids) state.agent.attachedUids = [];
  state.agent.selectedSkillIds = [];

  let ownerSid: string | null = targetSid;
  const locateMsg = (): ChatMsg | undefined => {
    const arr = ownerSid ? (state.agent.messagesCache[ownerSid] || []) : state.agent.draftMessages;
    return arr.find((m) => m.key === aiMsg.key);
  };

  if (state.view !== "agent") switchView("agent");
  renderAgentView(state);
  scrollConvBottom(true);

  const ctxBlock = alertContextBlock(attachedAlerts, noteSnapshot);
  const fullMessage = ctxBlock ? ctxBlock + "\n\n【用户问题】\n" + text : text;

  let jobId = "";
  try {
    const res = await agentApi.chat(agentOpts(), {
      session_id: targetSid || undefined,
      message: fullMessage,
      alert_ids: pythonIds,
      skills: skillIds,
    });
    jobId = res.job_id;
    if (!targetSid) {
      state.agent.messagesCache[res.session_id] = state.agent.draftMessages;
      state.agent.draftMessages = [];
      if (state.agent.activeId === null) state.agent.activeId = res.session_id;
      const cleanTitle = (attachedAlerts.length
        ? `分析：${attachedAlerts[0].raw.title}`
        : text.replace(/\s+/g, " ")).slice(0, 26) || "新对话";
      const nowFloat = Date.now() / 1000;
      state.agent.summaries = [
        { id: res.session_id, title: cleanTitle, created_at: nowFloat, updated_at: nowFloat },
        ...state.agent.summaries.filter((s) => s.id !== res.session_id),
      ];
      if (state.view === "agent") renderSessions(state);
      agentApi.renameSession(agentOpts(), res.session_id, cleanTitle)
        .then(() => refreshSessionList())
        .catch(() => { /* keep optimistic title */ });
    } else {
      refreshSessionList();
    }
    ownerSid = res.session_id;
  } catch (e) {
    aiMsg.streaming = false;
    aiMsg.error = friendlyAgentError(e);
    renderAgentView(state);
    return;
  }

  const controller = new AbortController();
  state.agent.abortMap[ownerSid || targetSid || "draft"] = controller;

  try {
    await streamJob(agentOpts(), jobId, (ev) => {
      const m = locateMsg();
      if (!m) return;
      if (ev.type === "status") {
        if (ev.model) state.agent.model = String(ev.model);
        if (ev.provider) state.agent.provider = String(ev.provider);
        scheduleStreamRender();
      } else if (ev.type === "context") {
        if (typeof ev.tokens === "number") state.agent.contextTokens = ev.tokens;
        if (typeof ev.limit === "number") state.agent.contextLimit = ev.limit;
        scheduleStreamRender();
      } else if (ev.type === "compaction") {
        if (ev.status === "start") toast("正在压缩较早的对话上下文…");
        else if (ev.status === "done") {
          if (typeof ev.after_tokens === "number") state.agent.contextTokens = ev.after_tokens;
          toast("上下文压缩完成");
        }
      } else if (ev.type === "thinking") {
        m.thinking = (m.thinking || "") + String(ev.delta || "");
        scheduleStreamRender();
      } else if (ev.type === "tool_call") {
        m.tools.push({
          id: String(ev.id || genUid()),
          name: String(ev.name || "tool"),
          args: ev.args,
          status: "pending",
          startedAt: Date.now(),
        });
        renderConvOnly(state);
        scrollConvBottom(false);
        renderInspector(state);
      } else if (ev.type === "tool_result") {
        let target = [...m.tools].reverse().find((t) => t.id === String(ev.id));
        if (!target) target = [...m.tools].reverse().find((t) => t.name === ev.name && (t.status === "pending" || t.status === "running"));
        if (target) {
          target.status = ev.status === "success" ? "success" : "error";
          target.duration_ms = typeof ev.duration_ms === "number" ? ev.duration_ms : Math.round(Date.now() - target.startedAt);
          target.error = ev.error || null;
        }
        renderConvOnly(state);
        scrollConvBottom(false);
        renderInspector(state);
      } else if (ev.type === "text") {
        m.content += String(ev.delta || "");
        scheduleStreamRender();
      } else if (ev.type === "report") {
        if (ev.markdown) m.content = String(ev.markdown);
        scheduleStreamRender();
      } else if (ev.type === "saved") {
        m.savedFile = String(ev.file || "");
      } else if (ev.type === "warn") {
        toast(String(ev.message || "提示"));
      } else if (ev.type === "error") {
        m.error = String(ev.message || "分析失败");
      } else if (ev.type === "end") {
        m.streaming = false;
      }
    }, controller.signal);

    const m = locateMsg();
    if (m) m.streaming = false;
  } catch (err) {
    const m = locateMsg();
    if (m) {
      m.streaming = false;
      if (controller.signal.aborted || (err instanceof DOMException && err.name === "AbortError")) {
        m.stopped = true;
        m.tools.forEach((t) => { if (t.status === "pending" || t.status === "running") t.status = "cancelled"; });
      } else {
        m.error = friendlyAgentError(err);
        m.tools.forEach((t) => { if (t.status === "pending" || t.status === "running") t.status = "cancelled"; });
      }
    }
  } finally {
    delete state.agent.abortMap[ownerSid || ""];
    const m = locateMsg();
    if (m) m.streaming = false;
    if (ownerSid && state.agent.activeId === ownerSid) {
      agentApi.session(agentOpts(), ownerSid).then((d) => {
        if (state.agent.activeId === ownerSid && !isStreaming(state)) {
          state.agent.contextTokens = d.tokens || state.agent.contextTokens;
          state.agent.contextLimit = d.context_limit || state.agent.contextLimit;
          renderConvOnly(state);
        }
      }).catch(() => {});
    }
    refreshSessionList();
    if (state.view === "agent") {
      renderAgentView(state);
      scrollConvBottom(false);
    }
  }
}

function stopCurrentGeneration(): void {
  const key = state.agent.activeId || "draft";
  const ctrl = state.agent.abortMap[key];
  if (ctrl) ctrl.abort();
  const msgs = currentMessages(state);
  let changed = false;
  msgs.forEach((m) => {
    if (m.streaming) {
      m.streaming = false;
      m.stopped = true;
      m.tools.forEach((t) => { if (t.status === "pending" || t.status === "running") t.status = "cancelled"; });
      changed = true;
    }
  });
  if (changed) {
    renderAgentView(state);
    toast("已停止接收本次生成（已发出的查询在后台自行收尾）");
  }
}

function analyzeAlertByUid(alertUid: string): void {
  const wa = state.wbAlerts.find((x) => x.uid === alertUid);
  if (!wa) return;
  closeDrawer(state);
  state.agent.attachedUids = [wa.uid];
  state.agent.inspAlertUid = wa.uid;
  const text = "请帮我深度分析这条告警的根因和处置建议，交叉核对告警详情、规则、历史触发与关联指标/日志后再下结论。";
  switchView("agent");
  sendMessage(text, { forceNew: true, attachedUids: [wa.uid], skillIds: [] });
}

// ── Observability quick query ────────────────────────────────────────────────
async function runObservability(): Promise<void> {
  if (!state.agent.online) {
    toast("Agent 服务未连接，请先启动 agent-service");
    return;
  }
  const selEl = $("insp-alert-select") as HTMLSelectElement | null;
  const targetUid = selEl ? selEl.value : (state.agent.inspAlertUid || state.agent.attachedUids[0] || "");
  state.agent.inspAlertUid = targetUid;
  const wa = state.wbAlerts.find((x) => x.uid === targetUid);
  if (!wa) { toast("请先选择一条告警"); return; }

  const kind = state.agent.inspTab;
  const params: Record<string, string | number> = {};
  document.querySelectorAll<HTMLInputElement>(".obs-param").forEach((inp) => {
    const k = inp.getAttribute("data-obs-param");
    if (k && inp.value.trim()) params[k] = inp.value.trim();
  });

  state.agent.obsLoading = true;
  state.agent.obsResult = "";
  renderInspector(state);
  try {
    let alertId = "";
    try {
      const ids = await resolvePythonIds([wa]);
      alertId = ids[0] || "";
    } catch { alertId = ""; }
    params.alert_id = alertId;
    const res = await agentApi.observability(agentOpts(), kind, params);
    const text = JSON.stringify(res, null, 2);
    state.agent.obsResult = text.length > 6000 ? text.slice(0, 6000) + "\n…（结果已截断展示）" : text;
  } catch (e) {
    state.agent.obsResult = "查询失败：" + friendlyAgentError(e) + "\n\n提示：若该告警无法自动定位指标或日志库，可在上方补充 PromQL / 日志查询语句 / 应用服务名后再试。";
  } finally {
    state.agent.obsLoading = false;
    renderInspector(state);
  }
}

// ── Mute helpers ─────────────────────────────────────────────────────────────
function toggleMute(uidVal: string): void {
  const n = nowSec();
  if ((state.mutedUntil[uidVal] || 0) > n) {
    delete state.mutedUntil[uidVal];
    toast("已取消静音");
  } else {
    state.mutedUntil[uidVal] = n + 3600;
    toast("已在工作台内静音 1 小时（列表沉底置灰，不影响系统通知）");
  }
  saveMuted(state.mutedUntil);
  renderAlertsView(state, n);
  updateMuteButton(state, n);
}

// ── Settings actions ─────────────────────────────────────────────────────────
async function saveSettingsFromForm(onlyAgent = false): Promise<boolean> {
  const cfg = state.config;
  if (!cfg) return false;
  const next: AppConfig = JSON.parse(JSON.stringify(cfg));
  const akInput = ($("set-ak") as HTMLInputElement).value.trim();
  const skInput = ($("set-sk") as HTMLInputElement).value.trim();
  if (akInput) next.ak = akInput;
  if (skInput) next.sk = skInput;
  next.region = ($("set-region") as HTMLSelectElement).value || cfg.region;
  next.interval_secs = clamp(parseInt(($("poll-sec") as HTMLInputElement).value || "60", 10) || 60, 15, 3600);
  next.chat_hotkey = ($("chat-hotkey") as HTMLInputElement).value.trim() || "Ctrl+Alt+M";
  next.enable_arms = state.settingsDraft.enableArms;
  next.enable_cms = state.settingsDraft.enableCms;
  next.enable_sls = state.settingsDraft.enableSls;
  next.enable_prom = state.settingsDraft.enableProm;
  next.autostart = state.settingsDraft.autostart;
  next.agent_url = ($("agent-addr") as HTMLInputElement).value.trim() || "http://127.0.0.1:8787";
  const tokInput = ($("agent-tok") as HTMLInputElement).value.trim();
  if (tokInput) next.agent_token = tokInput;

  const prevMode = cfg.agent_mode === "local" ? "local" : "external";
  next.agent_mode = state.settingsDraft.agentMode;
  next.llm_base_url = ($("llm-base-url") as HTMLInputElement).value.trim() || "https://opencode.ai/inference/go/openai/v1";
  next.llm_model = ($("llm-model") as HTMLInputElement).value.trim() || "deepseek-v4.1-flash";
  next.llm_context_window = clamp(parseInt(($("llm-context-window") as HTMLInputElement).value || "131072", 10) || 131072, 8192, 2000000);
  const llmKeyVal = ($("llm-api-key") as HTMLInputElement).value.trim();
  if (llmKeyVal) next.llm_api_key = llmKeyVal;

  try {
    if (isTauri) {
      await invoke("save_config", { config: next });
    }
    state.config = next;
    state.settingsDraft.dirty = false;
    setLocalAgentMode(next.agent_mode === "local");
    if (prevMode !== next.agent_mode) {
      state.agent.activeId = null;
      state.agent.messagesCache = {};
      state.agent.draftMessages = [];
      state.agent.summaries = [];
      state.agent.contextTokens = 0;
    }
    populateSettings(state);
    if (!onlyAgent) toast(next.agent_mode === "local" ? "设置已保存（当前使用本机内置 Rust Agent）" : "设置已保存，下一轮轮询生效");
    renderSidebarMeta();
    checkAgent(true).catch(() => {});
    return true;
  } catch (e) {
    toast("保存设置失败：" + String(e));
    return false;
  }
}

async function testCloudConnection(): Promise<void> {
  const box = $("conn-test-result");
  box.textContent = "正在测试各数据源连接…";
  if (!isTauri) {
    box.textContent = "预览模式：桌面环境下将调用 Rust test_connection 实测 ARMS / CMS / SLS / Prometheus。";
    return;
  }
  try {
    const msg = await invoke<string>("test_connection");
    box.textContent = msg;
  } catch (e) {
    box.textContent = "测试失败：" + String(e);
  }
}

async function testAgentAndSave(): Promise<void> {
  const btn = $("test-agent-btn") as HTMLButtonElement;
  btn.disabled = true;
  try {
    const url = ($("agent-addr") as HTMLInputElement).value.trim() || "http://127.0.0.1:8787";
    const tok = ($("agent-tok") as HTMLInputElement).value.trim();
    const ok = await checkAgent(false, { base: url, token: tok ? tok : undefined });
    if (ok) {
      await saveSettingsFromForm(true);
    }
  } finally {
    btn.disabled = false;
  }
}

let cryptoPendingBytes: number[] | null = null;
function openCryptoDialog(mode: "export" | "import", bytes?: number[]): void {
  state.cryptoMode = mode;
  cryptoPendingBytes = bytes || null;
  $("crypto-title").textContent = mode === "export" ? "导出加密配置" : "导入加密配置";
  $("crypto-desc").textContent = mode === "export"
    ? "设置一个加密口令（至少 12 位）。文件将写入下载目录的 mi-monitor-config.mienc。"
    : "请输入该配置文件导出时使用的口令（至少 12 位）。";
  ($("crypto-pass") as HTMLInputElement).value = "";
  $("crypto-err").textContent = "";
  const dlg = $("crypto-dialog") as HTMLDialogElement;
  if (!dlg.open) dlg.showModal();
  setTimeout(() => ($("crypto-pass") as HTMLInputElement).focus(), 30);
}

async function confirmCryptoDialog(): Promise<void> {
  const pass = ($("crypto-pass") as HTMLInputElement).value;
  if (pass.length < 12) {
    $("crypto-err").textContent = "口令长度不足 12 位，请重新输入。";
    return;
  }
  const btn = $("crypto-ok") as HTMLButtonElement;
  btn.disabled = true;
  try {
    if (!isTauri) {
      $("crypto-err").textContent = "预览模式下不执行真实加密文件读写。";
      return;
    }
    if (state.cryptoMode === "export") {
      const path = await invoke<string>("export_config_encrypted", { passphrase: pass });
      toast("已导出加密配置：" + path);
      ($("crypto-dialog") as HTMLDialogElement).close();
    } else {
      const bytes = cryptoPendingBytes || state.importBytes || [];
      await invoke("import_config_encrypted", { bytes, passphrase: pass });
      state.config = await invoke<AppConfig>("get_config");
      setLocalAgentMode(state.config.agent_mode === "local");
      populateSettings(state);
      renderSettingsView(state, nowSec());
      toast("配置已导入，下一轮轮询生效");
      ($("crypto-dialog") as HTMLDialogElement).close();
    }
    cryptoPendingBytes = null;
  } catch (e) {
    $("crypto-err").textContent = "操作失败：" + String(e);
  } finally {
    btn.disabled = false;
  }
}

// ── Intent handling from other windows / tray ────────────────────────────────
function applyIntent(intent: WorkbenchIntent | null | undefined): void {
  if (!intent) return;
  if (intent.seq && intent.seq <= lastIntentSeq) return;
  if (intent.seq) lastIntentSeq = intent.seq;

  const v = (intent.view || "") as ViewName;
  if (intent.alert) {
    const key = intent.alert;
    const found = state.wbAlerts.find((x) => x.uid === key || x.raw.id === key || x.raw.title === key);
    if (found) {
      if (intent.prompt) {
        switchView("agent");
        sendMessage(intent.prompt, { forceNew: true, attachedUids: [found.uid] });
        return;
      }
      if (v === "agent") {
        switchView("agent");
        state.agent.attachedUids = [found.uid];
        state.agent.inspAlertUid = found.uid;
        renderAgentView(state);
        return;
      }
      switchView("alerts");
      openDrawer(state, found.uid);
      return;
    }
    if (intent.prompt) {
      switchView("agent");
      sendMessage(intent.prompt, { forceNew: true });
      return;
    }
  }
  if (v === "agent" && (intent.skill || intent.prompt)) {
    switchView("agent");
    if (intent.skill) state.agent.selectedSkillIds = [intent.skill];
    if (intent.prompt) {
      sendMessage(intent.prompt, { forceNew: true });
      return;
    }
    renderAgentView(state);
    return;
  }
  if (v && crumbMap[v]) switchView(v);
}

// ── Picker helpers ───────────────────────────────────────────────────────────
let pickerSearchTimer: ReturnType<typeof setTimeout> | null = null;
function triggerPickerRemoteSearch(q: string): void {
  if (pickerSearchTimer) clearTimeout(pickerSearchTimer);
  pickerSearchTimer = setTimeout(async () => {
    if (!state.agent.picker || state.agent.picker.kind !== "alert") return;
    if (!state.agent.online || !q.trim()) {
      if (state.agent.picker) state.agent.picker.remoteAlerts = null;
      renderPicker(state);
      return;
    }
    try {
      const list = await agentApi.searchAlerts(agentOpts(), q.trim());
      if (state.agent.picker && state.agent.picker.query === q) {
        state.agent.picker.remoteAlerts = list;
        renderPicker(state);
      }
    } catch {
      // keep local list
    }
  }, 300);
}

function attachLocalAlert(uidVal: string): void {
  if (!state.agent.attachedUids.includes(uidVal)) {
    state.agent.attachedUids.push(uidVal);
  }
}

function autoGrowTextarea(): void {
  const ta = $("composer-input") as HTMLTextAreaElement;
  ta.style.height = "auto";
  ta.style.height = Math.min(140, Math.max(42, ta.scrollHeight)) + "px";
}

function stripTriggerToken(): void {
  const ta = $("composer-input") as HTMLTextAreaElement;
  ta.value = ta.value.replace(/@[^\s@]*$/, "").replace(/\/[^\s/]*$/, "");
  autoGrowTextarea();
}

// ── Global event delegation ──────────────────────────────────────────────────
function clearAllFilters(): void {
  state.filters = defaultFilters();
  renderAlertsView(state, nowSec());
}

function bindEvents(): void {
  registerOpsRunbooks({ isTauri, switchToOps: () => switchView("ops"), toast });
  registerToolObservability({ isTauri, switchToOps: () => switchView("ops"), toast });
  initOpenApiApprovalPrompt({ isTauri, toast });
  document.addEventListener("click", (ev) => {
    const target = ev.target as HTMLElement;
    if (!target) return;

    const navBtn = target.closest<HTMLElement>("[data-nav]");
    if (navBtn) { switchView(navBtn.dataset.nav as ViewName); return; }
    const mNavBtn = target.closest<HTMLElement>("[data-mview]");
    if (mNavBtn) { switchView(mNavBtn.dataset.mview as ViewName); return; }
    const gotoBtn = target.closest<HTMLElement>("[data-goto]");
    if (gotoBtn) { switchView(gotoBtn.dataset.goto as ViewName); return; }

    const rangeBtn = target.closest<HTMLElement>("[data-range]");
    if (rangeBtn) {
      state.range = rangeBtn.dataset.range as WbState["range"];
      renderSidebarMeta();
      renderOverview(state, nowSec());
      return;
    }

    const closeDlgBtn = target.closest<HTMLElement>("[data-close-dialog]");
    if (closeDlgBtn) {
      const id = closeDlgBtn.getAttribute("data-close-dialog")!;
      const d = $(id) as HTMLDialogElement;
      if (d && d.open) d.close();
      return;
    }

    const idEl = target.closest<HTMLElement>("button, [data-action], [data-cat-jump], [data-alert-uid], [data-related-uid], [data-sess], [data-quick-prompt], [data-pick-uid], [data-pick-remote-alert], [data-pick-skill], [data-detach-uid], [data-detach-skill], [data-toggle-skill], [data-msg-act], [data-retry-tool], [data-attach-uid], [data-insp-open-alert], [data-obs-tab], [data-esw], [data-unmute-uid], [data-remove-af], [data-fs-sev]");
    if (!idEl) return;
    const id = idEl.id;
    const ds = idEl.dataset;

    if (id === "refresh-btn") {
      if (isTauri) {
        idEl.classList.add("spinning");
        setTimeout(() => idEl.classList.remove("spinning"), 1200);
        invoke("refresh_dashboard").catch((e) => toast("刷新失败：" + e));
        toast("已触发立即轮询");
      } else {
        mockDash.last_poll = new Date().toTimeString().slice(0, 8);
        ingestDashboard(mockDash);
        toast("预览数据已刷新");
      }
      return;
    }
    if (ds.action === "open-float-panel") {
      if (isTauri) invoke("show_panel").catch((e) => toast(String(e)));
      else toast("预览模式下桌面悬浮窗由原悬浮面板展示");
      return;
    }
    if (id === "caliber-btn-ov" || id === "caliber-btn-al") {
      const d = $("caliber-dialog") as HTMLDialogElement;
      if (!d.open) d.showModal();
      return;
    }

    if (ds.catJump) {
      state.filters = defaultFilters();
      state.filters.cat = ds.catJump as WbState["filters"]["cat"];
      switchView("alerts");
      return;
    }

    if (ds.catFilter) {
      state.filters.cat = ds.catFilter as WbState["filters"]["cat"];
      renderAlertsView(state, nowSec());
      return;
    }
    if (ds.sevFilter) {
      const k = ds.sevFilter as SevGroup;
      if (state.filters.sevs.has(k)) state.filters.sevs.delete(k);
      else state.filters.sevs.add(k);
      renderAlertsView(state, nowSec());
      return;
    }
    if (ds.sourceFilter) {
      state.filters.source = ds.sourceFilter as WbState["filters"]["source"];
      renderAlertsView(state, nowSec());
      return;
    }
    if (id === "filter-clear" || id === "empty-clear" || ds.action === "clear-filters") {
      clearAllFilters();
      return;
    }
    if (id === "open-filter-sheet-btn") {
      renderFilterSheet(state);
      const d = $("filter-sheet") as HTMLDialogElement;
      if (!d.open) d.showModal();
      return;
    }
    if (id === "fs-reset-btn") {
      clearAllFilters();
      renderFilterSheet(state);
      return;
    }
    if (id === "fs-done-btn") {
      ($("filter-sheet") as HTMLDialogElement).close();
      return;
    }
    if (ds.fsCat) { state.filters.cat = ds.fsCat as WbState["filters"]["cat"]; renderAlertsView(state, nowSec()); return; }
    if (ds.fsSev) {
      const k = ds.fsSev as SevGroup;
      if (state.filters.sevs.has(k)) state.filters.sevs.delete(k);
      else state.filters.sevs.add(k);
      renderAlertsView(state, nowSec());
      return;
    }
    if (ds.fsSource) { state.filters.source = ds.fsSource as WbState["filters"]["source"]; renderAlertsView(state, nowSec()); return; }
    if (ds.fsStatus) { state.filters.status = ds.fsStatus as WbState["filters"]["status"]; renderAlertsView(state, nowSec()); return; }
    if (ds.removeAf) {
      const kind = ds.removeAf;
      if (kind === "cat") state.filters.cat = "all";
      else if (kind === "sev") state.filters.sevs.delete((ds.val || "") as SevGroup);
      else if (kind === "source") state.filters.source = "all";
      else if (kind === "status") state.filters.status = "all";
      else if (kind === "q") state.filters.q = "";
      renderAlertsView(state, nowSec());
      return;
    }

    if (ds.alertUid) {
      openDrawer(state, ds.alertUid, idEl);
      return;
    }
    if (ds.relatedUid) {
      state.drawerUid = ds.relatedUid;
      renderDrawerContent(state);
      return;
    }
    if (id === "drawer-close") { closeDrawer(state); return; }
    if (id === "drawer-prev") { stepDrawer(state, -1, nowSec()); return; }
    if (id === "drawer-next") { stepDrawer(state, 1, nowSec()); return; }
    if (id === "drawer-mute") { if (state.drawerUid) toggleMute(state.drawerUid); return; }
    if (id === "drawer-analyze") { if (state.drawerUid) analyzeAlertByUid(state.drawerUid); return; }
    if (id === "drawer-copy") {
      if (state.drawerUid) {
        navigator.clipboard?.writeText(state.drawerUid).then(() => toast("已复制告警 ID"), () => toast("复制失败"));
      }
      return;
    }

    if (ds.sess) { selectSession(ds.sess); return; }
    if (id === "new-session" || ds.action === "new-chat") { newDraftSession(false); return; }
    if (ds.toggleSkill) {
      const sid = ds.toggleSkill;
      if (state.agent.selectedSkillIds.includes(sid)) {
        state.agent.selectedSkillIds = state.agent.selectedSkillIds.filter((x) => x !== sid);
      } else {
        state.agent.selectedSkillIds.push(sid);
      }
      renderSkillChips(state);
      renderComposer(state);
      return;
    }
    if (id === "conv-compact") {
      const sid = state.agent.activeId;
      if (!sid) return;
      const b = idEl as HTMLButtonElement;
      b.disabled = true;
      agentApi.compactSession(agentOpts(), sid)
        .then((r) => {
          toast(`已压缩上下文：${r.before_tokens} → ${r.after_tokens} tokens`);
          state.agent.contextTokens = r.after_tokens;
          return agentApi.session(agentOpts(), sid);
        })
        .then((d) => {
          state.agent.messagesCache[sid] = mapHistoryMessages(d.messages || []);
          renderAgentView(state);
        })
        .catch((e) => toast("压缩失败：" + friendlyAgentError(e)))
        .finally(() => { b.disabled = false; });
      return;
    }
    if (id === "conv-clear") {
      const sid = state.agent.activeId;
      if (!sid) {
        state.agent.draftMessages = [];
        renderAgentView(state);
        return;
      }
      if (!window.confirm("确定删除当前对话会话吗？该操作会删除服务端保存的历史消息。")) return;
      agentApi.deleteSession(agentOpts(), sid)
        .then(() => {
          delete state.agent.messagesCache[sid];
          toast("会话已删除");
          return refreshSessionList();
        })
        .then(() => {
          state.agent.activeId = null;
          renderAgentView(state);
        })
        .catch((e) => toast("删除失败：" + friendlyAgentError(e)));
      return;
    }

    if (id === "btn-at") {
      state.agent.picker = state.agent.picker?.kind === "alert" ? null : { kind: "alert", query: "", remoteAlerts: null };
      renderPicker(state);
      const inp = document.getElementById("picker-search-input") as HTMLInputElement | null;
      inp?.focus();
      return;
    }
    if (id === "btn-skills") {
      state.agent.picker = state.agent.picker?.kind === "skill" ? null : { kind: "skill", query: "", remoteAlerts: null };
      renderPicker(state);
      return;
    }
    if (ds.action === "close-picker") {
      state.agent.picker = null;
      renderPicker(state);
      return;
    }
    if (ds.pickSkill) {
      const sk = ds.pickSkill;
      if (!state.agent.selectedSkillIds.includes(sk)) state.agent.selectedSkillIds.push(sk);
      state.agent.picker = null;
      renderAgentView(state);
      ($("composer-input") as HTMLTextAreaElement).focus();
      return;
    }
    if (ds.pickUid) {
      attachLocalAlert(ds.pickUid);
      stripTriggerToken();
      state.agent.picker = null;
      renderAgentView(state);
      ($("composer-input") as HTMLTextAreaElement).focus();
      return;
    }
    if (ds.pickRemoteAlert) {
      const title = ds.pickRemoteAlert;
      if (ds.pickUid) attachLocalAlert(ds.pickUid);
      else extraNotes.push(`远端检索告警：${title}（来源 ${ds.pickRemoteSrc || "unknown"}，请用 search_alerts 按名称查询）`);
      stripTriggerToken();
      state.agent.picker = null;
      renderAgentView(state);
      ($("composer-input") as HTMLTextAreaElement).focus();
      return;
    }
    if (ds.detachUid) {
      state.agent.attachedUids = state.agent.attachedUids.filter((x) => x !== ds.detachUid);
      renderComposer(state);
      renderInspector(state);
      return;
    }
    if (ds.detachSkill) {
      state.agent.selectedSkillIds = state.agent.selectedSkillIds.filter((x) => x !== ds.detachSkill);
      renderSkillChips(state);
      renderComposer(state);
      return;
    }

    if (ds.quickPrompt) {
      sendMessage(ds.quickPrompt);
      return;
    }
    if (id === "composer-send") {
      sendMessage(($("composer-input") as HTMLTextAreaElement).value);
      return;
    }
    if (id === "stop-gen-btn") {
      stopCurrentGeneration();
      return;
    }

    if (ds.msgAct) {
      const m = currentMessages(state).find((x) => x.key === ds.mid);
      if (!m) return;
      if (ds.msgAct === "copy") {
        navigator.clipboard?.writeText(m.content).then(() => toast("结论已复制"), () => toast("复制失败"));
      } else if (ds.msgAct === "issue") {
        const sk = state.agent.skills.some((s) => s.id === "alert-issue") ? ["alert-issue"] : [];
        sendMessage("请基于以上调查结论生成一份标准 Issue 总结文档（标题、影响范围、时间线、证据、根因、改进建议、验收标准）。", { skillIds: sk });
      } else if (ds.msgAct === "memory") {
        const sk = state.agent.skills.some((s) => s.id === "alert-postmortem") ? ["alert-postmortem"] : [];
        sendMessage("请将以上调查结论按复盘规范整理并调用 memory_add 工具写入 memory（包含告警 ID、根因与证据；若服务端未开启写权限请明确告知我）。", { skillIds: sk });
      }
      return;
    }
    if (ds.retryTool) {
      sendMessage(`刚才调查中工具 ${ds.retryTool} 执行失败（${ds.retryErr || "超时或错误"}）。请重新调用该工具获取数据（可适当缩短时间窗口），并结合已有信息给出完整结论。`);
      return;
    }
    if (ds.attachUid) {
      attachLocalAlert(ds.attachUid);
      renderComposer(state);
      renderInspector(state);
      toast("已加入 Agent 对话上下文");
      return;
    }
    if (ds.inspOpenAlert) {
      openDrawer(state, ds.inspOpenAlert, idEl);
      return;
    }
    if (ds.obsTab) {
      state.agent.inspTab = ds.obsTab as WbState["agent"]["inspTab"];
      state.agent.obsResult = "";
      renderInspector(state);
      return;
    }
    if (ds.action === "run-obs") { runObservability(); return; }

    if (ds.amode) {
      state.settingsDraft.agentMode = ds.amode === "local" ? "local" : "external";
      state.settingsDraft.dirty = true;
      syncSwitches(state);
      return;
    }
    if (id === "test-local-agent-btn") {
      const btn = idEl as HTMLButtonElement;
      btn.disabled = true;
      saveSettingsFromForm(true)
        .then((ok) => ok ? checkAgent(false) : false)
        .finally(() => { btn.disabled = false; });
      return;
    }
    if (ds.esw) {
      if (ds.esw === "arms") state.settingsDraft.enableArms = !state.settingsDraft.enableArms;
      if (ds.esw === "cms") state.settingsDraft.enableCms = !state.settingsDraft.enableCms;
      if (ds.esw === "sls") state.settingsDraft.enableSls = !state.settingsDraft.enableSls;
      if (ds.esw === "prom") state.settingsDraft.enableProm = !state.settingsDraft.enableProm;
      state.settingsDraft.dirty = true;
      syncSwitches(state);
      return;
    }
    if (id === "cfg-autostart") {
      state.settingsDraft.autostart = !state.settingsDraft.autostart;
      state.settingsDraft.dirty = true;
      syncSwitches(state);
      return;
    }
    if (id === "cfg-save") { saveSettingsFromForm(false); return; }
    if (id === "test-all-conn") { testCloudConnection(); return; }
    if (id === "test-toast-btn") {
      if (isTauri) invoke("test_notification").then(() => toast("测试通知已发送")).catch((e) => toast("通知发送失败：" + e));
      else toast("预览模式：桌面端将通过系统插件弹出 Toast 通知");
      return;
    }
    if (id === "test-agent-btn" || id === "retry-agent-btn") { testAgentAndSave(); return; }
    if (id === "open-classic-chat" || id === "open-classic-chat-2") {
      if (isTauri) invoke("open_chat").catch((e) => toast(String(e)));
      return;
    }
    if (id === "cfg-export" || id === "cfg-export-2") { openCryptoDialog("export"); return; }
    if (id === "cfg-import") { ($("cfg-file-input") as HTMLInputElement).click(); return; }
    if (id === "cfg-qr-export" || id === "cfg-qr-export-top") { openQrExportModal(); return; }
    if (id === "cfg-qr-import") { openQrImportModal({ onImported: onQrConfigImported }); return; }
    if (id === "crypto-ok") { confirmCryptoDialog(); return; }
    if (ds.unmuteUid) {
      delete state.mutedUntil[ds.unmuteUid];
      saveMuted(state.mutedUntil);
      renderSettingsView(state, nowSec());
      if (state.view === "alerts") renderAlertsView(state, nowSec());
      return;
    }
  });

  document.addEventListener("input", (ev) => {
    const el = ev.target as HTMLElement;
    if (el.id === "alert-search") {
      state.filters.q = (el as HTMLInputElement).value;
      renderAlertsView(state, nowSec());
      return;
    }
    if (el.id === "picker-search-input") {
      const q = (el as HTMLInputElement).value;
      if (state.agent.picker) {
        state.agent.picker.query = q;
        triggerPickerRemoteSearch(q);
        renderPicker(state);
      }
      return;
    }
    if (el.id === "composer-input") {
      autoGrowTextarea();
      const val = (el as HTMLTextAreaElement).value;
      const atMatch = /@([^\s@]{0,30})$/.exec(val);
      const slashMatch = /(?:^|\s)\/([^\s/]{0,20})$/.exec(val);
      if (atMatch && document.activeElement === el) {
        const q = atMatch[1];
        if (!state.agent.picker || state.agent.picker.kind !== "alert") {
          state.agent.picker = { kind: "alert", query: q, remoteAlerts: null };
        } else {
          state.agent.picker.query = q;
        }
        renderPicker(state);
        triggerPickerRemoteSearch(q);
      } else if (slashMatch && document.activeElement === el) {
        state.agent.picker = { kind: "skill", query: slashMatch[1], remoteAlerts: null };
        renderPicker(state);
      }
    }
  });

  document.addEventListener("change", (ev) => {
    const el = ev.target as HTMLSelectElement;
    if (el.id === "status-select") {
      state.filters.status = el.value as WbState["filters"]["status"];
      renderAlertsView(state, nowSec());
    } else if (el.id === "sort-select") {
      state.filters.sort = el.value as WbState["filters"]["sort"];
      renderAlertsView(state, nowSec());
    } else if (el.id === "m-sess-select") {
      if (el.value === "__draft__") newDraftSession(false);
      else selectSession(el.value);
    } else if (el.id === "insp-alert-select") {
      state.agent.inspAlertUid = el.value;
      state.agent.obsResult = "";
      renderInspector(state);
    } else if (el.id === "cfg-file-input") {
      const input = ev.target as HTMLInputElement;
      const file = input.files?.[0];
      if (!file) return;
      if (file.size > 1_048_576) {
        toast("文件过大（上限 1 MB）");
        input.value = "";
        return;
      }
      file.arrayBuffer().then((buf) => {
        state.importBytes = Array.from(new Uint8Array(buf));
        input.value = "";
        openCryptoDialog("import", state.importBytes);
      });
    }
  });

  document.addEventListener("keydown", (ev) => {
    const el = ev.target as HTMLElement;
    if (el.id === "composer-input") {
      if (ev.key === "Escape" && state.agent.picker) {
        state.agent.picker = null;
        renderPicker(state);
        ev.preventDefault();
        return;
      }
      if (ev.key === "Enter" && !ev.shiftKey && !ev.isComposing) {
        ev.preventDefault();
        sendMessage(($("composer-input") as HTMLTextAreaElement).value);
      }
    }
    if (el.id === "crypto-pass" && ev.key === "Enter") {
      ev.preventDefault();
      confirmCryptoDialog();
    }
  });

  const drawerEl = $("drawer") as HTMLDialogElement;
  drawerEl.addEventListener("close", () => {
    if (state.drawerUid !== null) {
      state.drawerUid = null;
      const back = state.lastFocusAlertUid
        ? document.querySelector<HTMLElement>(`[data-alert-uid="${CSS.escape(state.lastFocusAlertUid)}"]`)
        : null;
      state.lastFocusAlertUid = null;
      if (back) back.focus();
    }
  });
}

// ── Boot ─────────────────────────────────────────────────────────────────────
const isAndroidApp = /Android/i.test(navigator.userAgent);

function onQrConfigImported(msg: string): void {
  invoke<AppConfig>("get_config").then((c) => {
    state.config = c;
    setLocalAgentMode(c.agent_mode === "local");
    populateSettings(state);
    renderSettingsView(state, nowSec());
    checkAgent(false).catch(() => {});
  }).catch(() => {});
  toast(msg);
}

function applyAndroidWorkbenchMode(): void {
  document.body.classList.add("is-android-app");
  // Hide desktop-only controls on the phone so every visible button works here.
  document.querySelectorAll<HTMLElement>('[data-action="open-float-panel"]').forEach((el) => { el.hidden = true; });
  $("surface-panel").hidden = true;
  const hotkeyInput = $("chat-hotkey");
  if (hotkeyInput?.parentElement) hotkeyInput.parentElement.hidden = true;
  const autoStartSwitch = $("cfg-autostart");
  if (autoStartSwitch?.closest(".setting-row")) {
    (autoStartSwitch.closest(".setting-row") as HTMLElement).hidden = true;
  }
  const settingsSub = document.querySelector("#view-settings .view-sub");
  if (settingsSub) {
    settingsSub.textContent = "凭证仅保存在本机，建议使用只读 RAM 子账号；密钥输入框留空表示不修改";
  }
}

async function boot(): Promise<void> {
  if (isAndroidApp) applyAndroidWorkbenchMode();
  bindEvents();
  switchView("overview");

  window.__WB_PUSH_DASH__ = (dash: Dashboard) => ingestDashboard(dash);

  if (isTauri) {
    try {
      const [dash, cfg] = await Promise.all([
        invoke<Dashboard>("get_dashboard"),
        invoke<AppConfig>("get_config"),
      ]);
      state.config = cfg;
      setLocalAgentMode(cfg.agent_mode === "local");
      if (dash) ingestDashboard(dash, true);
      renderSidebarMeta();
      await listen<Dashboard>("dashboard-update", (ev) => ingestDashboard(ev.payload));
      await listen<WorkbenchIntent>("workbench-navigate", (ev) => applyIntent(ev.payload));
      const intent = await invoke<WorkbenchIntent>("get_workbench_intent");
      applyIntent(intent);
      checkAgent(true);
    } catch (e) {
      toast("初始化失败：" + String(e));
    }
  } else {
    const q = new URLSearchParams(location.search);
    const savedAgentUrl = localStorage.getItem("wb-preview-agent-url");
    let cfg: AppConfig = { ...defaultMockCfg, ...(savedAgentUrl ? { agent_url: savedAgentUrl } : {}) };
    if (q.get("agentUrl")) {
      localStorage.setItem("wb-preview-agent-url", q.get("agentUrl")!);
      cfg = { ...cfg, agent_url: q.get("agentUrl")! };
    }
    state.config = cfg;
    ingestDashboard(mockDash, true);
    populateSettings(state);
    renderSettingsView(state, nowSec());
    const v = q.get("view") as ViewName | null;
    if (v && crumbMap[v]) switchView(v);
    checkAgent(true).catch(() => {});
  }

  setInterval(() => {
    if (state.view === "alerts" && document.activeElement?.id !== "alert-search") {
      renderAlertsView(state, nowSec());
    }
  }, 60000);
}

boot().catch((e) => {
  console.error("workbench boot failed", e);
});