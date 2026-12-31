import {
  CAT_ORDER,
  CATS,
  SEV_META,
  clamp,
  countByCat,
  durText,
  esc,
  filterAndSort,
  fmtTimeShort,
  icon,
  matchesFilter,
  sevBadge,
} from "./model";
import type { Category, SevGroup, WbAlert } from "./types";
import type { WbState } from "./state";
import { $, alertRowHTML } from "./views-overview";

export function getFilteredList(state: WbState, nowSec: number): WbAlert[] {
  return filterAndSort(state.wbAlerts, state.filters, state.mutedUntil, nowSec);
}

export function renderAlertsView(state: WbState, nowSec: number): void {
  const f = state.filters;
  const list = getFilteredList(state, nowSec);

  // Sidebar category filters (faceted counts ignoring current category selection)
  const catCounts = {} as Record<Category, number>;
  CAT_ORDER.forEach((c) => {
    catCounts[c] = state.wbAlerts.filter((a) =>
      matchesFilter(a, f, state.mutedUntil, nowSec, "cat") && a.category === c,
    ).length;
  });
  const catTotal = state.wbAlerts.filter((a) =>
    matchesFilter(a, f, state.mutedUntil, nowSec, "cat"),
  ).length;
  $("filter-cats").innerHTML = [
    `<button class="f-item" type="button" role="checkbox" aria-checked="${f.cat === "all"}" data-cat-filter="all">
      <span class="cbox">${icon("check", 10)}</span><span>全部类别</span><span class="n">${catTotal}</span></button>`,
    ...CAT_ORDER.map((c) => `<button class="f-item" type="button" role="checkbox" aria-checked="${f.cat === c}" data-cat-filter="${c}" style="--c:${CATS[c].color}">
      <span class="ic">${icon(CATS[c].icon, 14)}</span><span>${CATS[c].name}</span><span class="n">${catCounts[c]}</span></button>`),
  ].join("");

  const sevCounts: Record<SevGroup, number> = { P1: 0, P2: 0, P3: 0, P4: 0, ERR: 0 };
  state.wbAlerts.forEach((a) => {
    if (matchesFilter(a, f, state.mutedUntil, nowSec, "sev")) sevCounts[a.sevGroup]++;
  });
  $("filter-sev").innerHTML = (["P1", "P2", "P3", "P4", "ERR"] as SevGroup[]).map((k) =>
    `<button class="sev-btn ${k === "ERR" ? "p1" : k.toLowerCase()}" type="button" aria-pressed="${f.sevs.has(k)}" data-sev-filter="${k}" ${k === "ERR" ? 'style="--s:#ff7b72"' : ""}>${k === "ERR" ? "ERR" : k} ${sevCounts[k]}</button>`,
  ).join("");

  const sources: Array<"all" | "arms" | "cms" | "sls"> = ["all", "arms", "cms", "sls"];
  const srcCounts = (s: "all" | "arms" | "cms" | "sls") =>
    state.wbAlerts.filter((a) =>
      matchesFilter(a, f, state.mutedUntil, nowSec, "source") && (s === "all" || a.raw.source === s),
    ).length;
  $("filter-sources").innerHTML = sources.map((s) => `<button class="f-item" type="button" role="checkbox" aria-checked="${f.source === s}" data-source-filter="${s}">
    <span class="cbox">${icon("check", 10)}</span><span>${s === "all" ? "全部来源" : s.toUpperCase()}</span><span class="n">${srcCounts(s)}</span></button>`).join("");

  const fsCount = f.sevs.size + (f.cat !== "all" ? 1 : 0) + (f.source !== "all" ? 1 : 0) + (f.status !== "all" ? 1 : 0);
  const fsBadge = $("fs-count");
  fsBadge.hidden = fsCount === 0;
  fsBadge.textContent = String(fsCount);

  // Mobile filter bar summary
  $("m-filter-bar").innerHTML = f.cat !== "all"
    ? `<span class="hint-text" style="margin:0">当前类别：${CATS[f.cat].name}（可在「筛选」中更改）</span>`
    : "";

  // Stats card over filtered list
  const cc = countByCat(list);
  const max = Math.max(...Object.values(cc), 1);
  $("stat-bars").innerHTML = CAT_ORDER.map((c) => `
    <div class="sbar" style="--c:${CATS[c].color}">
      <span class="sbar-name"><i></i>${CATS[c].name}</span>
      <span class="sbar-track"><span class="sbar-fill" style="width:${cc[c] / max * 100}%"></span></span>
      <span class="sbar-n">${cc[c]}</span>
    </div>`).join("");

  const sevOrder: SevGroup[] = ["P1", "P2", "P3", "P4", "ERR"];
  const sevCountsF = sevOrder.map((k) => ({ k, n: list.filter((a) => a.sevGroup === k).length })).filter((s) => s.n > 0);
  const total = list.length;
  const R = 44, C = 2 * Math.PI * R;
  let offset = 0;
  const segs = total ? sevCountsF.map((s) => {
    const len = (s.n / total) * C;
    const el = `<circle cx="52" cy="52" r="${R}" fill="none" stroke="${SEV_META[s.k].color}" stroke-width="12" stroke-dasharray="${Math.max(len - 2, 0.5)} ${C}" stroke-dashoffset="${-offset}" transform="rotate(-90 52 52)"/>`;
    offset += len;
    return el;
  }).join("") : "";
  $("stat-donut").innerHTML = `<svg viewBox="0 0 104 104" width="104" height="104" role="img" aria-label="当前筛选结果的严重等级分布"><circle cx="52" cy="52" r="${R}" fill="none" stroke="#2b3240" stroke-width="12"/>${segs}</svg>`;
  $("donut-center").innerHTML = `<b>${total}</b><small>条告警</small>`;
  $("donut-legend").innerHTML = sevCountsF.map((s) => `<span><i style="background:${SEV_META[s.k].color}"></i>${SEV_META[s.k].label}<span class="num">${s.n}</span></span>`).join("") || '<span style="color:var(--ink-3)">暂无数据</span>';

  // Active filter chips
  const chips: Array<{ kind: string; val: string; label: string }> = [];
  if (f.cat !== "all") chips.push({ kind: "cat", val: "", label: "类别：" + CATS[f.cat].name });
  f.sevs.forEach((k) => chips.push({ kind: "sev", val: k, label: k === "ERR" ? "规则报错" : k }));
  if (f.source !== "all") chips.push({ kind: "source", val: "", label: "来源：" + f.source.toUpperCase() });
  if (f.status !== "all") {
    const stLabel: Record<string, string> = { firing: "触发中", resolved: "已恢复", silenced: "已静默" };
    chips.push({ kind: "status", val: "", label: stLabel[f.status] || f.status });
  }
  if (f.q) chips.push({ kind: "q", val: "", label: "关键词：" + f.q });
  const af = $("active-filters");
  af.hidden = chips.length === 0;
  af.innerHTML = chips.map((c) => `<span class="af-chip">${esc(c.label)}<button type="button" data-remove-af="${c.kind}" data-val="${esc(c.val)}" aria-label="移除筛选 ${esc(c.label)}">${icon("x", 11)}</button></span>`).join("") + '<button class="af-clear" type="button" data-action="clear-filters">清空全部筛选</button>';

  const instances = new Set(list.map((a) => a.raw.instance).filter(Boolean)).size;
  const lastPoll = state.dash?.last_poll || "--";
  $("alerts-sub").textContent = `当前窗口去重告警 ${state.wbAlerts.length} 条 · 当前筛选 ${list.length} 条 · 最近轮询 ${lastPoll}`;
  $("result-count").innerHTML = `找到 <b>${list.length}</b> 条告警 · 涉及 <b>${instances}</b> 个实例${f.cat !== "all" && list.length ? ` · 类别：${CATS[f.cat].name}` : ""}`;

  $("alert-list").innerHTML = list.map((a) => alertRowHTML(a, state, nowSec)).join("");
  $("alert-list-panel").hidden = list.length === 0;
  $("alert-empty").hidden = list.length !== 0;
  if (!list.length) {
    const hasFilters = chips.length > 0 || f.status !== "all";
    $("alert-empty-title").textContent = hasFilters ? "没有符合条件的告警" : "当前窗口没有告警数据";
    $("alert-empty-desc").textContent = hasFilters
      ? "当前筛选组合下无匹配结果，可放宽条件或清除筛选。"
      : state.config && !state.config.ak
        ? "尚未配置阿里云 AccessKey：请到「设置与通知」填写只读 RAM 子账号 AK/SK 并保存。"
        : "当前监控窗口内未拉取到告警，或数据源未启用。";
  }

  const search = $("alert-search") as HTMLInputElement;
  if (search.value !== f.q) search.value = f.q;
  ($("status-select") as HTMLSelectElement).value = f.status;
  ($("sort-select") as HTMLSelectElement).value = f.sort;
  $("nav-alert-count").textContent = String(state.wbAlerts.filter((a) => a.activeLike).length);

  const sheet = $("filter-sheet") as HTMLDialogElement;
  if (sheet.open) renderFilterSheet(state);
  if (state.drawerUid) updateDrawerPager(state, nowSec);
}

export function renderFilterSheet(state: WbState): void {
  const f = state.filters;
  const catBtns = (["all", ...CAT_ORDER] as Array<Category | "all">).map((c) =>
    `<button class="f-item" type="button" aria-checked="${f.cat === c}" data-fs-cat="${c}">${c === "all" ? "全部类别" : CATS[c].name}</button>`,
  ).join("");
  const sevBtns = (["P1", "P2", "P3", "P4", "ERR"] as SevGroup[]).map((k) =>
    `<button class="sev-btn ${k === "ERR" ? "p1" : k.toLowerCase()}" type="button" aria-pressed="${f.sevs.has(k)}" data-fs-sev="${k}" ${k === "ERR" ? 'style="--s:#ff7b72"' : ""}>${k === "ERR" ? "规则报错" : k}</button>`,
  ).join("");
  const srcBtns = (["all", "arms", "cms", "sls"] as const).map((s) =>
    `<button class="f-item" type="button" aria-checked="${f.source === s}" data-fs-source="${s}">${s === "all" ? "全部来源" : s.toUpperCase()}</button>`,
  ).join("");
  const stBtns = ([["all", "全部状态"], ["firing", "触发中"], ["resolved", "已恢复"], ["silenced", "已静默"]] as const).map(([v, l]) =>
    `<button class="f-item" type="button" aria-checked="${f.status === v}" data-fs-status="${v}">${l}</button>`,
  ).join("");
  $("filter-sheet-body").innerHTML = `<div class="f-group"><h4 class="f-title">资源类别</h4><div class="chip-grid">${catBtns}</div></div>
    <div class="f-group"><h4 class="f-title">严重等级（可多选）</h4><div class="sev-filter" style="padding:0">${sevBtns}</div></div>
    <div class="f-group"><h4 class="f-title">数据来源</h4><div class="chip-grid">${srcBtns}</div></div>
    <div class="f-group"><h4 class="f-title">状态</h4><div class="chip-grid">${stBtns}</div></div>`;
}

export function openDrawer(state: WbState, uid: string, trigger?: HTMLElement | null): void {
  const a = state.wbAlerts.find((x) => x.uid === uid);
  if (!a) return;
  const dlg = $("drawer") as HTMLDialogElement;
  if (!dlg.open && trigger) state.lastFocusAlertUid = trigger.getAttribute("data-alert-uid");
  state.drawerUid = uid;
  renderDrawerContent(state);
  if (!dlg.open) dlg.showModal();
  const closeBtn = $("drawer-close");
  if (closeBtn && trigger) closeBtn.focus();
}

export function closeDrawer(state: WbState): void {
  const dlg = $("drawer") as HTMLDialogElement;
  if (dlg.open) dlg.close();
  state.drawerUid = null;
  const back = state.lastFocusAlertUid
    ? document.querySelector<HTMLElement>(`[data-alert-uid="${CSS.escape(state.lastFocusAlertUid)}"]`)
    : null;
  state.lastFocusAlertUid = null;
  if (back) back.focus();
}

function updateDrawerPager(state: WbState, nowSec: number): void {
  const list = getFilteredList(state, nowSec);
  const idx = list.findIndex((a) => a.uid === state.drawerUid);
  const has = idx >= 0;
  $("drawer-pos").textContent = has ? `${idx + 1} / ${list.length}` : "";
  const prev = $("drawer-prev") as HTMLButtonElement;
  const next = $("drawer-next") as HTMLButtonElement;
  prev.disabled = !has || idx <= 0;
  next.disabled = !has || idx >= list.length - 1;
}

export function stepDrawer(state: WbState, delta: number, nowSec: number): void {
  const list = getFilteredList(state, nowSec);
  const idx = list.findIndex((a) => a.uid === state.drawerUid);
  const next = idx + delta;
  if (idx < 0 || next < 0 || next >= list.length) return;
  state.drawerUid = list[next].uid;
  renderDrawerContent(state);
  const activeId = document.activeElement ? (document.activeElement as HTMLElement).id : "";
  const restore = activeId ? document.getElementById(activeId) : null;
  if (restore) restore.focus();
}

export function renderDrawerContent(state: WbState): void {
  const a = state.wbAlerts.find((x) => x.uid === state.drawerUid);
  if (!a) return;
  const catMeta = CATS[a.category];
  $("drawer-sev").innerHTML = sevBadge(a);
  $("drawer-id").textContent = a.uid.length > 24 ? a.uid.slice(0, 22) + "…" : a.uid;
  $("drawer-id").setAttribute("title", a.uid);
  $("drawer-title").textContent = a.raw.title;
  $("drawer-sub").innerHTML = `<span class="cat-tag" style="--c:${catMeta.color}"><i></i>${catMeta.name}</span><span class="od-truncate">${esc(a.instanceText)}</span><span class="dotsep">·</span><span>${esc(a.sourceUpper)}</span><span class="dotsep">·</span><span>${esc(a.statusLabel)}</span>`;

  const detail = (a.raw.detail || "").trim();
  let gaugeHTML = "";
  if (a.reading) {
    const max = Math.max(a.reading.num, a.reading.thr, 1) * 1.14;
    const fill = clamp((a.reading.num / max) * 100, 4, 100);
    const thr = clamp((a.reading.thr / max) * 100, 0, 100);
    gaugeHTML = `<div class="value-gauge">
      <div class="gauge-head"><b>${esc(a.reading.valueText)}</b><span>阈值 ${esc(a.reading.thresholdText)}</span></div>
      <div class="gauge-track" role="img" aria-label="当前值 ${esc(a.reading.valueText)}，阈值 ${esc(a.reading.thresholdText)}">
        <div class="gauge-fill" style="width:${fill}%"></div>
        <div class="gauge-thresh" style="left:${thr}%" title="阈值 ${esc(a.reading.thresholdText)}"></div>
      </div>
      <div class="gauge-legend"><span><i class="lg-fill"></i>当前值 ${esc(a.reading.valueText)}</span><span><i class="lg-tick"></i>阈值线 ${esc(a.reading.thresholdText)}</span></div>
      ${detail ? `<p style="margin:10px 0 0;font-size:12px;color:var(--ink-2);line-height:1.6">${esc(detail)}</p>` : ""}
    </div>`;
  } else {
    gaugeHTML = `<div class="value-gauge">
      <div class="gauge-head"><b style="font-size:18px">${esc(a.valueText || a.statusLabel)}</b><span>${esc(a.statusLabel)}</span></div>
      <p style="margin:8px 0 0;font-size:12px;color:var(--ink-2);line-height:1.65">${esc(detail || "源侧未提供数值详情，可在下方交给 Agent 查询原始规则与指标。")}</p>
    </div>`;
  }

  const srcLabel = a.raw.source === "arms"
    ? "ARMS 应用监控"
    : a.raw.source === "cms"
      ? "CMS 云监控"
      : "SLS 告警中心";
  const nowSec = Math.floor(Date.now() / 1000);
  const minutes = Math.max(0, (nowSec - a.raw.ts) / 60);
  const ruleHtml = esc(a.raw.title).replace(/([._])/g, "$1<wbr>");

  const related = state.wbAlerts
    .filter((x) => x.uid !== a.uid && (x.category === a.category || (x.raw.instance && x.raw.instance === a.raw.instance)))
    .slice(0, 4);

  const lastPoll = state.dash?.last_poll || "--:--:--";
  $("drawer-body").innerHTML = `
    <section>
      <h3 class="section-title">${a.reading ? "当前值（来自告警描述解析）" : "当前状态与原始描述"}</h3>
      ${gaugeHTML}
    </section>
    <section>
      <h3 class="section-title">基本信息</h3>
      <div class="kv-grid">
        <div class="kv"><span class="kv-k">告警名称 / 规则</span><span class="kv-v rule-name">${ruleHtml}</span></div>
        <div class="kv"><span class="kv-k">实例 / 对象</span><span class="kv-v num" style="overflow-wrap:anywhere">${esc(a.instanceText)}</span></div>
        <div class="kv"><span class="kv-k">数据源</span><span class="kv-v">${srcLabel}</span></div>
        <div class="kv"><span class="kv-k">${a.ruleError ? "统计窗口" : "已持续（自最近触发）"}</span><span class="kv-v num">${a.ruleError ? "近 15 分钟" : durText(minutes)}</span></div>
        <div class="kv"><span class="kv-k">最近触发时间</span><span class="kv-v num" style="font-size:11px">${esc(a.tsText)}</span></div>
        <div class="kv"><span class="kv-k">源侧等级</span><span class="kv-v num">${esc(a.raw.severity)}</span></div>
      </div>
    </section>
    <section>
      <h3 class="section-title">观测时间</h3>
      <ol class="timeline">
        <li class="tl-item" style="--tc:var(--p2)"><span class="tl-time">${esc(fmtTimeShort(a.raw.ts))}</span><span class="tl-text">源侧记录的最近触发时间</span></li>
        <li class="tl-item" style="--tc:var(--ink-3)"><span class="tl-time">${esc(lastPoll.slice(0, 5))}</span><span class="tl-text">最近一次监控轮询：状态为「${esc(a.statusLabel)}」</span></li>
      </ol>
    </section>
    <section>
      <h3 class="section-title">相关告警</h3>
      <div class="related">
        ${related.length ? related.map((r) => `<button class="related-item" type="button" data-related-uid="${esc(r.uid)}">${sevBadge(r)}<span class="t od-truncate">${esc(r.raw.title)}</span><span class="alert-dur" style="margin-left:auto">${esc(r.sourceUpper)}</span></button>`).join("") : '<span style="font-size:12px;color:var(--ink-3)">暂无同类或同实例的其他告警</span>'}
      </div>
    </section>
  `;

  const nowSec2 = Math.floor(Date.now() / 1000);
  updateDrawerPager(state, nowSec2);
  updateMuteButton(state, nowSec2);
}

export function updateMuteButton(state: WbState, nowSec: number): void {
  const b = $("drawer-mute");
  const muted = state.drawerUid ? (state.mutedUntil[state.drawerUid] || 0) > nowSec : false;
  b.textContent = muted ? "取消静音" : "静音 1h";
  b.title = "仅在工作台列表内沉底并置灰，不影响系统级阈值通知";
}
