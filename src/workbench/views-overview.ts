import {
  CAT_ORDER,
  CATS,
  SEV_META,
  SEV_RANK,
  catTag,
  countByCat,
  esc,
  icon,
  sevBadge,
  sparkline,
} from "./model";
import type { HistorySample, SevGroup, WbAlert } from "./types";
import type { WbState } from "./state";

export function $(id: string): HTMLElement {
  const el = document.getElementById(id);
  if (!el) throw new Error("Missing element #" + id);
  return el;
}

export function sevBadgeHTML(a: WbAlert): string {
  return sevBadge(a);
}

export function alertRowHTML(a: WbAlert, state: WbState, nowSec: number): string {
  const muted = (state.mutedUntil[a.uid] || 0) > nowSec;
  const subVal = a.thresholdText !== null
    ? `<small>阈值 ${esc(a.thresholdText)}</small>`
    : (a.valueText === a.statusLabel || a.ruleError ? "" : `<small>${esc(a.statusLabel)}</small>`);
  const titleTag = a.ruleError
    ? '<span class="cat-tag" style="--c:#ff7b72">规则报错</span>'
    : "";
  return `<button class="alert-row${muted ? " muted" : ""}" type="button" data-alert-uid="${esc(a.uid)}">
    ${sevBadge(a)}
    <span class="alert-main">
      <span class="alert-title"><span class="od-truncate">${esc(a.raw.title)}</span>${muted ? '<span class="mute-tag">已静音</span>' : ""}${titleTag}</span>
      <span class="alert-meta"><span class="inst od-truncate">${esc(a.instanceText)}</span><span class="dotsep">·</span><span class="od-truncate">${esc(a.subText)}</span></span>
    </span>
    ${catTag(a)}
    <span class="alert-val">${esc(a.valueText || a.statusLabel)}${subVal}</span>
    <span class="alert-dur">${esc(a.durationText)}</span>
    <span class="alert-dur" style="text-align:left">${esc(a.sourceUpper)}</span>
    <span class="chev">${icon("chevron", 13)}</span>
  </button>`;
}

const RANGE_SEC: Record<string, number> = { "1h": 3600, "24h": 86400, "7d": 7 * 86400 };
const RANGE_TEXT: Record<string, string> = { "1h": "近 1 小时", "24h": "近 24 小时", "7d": "近 7 天" };

export function renderOverview(state: WbState, nowSec: number): void {
  const dash = state.dash;
  const totals = dash?.totals;
  const hist = state.history.filter((s) => s.ts >= nowSec - (RANGE_SEC[state.range] || 86400));

  const lastN = (key: keyof HistorySample, n = 10): number[] => {
    const arr = state.history.slice(-n).map((s) => Number(s[key] ?? 0));
    return arr.length ? arr : [0, 0];
  };
  const deltaFor = (key: "p1" | "p2" | "p3plus"): { txt: string; cls: string } => {
    if (hist.length < 2) return { txt: "实时轮询去重值", cls: "flat" };
    const d = hist[hist.length - 1][key] - hist[0][key];
    if (d > 0) return { txt: `${RANGE_TEXT[state.range]}内 + ${d}`, cls: "up" };
    if (d < 0) return { txt: `${RANGE_TEXT[state.range]}内 ${d}`, cls: "down" };
    return { txt: `${RANGE_TEXT[state.range]}内持平`, cls: "flat" };
  };

  const cards = [
    { label: "P1 活跃", color: "var(--p1)", value: totals?.active_p1 ?? 0, sub: "条", delta: deltaFor("p1"), spark: lastN("p1") },
    { label: "P2 活跃", color: "var(--p2)", value: totals?.active_p2 ?? 0, sub: "条", delta: deltaFor("p2"), spark: lastN("p2") },
    { label: "P3+ 活跃", color: "var(--p3)", value: totals?.active_p3plus ?? 0, sub: "条", delta: deltaFor("p3plus"), spark: lastN("p3plus") },
    { label: "规则报错", color: "#ff7b72", value: totals?.sls_rule_errors ?? 0, sub: "条", delta: { txt: "SLS 近 15 分钟窗口", cls: "flat" }, spark: [totals?.sls_rule_errors ?? 0, totals?.sls_rule_errors ?? 0] },
    { label: "MQ 积压", color: "#e8d55b", value: Math.round(dash?.mq.backlog ?? 0).toLocaleString("en-US"), sub: "条", delta: { txt: "Prometheus 实时指标", cls: "flat" }, spark: lastN("mq") },
  ];
  $("kpi-grid").innerHTML = cards.map((k) => `
    <div class="kpi" style="--k:${k.color}">
      <div class="kpi-k"><i class="dot"></i>${k.label}</div>
      <div class="kpi-v"><b>${esc(k.value)}</b><small>${k.sub}</small></div>
      <div class="kpi-f"><span class="${k.delta.cls}">${esc(k.delta.txt)}</span>${sparkline(k.spark, k.color, 56, 20)}</div>
    </div>`).join("");

  // Category distribution over currently active (firing) alerts
  const activeList = state.wbAlerts.filter((a) => a.activeLike);
  const catCounts = countByCat(activeList);
  const max = Math.max(...Object.values(catCounts), 1);
  $("cat-list").innerHTML = CAT_ORDER.map((c) => {
    const meta = CATS[c];
    const list = activeList.filter((a) => a.category === c);
    const segs = list.length
      ? (["P1", "P2", "P3", "P4", "ERR"] as SevGroup[]).map((k) => {
          const n = list.filter((a) => a.sevGroup === k).length;
          return n ? `<i style="width:${n / list.length * 100}%;background:${SEV_META[k].color}"></i>` : "";
        }).join("")
      : "";
    return `<button class="cat-row" type="button" data-cat-jump="${c}" style="--c:${meta.color}">
      <span class="cat-icon">${icon(meta.icon, 15)}</span>
      <span class="cat-name">${meta.name}</span>
      <span class="cat-bar" aria-hidden="true"><span class="cat-bar-fill" style="width:${catCounts[c] / max * 100}%">${segs}</span></span>
      <span class="cat-count">${catCounts[c]}<small>条</small></span>
      <span class="chev">${icon("chevron", 13)}</span>
    </button>`;
  }).join("");

  // Trend chart from real persisted samples
  renderTrendChart(state, hist, nowSec);

  // Top alerts (currently firing, sorted by severity then oldest firing time)
  const top = [...activeList].sort((a, b) => {
    const ma = (state.mutedUntil[a.uid] || 0) > nowSec ? 1 : 0;
    const mb = (state.mutedUntil[b.uid] || 0) > nowSec ? 1 : 0;
    if (ma !== mb) return ma - mb;
    return SEV_RANK[a.sevGroup] - SEV_RANK[b.sevGroup] || a.raw.ts - b.raw.ts;
  }).slice(0, 5);
  $("overview-top-alerts").innerHTML = top.length
    ? top.map((a) => alertRowHTML(a, state, nowSec)).join("")
    : `<div class="wb-empty-note">${dash ? "当前没有去重后的触发中告警（或尚未拉取到告警）" : "正在等待首次轮询数据…"}</div>`;

  // Sources + MQ top queues (real fields only, no fabricated latency)
  const pollTime = dash?.last_poll || "--:--:--";
  const dotColor = (enabled: boolean | undefined) =>
    !enabled ? "background:#4b5563" : dash?.poll_ok === false ? "background:var(--p1)" : "";
  const sourcesHTML = [
    {
      name: "ARMS 应用监控",
      enabled: state.config?.enable_arms ?? true,
      meta: `活跃 ${(dash?.arms.active_p1 ?? 0) + (dash?.arms.active_p2 ?? 0) + (dash?.arms.active_p3plus ?? 0)} 条 · 24h 事件 ${dash?.arms.total_24h ?? 0}`,
    },
    {
      name: "CMS 云监控",
      enabled: state.config?.enable_cms ?? true,
      meta: `活跃 ${dash?.totals.cms_active ?? 0} 条 · 窗口事件 ${dash?.cms.total_24h ?? 0}`,
    },
    {
      name: "SLS 告警中心",
      enabled: state.config?.enable_sls ?? true,
      meta: `触发中 ${dash?.totals.sls_firing ?? 0} · 规则报错 ${dash?.totals.sls_rule_errors ?? 0}`,
    },
    {
      name: "Prometheus · MQ",
      enabled: state.config?.enable_prom ?? true,
      meta: `${dash?.mq.queues.length ?? 0} 个队列有积压 · 总量 ${Math.round(dash?.mq.backlog ?? 0).toLocaleString("en-US")}`,
    },
  ].map((s) => `<div class="source-row">
      <i class="source-dot" style="${dotColor(s.enabled)}"></i>
      <div><span class="source-name">${s.name}</span><span class="source-meta">${esc(s.meta)}</span></div>
      <span class="source-rt">${s.enabled ? esc(pollTime) : "未启用"}</span>
    </div>`).join("");

  const errHTML = dash?.error
    ? `<div style="margin-top:8px;font-size:11px;color:#ff8d85;line-height:1.5">轮询异常：${esc(dash.error.slice(0, 160))}</div>`
    : "";
  $("sources-list").innerHTML = sourcesHTML + errHTML;

  const queues = (dash?.mq.queues ?? []).slice(0, 5);
  $("mq-top-block").innerHTML = `
    <div class="mq-wb-head"><span>MQ 积压 Top 队列</span><b>${Math.round(dash?.mq.backlog ?? 0).toLocaleString("en-US")}</b></div>
    ${queues.length
      ? queues.map((q) => `<div class="mq-wb-row"><span class="q od-truncate" title="${esc(q.queue)}">${esc(q.queue)}</span><span class="v od-truncate" title="${esc(q.vhost)}">${esc(q.vhost)}</span><b class="num">${Math.round(q.value).toLocaleString("en-US")}</b></div>`).join("")
      : '<div class="mq-wb-empty">当前无积压队列数据（或积压为 0）</div>'}
    <button class="link-btn" type="button" data-cat-jump="mq" style="margin-top:6px">按消息队列类别筛选告警 →</button>
  `;
}

function renderTrendChart(state: WbState, pts: HistorySample[], nowSec: number): void {
  $("trend-legend").innerHTML = [
    { label: "P1", color: "var(--p1)", dash: "" },
    { label: "P2", color: "var(--p2)", dash: "7 4" },
    { label: "P3+", color: "var(--p3)", dash: "2 4" },
  ].map((s) => `<span><svg width="20" height="8" viewBox="0 0 20 8" aria-hidden="true"><line x1="1" y1="4" x2="19" y2="4" stroke="${s.color}" stroke-width="2.4" ${s.dash ? `stroke-dasharray="${s.dash}"` : ""} stroke-linecap="round"/></svg>${s.label}</span>`).join("");

  const rangeSec = RANGE_SEC[state.range] || 86400;
  $("trend-sub").textContent = `${RANGE_TEXT[state.range]} · 本地轮询采样 ${pts.length} 点`;

  if (!pts.length) {
    $("trend-chart").innerHTML = `<div class="trend-empty-box">该时间范围内还没有本地轮询采样。<br><span>工作台每次轮询会自动记录 P1/P2/P3+ 活跃数并保存在本机，随运行逐渐积累出真实曲线。</span></div>`;
    return;
  }

  const W = 540, H = 200, padL = 28, padR = 14, padT = 12, padB = 26;
  const maxVal = Math.max(4, ...pts.map((p) => Math.max(p.p1, p.p2, p.p3plus)));
  const minT = nowSec - rangeSec;
  const maxT = nowSec;
  const x = (t: number) => padL + Math.min(1, Math.max(0, (t - minT) / rangeSec)) * (W - padL - padR);
  const y = (v: number) => padT + (1 - v / maxVal) * (H - padT - padB);

  const grid = [0, 0.25, 0.5, 0.75, 1].map((f) => {
    const gy = padT + f * (H - padT - padB);
    const val = Math.round(maxVal * (1 - f));
    return `<line x1="${padL}" y1="${gy}" x2="${W - padR}" y2="${gy}" stroke="rgba(255,255,255,.06)" stroke-width="1"/>
      <text x="${padL - 7}" y="${gy + 3.5}" text-anchor="end" font-size="9.5" fill="#a5a398" font-family="ui-monospace,Consolas,monospace">${val}</text>`;
  }).join("");

  // Evenly spaced tick indices (guarantees equal spacing, no end-label crowding)
  const tickCount = Math.min(6, Math.max(2, pts.length));
  const tickIdxs: number[] = [];
  if (pts.length === 1) {
    tickIdxs.push(0);
  } else {
    for (let k = 0; k < tickCount; k++) {
      const idx = Math.round((k * (pts.length - 1)) / (tickCount - 1));
      if (!tickIdxs.includes(idx)) tickIdxs.push(idx);
    }
  }
  const xLabels = tickIdxs.map((idx, pos) => {
    const anchor = pos === 0 && pts.length > 1 ? "start" : pos === tickIdxs.length - 1 && pts.length > 1 ? "end" : "middle";
    return `<text x="${x(pts[idx].ts).toFixed(1)}" y="${H - 8}" text-anchor="${anchor}" font-size="9.5" fill="#a5a398">${new Date(pts[idx].ts * 1000).toTimeString().slice(0, 5)}</text>`;
  }).join("");

  const series = [
    { key: "p1" as const, color: "var(--p1)", dash: "" },
    { key: "p2" as const, color: "var(--p2)", dash: "7 4" },
    { key: "p3plus" as const, color: "var(--p3)", dash: "2 4" },
  ];
  const lines = pts.length >= 2
    ? series.map((s) => {
        const d = pts.map((p, i) => `${i ? "L" : "M"}${x(p.ts).toFixed(1)} ${y(p[s.key]).toFixed(1)}`).join(" ");
        const last = pts[pts.length - 1][s.key];
        return `<path d="${d}" fill="none" stroke="${s.color}" stroke-width="2.2" ${s.dash ? `stroke-dasharray="${s.dash}"` : ""} stroke-linecap="round" stroke-linejoin="round"/>
          <circle cx="${x(pts[pts.length - 1].ts).toFixed(1)}" cy="${y(last).toFixed(1)}" r="3.2" fill="#171716" stroke="${s.color}" stroke-width="2"/>`;
      }).join("")
    : series.map((s) => `<circle cx="${x(pts[0].ts)}" cy="${y(pts[0][s.key])}" r="3.5" fill="${s.color}"/>`).join("");

  const labelsAttr = `当前窗口采样 ${pts.length} 个点`;
  $("trend-chart").innerHTML = `
    <svg class="trend-svg" id="trend-svg" viewBox="0 0 ${W} ${H}" role="img" aria-label="真实轮询告警趋势，${labelsAttr}">
      ${grid}${xLabels}${lines}
      <line id="trend-hover-line" x1="0" y1="${padT}" x2="0" y2="${H - padB}" stroke="rgba(255,255,255,.25)" stroke-width="1" stroke-dasharray="3 3" visibility="hidden"/>
      <g id="trend-dots"></g>
      <rect id="trend-hit" x="${padL}" y="0" width="${W - padL - padR}" height="${H}" fill="transparent"/>
    </svg>
    ${pts.length === 1 ? '<div class="trend-note" style="text-align:center;font-size:11px;color:var(--ink-3);margin-top:2px">当前仅 1 个采样点，下一轮轮询后将连成曲线</div>' : ""}
  `;

  const svg = $("trend-svg");
  const tip = $("trend-tip");
  const hit = $("trend-hit") as unknown as SVGElement;
  const onMove = (ev: PointerEvent) => {
    const rect = svg.getBoundingClientRect();
    const px = ((ev.clientX - rect.left) / Math.max(1, rect.width)) * W;
    let best = 0;
    let bestDist = Infinity;
    pts.forEach((p, i) => {
      const dist = Math.abs(x(p.ts) - px);
      if (dist < bestDist) { bestDist = dist; best = i; }
    });
    const p = pts[best];
    const cx = x(p.ts);
    const hline = $("trend-hover-line");
    hline.setAttribute("x1", String(cx));
    hline.setAttribute("x2", String(cx));
    hline.setAttribute("visibility", "visible");
    $("trend-dots").innerHTML = [
      { v: p.p1, c: "var(--p1)" },
      { v: p.p2, c: "var(--p2)" },
      { v: p.p3plus, c: "var(--p3)" },
    ].map((d) => `<circle cx="${cx}" cy="${y(d.v)}" r="3.5" fill="${d.c}"/>`).join("");
    const wrapRect = $("trend-wrap").getBoundingClientRect();
    tip.hidden = false;
    tip.innerHTML = `<div style="font-weight:600;margin-bottom:2px">${new Date(p.ts * 1000).toLocaleTimeString("zh-CN", { hour12: false })}</div><div>P1 ${p.p1} · P2 ${p.p2} · P3+ ${p.p3plus}</div><div style="color:var(--ink-3)">MQ 积压 ${Math.round(p.mq)}</div>`;
    const tipX = ((cx / W) * rect.width) + (rect.left - wrapRect.left);
    tip.style.left = Math.max(4, Math.min(wrapRect.width - 150, tipX - 60)) + "px";
    tip.style.top = "8px";
  };
  hit.onpointermove = onMove as unknown as (ev: PointerEvent) => void;
  hit.onpointerleave = () => {
    tip.hidden = true;
    $("trend-hover-line").setAttribute("visibility", "hidden");
    $("trend-dots").innerHTML = "";
  };
}
