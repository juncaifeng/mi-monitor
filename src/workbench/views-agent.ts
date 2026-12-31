import { esc, icon, fmtRelativeTime, sevBadge } from "./model";
import {
  formatToolCall,
  toolDescription,
  type SessionSummaryDto,
} from "./agent-api";
import { renderMarkdown } from "./markdown";
import type { ChatMsg, ToolStep } from "./types";
import type { WbState } from "./state";
import { $ } from "./views-overview";

export function currentMessages(state: WbState): ChatMsg[] {
  const id = state.agent.activeId;
  if (!id) return state.agent.draftMessages;
  return state.agent.messagesCache[id] || (state.agent.messagesCache[id] = []);
}

export function findMessage(state: WbState, key: string): ChatMsg | undefined {
  for (const m of currentMessages(state)) {
    if (m.key === key) return m;
  }
  return undefined;
}

export function currentSessionTitle(state: WbState): string {
  if (!state.agent.activeId) {
    const firstUser = state.agent.draftMessages.find((m) => m.role === "user");
    if (firstUser) return firstUser.content.slice(0, 22) || "新对话";
    return "新对话";
  }
  return (
    state.agent.summaries.find((s) => s.id === state.agent.activeId)?.title ||
    "对话会话"
  );
}

export function isStreaming(state: WbState): boolean {
  const msgs = currentMessages(state);
  return msgs.some((m) => m.streaming);
}

export function syncDetailsOpenState(state: WbState): void {
  document.querySelectorAll<HTMLDetailsElement>("details[data-msg-key]").forEach((d) => {
    const key = d.getAttribute("data-msg-key") || "";
    const kind = d.getAttribute("data-details-kind") || "";
    const m = findMessage(state, key);
    if (!m) return;
    if (kind === "steps") m.stepsOpen = d.open;
    else if (kind === "thinking") m.thinkingOpen = d.open;
  });
}

function stepCssState(s: ToolStep): string {
  switch (s.status) {
    case "success": return "done";
    case "running": return "running";
    case "error": return "failed";
    case "cancelled": return "cancelled";
    default: return "waiting";
  }
}

function stepsHTML(m: ChatMsg, streamingNow: boolean): string {
  const steps = m.tools;
  const done = steps.filter((s) => s.status === "success").length;
  const failed = steps.filter((s) => s.status === "error").length;
  const label = streamingNow
    ? `正在调查 · ${done}/${steps.length} 步`
    : m.stopped
      ? `已手动停止 · 完成 ${done}/${steps.length} 步`
      : failed
        ? `调查过程 · ${done}/${steps.length} 步（${failed} 步失败）`
        : `调查过程 · ${steps.length} 步`;
  const totalMs = steps.reduce((acc, s) => acc + (s.duration_ms || 0), 0);
  const durText = streamingNow
    ? "进行中"
    : totalMs > 0
      ? (totalMs / 1000).toFixed(1) + "s"
      : "—";
  const open = m.stepsOpen !== undefined ? m.stepsOpen : (streamingNow || failed > 0);

  return `<details class="steps" data-msg-key="${m.key}" data-details-kind="steps" ${open ? "open" : ""}>
    <summary>${icon("chevron", 14)}<span>${esc(label)}</span><span class="spacer"></span><span class="dur">${esc(durText)}</span></summary>
    <ol class="step-list">
      ${steps.map((s) => {
        const cs = stepCssState(s);
        const iconName = cs === "done" ? "check" : cs === "running" ? "loader" : cs === "failed" ? "alertCircle" : "clock";
        const timeText = cs === "done"
          ? `${((s.duration_ms || 0) / 1000).toFixed(1)}s`
          : cs === "running" ? "执行中" : cs === "failed" ? "失败" : cs === "cancelled" ? "已取消" : "等待";
        const errShort = s.error ? `（${s.error.slice(0, 90)}）` : "";
        return `<li class="step ${cs}">
          <span class="st-ic">${icon(iconName, 13)}</span>
          <span>
            <span class="st-tool">${esc(formatToolCall(s.name, s.args))}</span>
            <span class="st-desc">${esc(toolDescription(s.name) + errShort)}</span>
            ${cs === "failed" && !streamingNow ? `<button class="retry-btn" type="button" data-retry-tool="${esc(s.name)}" data-retry-err="${esc((s.error || "执行失败或超时").slice(0, 100))}">重新调用该工具重试</button>` : ""}
          </span>
          <span class="st-time">${timeText}</span>
        </li>`;
      }).join("")}
    </ol>
  </details>`;
}

function messageHTML(m: ChatMsg, state: WbState): string {
  if (m.role === "user") {
    const paras = m.content.split(/\n{2,}/).map((p) => `<p>${esc(p).replace(/\n/g, "<br>")}</p>`).join("");
    return `<article class="msg user" data-mid="${m.key}">
      <span class="msg-av" aria-hidden="true">我</span>
      <div class="msg-body">
        <div class="msg-role"><b>你</b><span>${esc(m.timeText)}</span></div>
        <div class="msg-text">${paras}
          ${m.alertRefs && m.alertRefs.length ? `<p>${m.alertRefs.map((t) => `<span class="alert-ref"><span class="od-truncate">${esc(t)}</span></span>`).join(" ")}</p>` : ""}
          ${m.skillsUsed && m.skillsUsed.length ? `<p style="font-size:11px;color:var(--ink-3)">技能：${m.skillsUsed.map(esc).join("、")}</p>` : ""}
        </div>
      </div>
    </article>`;
  }

  const streamingNow = Boolean(m.streaming);
  const thinkHTML = m.thinking
    ? `<details class="steps" data-msg-key="${m.key}" data-details-kind="thinking" ${m.thinkingOpen ? "open" : ""}>
        <summary>${icon("chevron", 14)}<span>思考过程</span><span class="spacer"></span><span class="dur">${m.thinking.length} 字</span></summary>
        <div style="padding:0 12px 10px;font-size:11.5px;color:var(--ink-3);line-height:1.65;white-space:pre-wrap">${esc(m.thinking)}</div>
      </details>`
    : "";

  const contentHTML = m.content
    ? `<div class="report">
        ${!streamingNow ? `<span class="report-tag">${icon("checkCircle", 11)}${m.stopped ? "部分结论（已停止）" : "分析结论"}</span>` : ""}
        <div class="msg-text">${renderMarkdown(m.content)}</div>
        ${!streamingNow ? `<div class="msg-actions">
          <button class="btn sm" type="button" data-msg-act="copy" data-mid="${m.key}">${icon("checkCircle", 13)}复制结论</button>
          <button class="btn sm" type="button" data-msg-act="issue" data-mid="${m.key}">${icon("sparkles", 13)}生成 Issue</button>
          <button class="btn sm" type="button" data-msg-act="memory" data-mid="${m.key}" title="通过 Agent 调用 memory_add 写入复盘（需服务端开启写权限）">${icon("clock", 13)}存入 memory</button>
        </div>` : ""}
      </div>`
    : "";

  return `<article class="msg assistant" data-mid="${m.key}">
    <span class="msg-av" aria-hidden="true">${icon("sparkles", 15)}</span>
    <div class="msg-body">
      <div class="msg-role"><b>Agent</b><span>${streamingNow ? "调查中…" : m.stopped ? "已手动停止" : m.error ? "未完成" : esc(m.timeText)}</span></div>
      ${thinkHTML}
      ${m.tools.length ? stepsHTML(m, streamingNow) : ""}
      ${contentHTML}
      ${m.error ? `<div class="msg-error-box" role="alert">${esc(m.error)}</div>` : ""}
      ${m.savedFile ? `<p style="margin:6px 0 0;font-size:11px;color:var(--good)">已自动写入 memory：${esc(m.savedFile)}</p>` : ""}
      ${streamingNow && !m.content ? `<p style="margin:0;font-size:12px;color:var(--ink-3)">正在调用只读工具调查，请稍候…</p>` : ""}
    </div>
  </article>`;
}

function welcomeHTML(): string {
  return `<article class="msg assistant">
    <span class="msg-av" aria-hidden="true">${icon("sparkles", 15)}</span>
    <div class="msg-body">
      <div class="msg-role"><b>Agent</b><span>告警调查助手</span></div>
      <div class="msg-text">
        <p>你好，我是告警调查助手。我会调用只读调查工具追踪告警详情、规则、历史、关联告警、指标、链路和日志，并参考历史复盘记录给出结论。</p>
        <p style="color:var(--ink-3);font-size:12px">可以直接提问、用「引用告警」附加当前告警，或试试下面的快捷问题：</p>
        <div class="quick-prompts">
          <button class="quick-prompt" type="button" data-quick-prompt="总结当前活跃告警的分布，按优先级给出最需要先处理的三条及理由">总结当前活跃告警</button>
          <button class="quick-prompt" type="button" data-quick-prompt="帮我分析当前磁盘、CPU 或内存类告警的根因线索">分析资源类告警</button>
          <button class="quick-prompt" type="button" data-quick-prompt="检查当前 MQ 队列积压情况（使用 mq_metrics / mq_consumers），分析可能原因">排查 MQ 积压</button>
          <button class="quick-prompt" type="button" data-quick-prompt="当前有没有 SLS 规则执行报错（status=error）？帮我看看原因">排查规则报错</button>
        </div>
      </div>
    </div>
  </article>`;
}

export function renderSessions(state: WbState): void {
  const draftItem = !state.agent.activeId
    ? `<button class="sess-item" type="button" aria-current="true" data-action="new-chat">
        <span class="sess-title od-truncate">新对话（草稿）</span><span class="sess-meta">尚未发送消息</span></button>`
    : "";
  $("sess-list").innerHTML = draftItem + state.agent.summaries.map((s: SessionSummaryDto) => `<button class="sess-item" type="button" data-sess="${esc(s.id)}" aria-current="${s.id === state.agent.activeId}">
    <span class="sess-title od-truncate">${esc(s.title)}</span>
    <span class="sess-meta">${esc(fmtRelativeTime(s.updated_at))}</span>
  </button>`).join("");

  const opts = [
    !state.agent.activeId ? '<option value="__draft__" selected>新对话（草稿）</option>' : '<option value="__draft__">＋ 新建对话</option>',
    ...state.agent.summaries.map((s) => `<option value="${esc(s.id)}" ${s.id === state.agent.activeId ? "selected" : ""}>${esc(s.title)}</option>`),
  ].join("");
  $("m-sess-bar").innerHTML = `<select id="m-sess-select" aria-label="选择会话">${opts}</select><button class="btn sm" type="button" data-action="new-chat">新对话</button>`;
}

export function renderSkillChips(state: WbState): void {
  const box = $("skill-chips");
  if (!state.agent.skills.length) {
    box.innerHTML = '<span class="hint-text" style="font-size:11px">连接 Agent 后加载技能</span>';
    return;
  }
  box.innerHTML = state.agent.skills.map((sk) => {
    const on = state.agent.selectedSkillIds.includes(sk.id);
    return `<button class="skill-chip${on ? " active" : ""}" type="button" data-toggle-skill="${esc(sk.id)}" title="${esc(sk.description)}" aria-pressed="${on}">${esc(sk.name || sk.id)}</button>`;
  }).join("");
}

export function renderConvOnly(state: WbState): void {
  const msgs = currentMessages(state);
  syncDetailsOpenState(state);
  $("conv-inner").innerHTML = (msgs.length ? msgs.map((m) => messageHTML(m, state)).join("") : welcomeHTML());
  $("stop-gen-btn").hidden = !isStreaming(state);
  $("conv-title").textContent = currentSessionTitle(state);
  const limit = state.agent.contextLimit || 0;
  const tokens = state.agent.contextTokens || 0;
  $("token-hint").textContent = limit > 0 ? `${tokens.toLocaleString("en-US")} / ${(limit / 1000).toFixed(limit >= 100000 ? 0 : 1)}k` : "--";
  $("conv-model-text").textContent = state.agent.model
    ? `${state.agent.provider ? state.agent.provider + " · " : ""}${state.agent.model}`
    : state.agent.online ? "默认模型" : "Agent 未连接";
  ($("conv-compact") as HTMLButtonElement).disabled = !state.agent.activeId || isStreaming(state);
}

export function renderComposer(state: WbState): void {
  const alertChips = state.agent.attachedUids.map((uid) => {
    const a = state.wbAlerts.find((x) => x.uid === uid);
    const label = a ? a.raw.title : uid.slice(0, 24);
    return `<span class="attach-chip">${a ? sevBadge(a) : ""}<span class="od-truncate" style="max-width:200px">${esc(label)}</span><button type="button" data-detach-uid="${esc(uid)}" aria-label="移除告警引用">${icon("x", 10)}</button></span>`;
  });
  const skillChips = state.agent.selectedSkillIds.map((id) => {
    const sk = state.agent.skills.find((s) => s.id === id);
    return `<span class="attach-chip skill-chip-tag"><span>/${esc(sk ? sk.name : id)}</span><button type="button" data-detach-skill="${esc(id)}" aria-label="移除技能">${icon("x", 10)}</button></span>`;
  });
  $("composer-attachments").innerHTML = [...alertChips, ...skillChips].join("");
}

export function renderAgentView(state: WbState): void {
  renderSessions(state);
  renderSkillChips(state);
  renderConvOnly(state);
  renderComposer(state);
  renderInspector(state);
  renderPicker(state);
}

export function renderPicker(state: WbState): void {
  const box = $("composer-picker");
  const p = state.agent.picker;
  if (!p) {
    box.hidden = true;
    box.innerHTML = "";
    return;
  }
  box.hidden = false;
  if (p.kind === "skill") {
    const q = p.query.toLowerCase();
    const list = state.agent.skills.filter((s) =>
      !q || s.name.toLowerCase().includes(q) || (s.description || "").toLowerCase().includes(q),
    );
    box.innerHTML = `<div class="picker-head">选择技能（/）<button type="button" class="icon-btn" data-action="close-picker" aria-label="关闭">×</button></div>
      <div class="picker-list">${list.length ? list.map((s) => `<button class="picker-item" type="button" data-pick-skill="${esc(s.id)}"><b>/${esc(s.name)}</b><span>${esc(s.description)}</span></button>`).join("") : '<div class="picker-empty">无匹配技能（或尚未连接到 Agent 服务）</div>'}</div>`;
  } else {
    const q = p.query.toLowerCase();
    const local = state.wbAlerts.filter((a) =>
      !q || `${a.raw.title} ${a.raw.instance || ""}`.toLowerCase().includes(q),
    ).slice(0, 12);
    const useRemote = p.query.trim().length > 0 && p.remoteAlerts !== null;
    box.innerHTML = `<div class="picker-head">引用告警（@）<input type="search" id="picker-search-input" placeholder="搜索告警名称或实例…" value="${esc(p.query)}" style="margin-left:8px;flex:1;min-width:0;height:28px;font-size:12px"><button type="button" class="icon-btn" data-action="close-picker" aria-label="关闭">×</button></div>
      <div class="picker-list">
        ${useRemote
          ? (p.remoteAlerts!.length ? p.remoteAlerts!.map((a) => {
              const matchedLocal = state.wbAlerts.find((x) => x.raw.title === a.title && x.raw.source === a.source);
              return `<button class="picker-item" type="button" data-pick-remote-alert="${esc(a.title)}" data-pick-remote-src="${esc(a.source)}" ${matchedLocal ? `data-pick-uid="${esc(matchedLocal.uid)}"` : ""}>
                <b>[${esc(a.severity)}] ${esc(a.title)}</b><span>${esc(a.source.toUpperCase())} · ${esc(a.instance || "—")}（服务端实时检索）</span></button>`;
            }).join("") : '<div class="picker-empty">服务端未搜到匹配告警</div>')
          : (local.length ? local.map((a) => `<button class="picker-item" type="button" data-pick-uid="${esc(a.uid)}"><b>${esc(a.raw.title)}</b><span>${esc(a.sevText)} · ${esc(a.sourceUpper)} · ${esc(a.instanceText)}</span></button>`).join("") : '<div class="picker-empty">当前本地列表无匹配告警，输入关键词将从服务端检索近 24h 告警</div>')}
      </div>`;
    const input = $("picker-search-input");
    if (document.activeElement?.id !== "picker-search-input" && p.query) input.focus();
  }
}

function obsInputHtml(state: WbState): string {
  const t = state.agent.inspTab;
  if (t === "logs") {
    return `<input type="text" class="obs-param" data-obs-param="query" placeholder="可选：SLS 查询语句（留空自动匹配）" aria-label="日志查询语句">`;
  }
  if (t === "metrics") {
    return `<input type="text" class="obs-param" data-obs-param="prom_query" placeholder="可选：PromQL 表达式（留空按规则指标）" aria-label="PromQL">`;
  }
  return `<input type="text" class="obs-param" data-obs-param="service" placeholder="可选：应用服务名（如 menu-backend-pro）" aria-label="服务名">`;
}

export function renderInspector(state: WbState): void {
  const box = $("inspector");
  // Determine context alerts: explicit attached first, otherwise first referenced alert in messages
  const contextUids: string[] = [...state.agent.attachedUids];
  const inspUid = state.agent.inspAlertUid || contextUids[0] || state.wbAlerts.find((a) => a.activeLike)?.uid || null;
  const a = inspUid ? state.wbAlerts.find((x) => x.uid === inspUid) : undefined;

  let html = `<h2 class="insp-title">${icon("sparkles", 14)}告警上下文</h2>`;
  if (a) {
    html += `<div class="insp-card" style="cursor:pointer" data-insp-open-alert="${esc(a.uid)}" title="点击查看告警详情">
      <div class="t">${sevBadge(a)}<span class="od-truncate" style="max-width:160px">${esc(a.raw.title)}</span></div>
      <div class="meta"><span class="num od-truncate" style="max-width:120px">${esc(a.instanceText)}</span><span>${esc(a.sourceUpper)}</span><span>${esc(a.durationText)}</span></div>
    </div>
    <div style="display:flex;gap:6px;margin-bottom:10px">
      <button class="btn sm" type="button" data-attach-uid="${esc(a.uid)}" style="flex:1">${contextUids.includes(a.uid) ? "已加入上下文" : "加入对话上下文"}</button>
    </div>`;
  } else {
    html += `<div class="insp-empty">${icon("sparkles", 20)}暂无告警上下文。<br>在告警中心点「交给 Agent 分析」，或点输入框「引用告警」添加。</div>`;
  }

  html += `<div>
    <h2 class="insp-title" style="margin-bottom:8px">${icon("clock", 14)}上下文窗口</h2>
    <div class="ctx-bar-wrap">
      <div class="ctx-bar-track"><div class="ctx-bar-fill" style="width:${state.agent.contextLimit ? Math.min(100, (state.agent.contextTokens / state.agent.contextLimit) * 100) : 0}%"></div></div>
      <div class="hint-text" style="margin-top:4px;font-size:11px">${state.agent.contextTokens ? `${state.agent.contextTokens.toLocaleString("en-US")} / ${state.agent.contextLimit.toLocaleString("en-US")} tokens` : "发送消息后显示 token 用量"}</div>
    </div>
  </div>`;

  if (a) {
    const related = state.wbAlerts.filter((x) => x.uid !== a.uid && x.category === a.category).slice(0, 4);
    if (related.length) {
      html += `<div>
        <h2 class="insp-title" style="margin-bottom:8px">${icon("app", 14)}同类告警（点击加入上下文）</h2>
        <div class="insp-links">
          ${related.map((r) => `<button class="insp-link" type="button" data-attach-uid="${esc(r.uid)}">${sevBadge(r)}<span class="od-truncate">${esc(r.raw.title)}</span><span class="r">+</span></button>`).join("")}
        </div>
      </div>`;
    }

    html += `<div>
      <h2 class="insp-title" style="margin-bottom:8px">${icon("external", 14)}可观测速查（只读）</h2>
      <select class="insp-alert-select" id="insp-alert-select" aria-label="选择观测告警">
        ${state.wbAlerts.slice(0, 40).map((x) => `<option value="${esc(x.uid)}" ${x.uid === a.uid ? "selected" : ""}>${esc(x.raw.title)} · ${esc(x.sourceUpper)}</option>`).join("")}
      </select>
      <div class="seg obs-seg" role="group" aria-label="观测类型">
        <button type="button" data-obs-tab="logs" aria-pressed="${state.agent.inspTab === "logs"}">日志</button>
        <button type="button" data-obs-tab="metrics" aria-pressed="${state.agent.inspTab === "metrics"}">指标</button>
        <button type="button" data-obs-tab="traces" aria-pressed="${state.agent.inspTab === "traces"}">链路</button>
      </div>
      ${obsInputHtml(state)}
      <button class="btn sm" type="button" data-action="run-obs" ${state.agent.obsLoading ? "disabled" : ""} style="width:100%;margin-top:6px">${state.agent.obsLoading ? "查询中…" : "查询" + (state.agent.inspTab === "logs" ? "日志" : state.agent.inspTab === "metrics" ? "指标" : "链路")}</button>
      ${state.agent.obsResult ? `<pre class="obs-pre" tabindex="0">${esc(state.agent.obsResult)}</pre>` : ""}
    </div>`;
  }

  box.innerHTML = html;
}
