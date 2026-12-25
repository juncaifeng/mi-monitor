import { METRIC_LABELS, REGIONS } from "../lib/types";
import { esc, maskAk, sevBadge } from "./model";
import type { AppConfig } from "./types";
import type { WbState } from "./state";
import { $ } from "./views-overview";

export function populateSettings(state: WbState): void {
  const cfg = state.config;
  if (!cfg) return;

  state.settingsDraft.enableArms = cfg.enable_arms;
  state.settingsDraft.enableCms = cfg.enable_cms;
  state.settingsDraft.enableSls = cfg.enable_sls;
  state.settingsDraft.enableProm = cfg.enable_prom;
  state.settingsDraft.autostart = cfg.autostart;
  state.settingsDraft.agentMode = cfg.agent_mode === "local" ? "local" : "external";
  ($("llm-base-url") as HTMLInputElement).value = cfg.llm_base_url || "https://opencode.ai/inference/go/openai/v1";
  ($("llm-model") as HTMLInputElement).value = cfg.llm_model || "deepseek-v4.1-flash";
  ($("llm-context-window") as HTMLInputElement).value = String(cfg.llm_context_window || 131072);
  const llmKeyInput = $("llm-api-key") as HTMLInputElement;
  llmKeyInput.value = "";
  llmKeyInput.placeholder = cfg.llm_api_key ? "已配置 LLM API Key，留空保持不变" : "请输入模型 API Key（OpenCode Go 等）";

  const akInput = $("set-ak") as HTMLInputElement;
  const skInput = $("set-sk") as HTMLInputElement;
  akInput.value = "";
  skInput.value = "";
  akInput.placeholder = cfg.ak ? `已配置（${maskAk(cfg.ak)}），留空保持不变` : "请输入 AccessKey ID";
  skInput.placeholder = cfg.sk ? "已配置，留空保持不变" : "请输入 AccessKey Secret";

  ($("set-region") as HTMLSelectElement).value = REGIONS.includes(cfg.region) ? cfg.region : "cn-hangzhou";
  ($("poll-sec") as HTMLInputElement).value = String(cfg.interval_secs || 60);
  ($("chat-hotkey") as HTMLInputElement).value = cfg.chat_hotkey || "Ctrl+Alt+M";
  ($("agent-addr") as HTMLInputElement).value = cfg.agent_url || "http://127.0.0.1:8787";
  const tokInput = $("agent-tok") as HTMLInputElement;
  tokInput.value = "";
  tokInput.placeholder = cfg.agent_token ? "已配置 Token，留空保持不变" : "如服务端开启 service_token 请填写";

  syncSwitches(state);
  renderThresholds(cfg);
}

export function syncSwitches(state: WbState): void {
  const map: Record<string, boolean> = {
    arms: state.settingsDraft.enableArms,
    cms: state.settingsDraft.enableCms,
    sls: state.settingsDraft.enableSls,
    prom: state.settingsDraft.enableProm,
  };
  document.querySelectorAll<HTMLElement>("[data-esw]").forEach((el) => {
    const k = el.getAttribute("data-esw") || "";
    el.setAttribute("aria-checked", String(Boolean(map[k])));
  });
  $("cfg-autostart").setAttribute("aria-checked", String(state.settingsDraft.autostart));
  document.querySelectorAll<HTMLElement>("[data-amode]").forEach((el) => {
    el.setAttribute("aria-pressed", String(el.getAttribute("data-amode") === state.settingsDraft.agentMode));
  });
  $("local-agent-box").hidden = state.settingsDraft.agentMode !== "local";
  $("external-agent-box").hidden = state.settingsDraft.agentMode !== "external";
}

function renderThresholds(cfg: AppConfig): void {
  $("threshold-list").innerHTML = cfg.thresholds.length
    ? cfg.thresholds.map((r) => `<div class="th-row">
        <span class="od-fill"><b>${esc(r.name)}</b><small class="hint-text" style="display:block">${esc(METRIC_LABELS[r.metric] || r.metric)}</small></span>
        <span class="num" style="font-size:11.5px">${r.op === "gte" ? "≥" : r.op === "gt" ? ">" : esc(r.op)} ${r.value} · ${r.window_min ? r.window_min + "m 窗口 · " : ""}冷却 ${r.cooldown_min}m</span>
      </div>`).join("")
    : '<span class="hint-text">未配置阈值规则</span>';
}

export function renderSettingsView(state: WbState, nowSec: number): void {
  const dash = state.dash;
  const cfg = state.config;
  $("conn-list").innerHTML = [
    { k: "ARMS", on: state.settingsDraft.enableArms, meta: `活跃 ${(dash?.arms.active_p1 ?? 0) + (dash?.arms.active_p2 ?? 0) + (dash?.arms.active_p3plus ?? 0)} 条` },
    { k: "CMS", on: state.settingsDraft.enableCms, meta: `活跃 ${dash?.totals.cms_active ?? 0} 条` },
    { k: "SLS", on: state.settingsDraft.enableSls, meta: `触发 ${dash?.totals.sls_firing ?? 0} · 报错 ${dash?.totals.sls_rule_errors ?? 0}` },
    { k: "Prometheus", on: state.settingsDraft.enableProm, meta: `MQ 积压 ${Math.round(dash?.mq.backlog ?? 0)}` },
  ].map((x) => `<div class="conn-card">
      <div class="conn-top"><b>${x.k}</b><span class="conn-pill ${x.on ? (dash?.poll_ok !== false ? "ok" : "err") : ""}"><i></i>${x.on ? (dash?.poll_ok !== false ? "已启用" : "异常") : "已停用"}</span></div>
      <div class="hint-text" style="margin-top:4px">${esc(x.meta)}</div>
    </div>`).join("");

  updateAgentConnUI(state);
  renderMutedList(state, nowSec);

  // Floating bar preview
  const t = dash?.totals;
  const lastPoll = dash?.last_poll || "--:--";
  $("wb-mini-bar").innerHTML = [
    { label: "P1", n: t?.active_p1 ?? 0, c: "var(--p1)" },
    { label: "P2", n: t?.active_p2 ?? 0, c: "var(--p2)" },
    { label: "P3+", n: t?.active_p3plus ?? 0, c: "var(--p3)" },
    { label: "MQ", n: Math.round(dash?.mq.backlog ?? 0).toLocaleString("en-US"), c: "var(--p4)" },
  ].map((p) => `<span class="sf-pill"><i style="background:${p.c}"></i>${p.label} <b class="num">${p.n}</b></span>`).join("") + `<span class="num" style="font-size:11px;color:var(--ink-3);margin-left:4px">${esc(lastPoll)}</span>`;
}

export function updateAgentConnUI(state: WbState): void {
  const pill = $("agent-conn-pill");
  const box = $("agent-off-box");
  const txt = $("agent-status-text");
  if (state.settingsDraft.agentMode === "local" || state.config?.agent_mode === "local") {
    box.hidden = true;
    if (state.agent.online) {
      pill.className = "conn-pill ok";
      pill.innerHTML = "<i></i>本机内置运行中";
      txt.textContent = state.agent.model
        ? `模型：${state.agent.model}（无需外部服务）`
        : "内置 Rust Agent 就绪";
    } else {
      pill.className = "conn-pill";
      pill.innerHTML = "<i></i>未就绪";
      txt.textContent = "检查内置 Agent 状态…";
    }
    return;
  }
  if (!state.agent.checked) {
    pill.className = "conn-pill";
    pill.innerHTML = "<i></i>检测中";
    box.hidden = true;
    txt.textContent = "正在检测服务状态…";
  } else if (state.agent.online) {
    pill.className = "conn-pill ok";
    pill.innerHTML = "<i></i>已连接";
    box.hidden = true;
    txt.textContent = state.agent.model
      ? `当前模型：${state.agent.provider ? state.agent.provider + " / " : ""}${state.agent.model}`
      : "服务在线";
  } else {
    pill.className = "conn-pill err";
    pill.innerHTML = "<i></i>未连接";
    box.hidden = false;
    txt.textContent = "连接失败";
  }
}

export function renderMutedList(state: WbState, nowSec: number): void {
  const entries = Object.entries(state.mutedUntil).filter(([, until]) => until > nowSec);
  $("muted-count").textContent = `${entries.length} 条`;
  if (!entries.length) {
    $("muted-list").innerHTML = '<span class="hint-text">当前没有静音中的告警。在告警详情抽屉中点击「静音 1h」可将其在列表中沉底免打扰。</span>';
    return;
  }
  $("muted-list").innerHTML = entries.map(([uid, until]) => {
    const a = state.wbAlerts.find((x) => x.uid === uid);
    const leftMin = Math.max(1, Math.ceil((until - nowSec) / 60));
    return `<div class="muted-item">
      ${a ? sevBadge(a) : '<span class="sev p4">静音</span>'}
      <span class="od-fill od-truncate">${esc(a ? a.raw.title : uid)} <small class="hint-text">剩余 ${leftMin} 分钟</small></span>
      <button class="btn sm" type="button" data-unmute-uid="${esc(uid)}">取消静音</button>
    </div>`;
  }).join("");
}
