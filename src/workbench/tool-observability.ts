import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { esc } from "./model";

interface ParamProp {
  type?: string;
  description?: string;
}

interface UpstreamItem {
  product: string;
  version: string;
  action: string;
  style: string;
  method: string;
  param_count: number;
  description_zh: string;
  meta_source: string;
}

interface ToolCatalogItem {
  name: string;
  description: string;
  parameters: {
    properties?: Record<string, ParamProp>;
    required?: string[];
  };
  category: string;
  access: string;
  access_label: string;
  try_allowed: boolean;
  example_args: Record<string, unknown>;
  upstream: UpstreamItem[];
  impl_note: string;
}

interface CatalogSummary {
  agent_tools: number;
  try_allowed_tools: number;
  builtin_products: number;
  builtin_apis: number;
  local_canonical_dir: string | null;
  local_canonical_products: number;
  local_canonical_versions: number;
}

interface ToolStatItem {
  calls: number;
  success: number;
  error: number;
  avg_ms: number;
  last_ts: number;
  last_error: string;
}

interface RecentRecord {
  id: string;
  ts: number;
  tool: string;
  ok: boolean;
  duration_ms: number;
  args_preview: string;
  output_preview: string;
}

interface ObsSnapshot {
  total_calls: number;
  total_success: number;
  total_error: number;
  success_rate: number;
  avg_ms: number;
  per_tool: Record<string, ToolStatItem>;
  recent: RecentRecord[];
}

interface MetaSearchItem {
  product: string;
  version: string;
  action: string;
  description_zh: string;
  api_style: string;
  meta_source: string;
  deprecated?: boolean;
}

interface Hooks {
  switchToOps: () => void;
  toast: (msg: string) => void;
}

let initialized = false;
let tauriMode = false;
let hooksRef: Hooks | null = null;
interface WhitelistConfig {
  mode: string;
  allowed_products: string[];
  allowed_apis: string[];
  session_approved: string[];
}
let wlState: WhitelistConfig | null = null;
let wlSelectedProducts = new Set<string>();
let wlApiList: string[] = [];

let catalog: ToolCatalogItem[] = [];
let summary: CatalogSummary | null = null;
let recentRecords: RecentRecord[] = [];
let refreshTimer: ReturnType<typeof setInterval> | null = null;
let lastStatFetchAt = 0;

// Dialog state
let dialogMode: "detail" | "try" = "detail";
let dialogProduct = "";
let dialogVersion = "";
let dialogAction = "";

const byId = (id: string): HTMLElement | null => document.getElementById(id);

export function registerToolObservability(opts: { isTauri: boolean; switchToOps: () => void; toast: (msg: string) => void }): void {
  if (initialized) return;
  initialized = true;
  tauriMode = opts.isTauri;
  hooksRef = opts;
  ensureDom();
  bindEvents();

  if (tauriMode) {
    listen("agent-tool-observed", () => {
      // Throttle stat refresh on live event bursts (update stat badges only, never form DOM)
      const now = Date.now();
      if (now - lastStatFetchAt > 600) {
        lastStatFetchAt = now;
        refreshStatsOnly().catch(() => {});
      }
    }).catch(() => {});
  }
}

export function renderToolsObsView(): void {
  ensureDom();
  if (refreshTimer === null) {
    refreshTimer = setInterval(() => {
      const view = byId("view-tools");
      if (view && !view.hidden) {
        refreshStatsOnly().catch(() => {});
      }
    }, 4000);
  }

  if (!tauriMode) {
    loadMockData();
    renderCatalogCards();
    refreshStatsOnly().catch(() => {});
    return;
  }

  if (catalog.length === 0) {
    invoke<{ tools: ToolCatalogItem[]; summary: CatalogSummary }>("agent_tool_catalog")
      .then((res) => {
        catalog = res.tools || [];
        summary = res.summary;
        renderCatalogCards();
        renderSummaryLine();
      })
      .catch((e) => {
        const box = byId("obs-tool-list");
        if (box) box.innerHTML = `<div class="obs-err">加载工具目录失败：${esc(String(e))}</div>`;
      });
  } else {
    renderCatalogCards();
    renderSummaryLine();
  }
  refreshStatsOnly().catch(() => {});
  loadWhitelist().then(() => { renderWhitelistPanel(); }).catch(() => {});
  runMetaSearch().catch(() => {});
}

function loadMockData(): void {
  if (catalog.length) return;
  catalog = [
    {
      name: "search_alerts", description: "跨 ARMS/CMS/SLS 搜索告警事件（预览示例）", parameters: { properties: { source: { type: "string", description: "all | arms | cms | sls" } } },
      category: "告警搜索", access: "readonly_cloud", access_label: "只读云查询", try_allowed: true, example_args: { source: "all", limit: 5 },
      upstream: [{ product: "arms", version: "2019-08-08", action: "ListAlertEvents", style: "RPC", method: "POST", param_count: 12, description_zh: "查询ARMS告警事件", meta_source: "local_canonical" }], impl_note: "预览模式示例",
    },
    {
      name: "execute_runbook", description: "执行固定 Runbook（预览示例）", parameters: { properties: { runbook_id: { type: "string" } }, required: ["runbook_id"] },
      category: "Runbook 运维", access: "controlled_write", access_label: "受控运维写操作", try_allowed: false, example_args: {},
      upstream: [{ product: "cs", version: "2015-12-15", action: "DescribeClusterUserKubeconfig", style: "ROA", method: "GET", param_count: 3, description_zh: "获取临时 kubeconfig", meta_source: "code_mapping" }], impl_note: "写操作需到快捷运维页确认",
    },
  ];
  summary = { agent_tools: 17, try_allowed_tools: 14, builtin_products: 13, builtin_apis: 712, local_canonical_dir: "E:\\git\\aliyun-openapi-meta\\canonical", local_canonical_products: 366, local_canonical_versions: 680 };
}

function ensureDom(): void {
  const view = byId("view-tools");
  if (view && !view.dataset.ready) {
    view.dataset.ready = "1";
    view.innerHTML = `
      <div class="view-head">
        <div>
          <h1 class="view-title">工具与元数据观测</h1>
          <p class="view-sub">Agent 阿里云工具清单 · 底层接口 canonical 元数据对照 · 实时调用统计与只读试跑</p>
        </div>
        <span class="spacer"></span>
        <button class="btn sm" type="button" id="obs-clear-stats">清空观测统计</button>
      </div>
      <div class="view-scroll">
        <div class="obs-kpi-grid" id="obs-kpis">
          <div class="obs-kpi"><small>Agent 注册工具数</small><b class="num" id="obs-kpi-tools">--</b><span class="hint-text" id="obs-kpi-tools-sub">--</span></div>
          <div class="obs-kpi"><small>元数据只读接口覆盖</small><b class="num" id="obs-kpi-meta">--</b><span class="hint-text" id="obs-kpi-meta-sub">--</span></div>
          <div class="obs-kpi"><small>累计工具调用 / 成功率</small><b class="num" id="obs-kpi-calls">--</b><span class="hint-text" id="obs-kpi-rate">--</span></div>
          <div class="obs-kpi"><small>平均执行耗时</small><b class="num" id="obs-kpi-avg">--</b><span class="hint-text" id="obs-kpi-local">--</span></div>
        </div>

        <section class="panel" id="obs-wl-panel" style="margin-bottom:16px" aria-label="元数据调用白名单">
          <div class="panel-head">
            <h2 class="panel-title">元数据接口白名单（管控 search_api_meta / call_aliyun_api）</h2>
            <span class="spacer"></span>
            <div class="seg" role="group" aria-label="白名单模式">
              <button type="button" id="wl-mode-whitelist" aria-pressed="true">白名单模式（推荐）</button>
              <button type="button" id="wl-mode-open" aria-pressed="false">宽松模式（全部只读自动放行）</button>
            </div>
          </div>
          <div class="panel-body">
            <div id="wl-config-body">
              <p class="hint-text" style="margin:0 0 8px">白名单内的只读接口 Agent 直接调用；白名单外的接口调用时会在界面弹出实时审批卡片（可选仅本次/本会话/永久批准）。白名单外接口默认不在搜索结果中出现（Agent 传 scope='all' 可搜到并发起申请）。</p>
              <div class="field-col" style="margin-bottom:8px">
                <label>按产品放行（点击切换选中，或输入新产品目录名回车添加，如 polardb / nas / dts）</label>
                <div id="wl-prod-chips" class="rb-chips" style="margin-top:4px"></div>
                <input type="text" id="wl-new-prod" placeholder="输入产品目录名后回车添加（如 polardb）" style="max-width:320px;margin-top:4px">
              </div>
              <div class="field-col" style="margin-bottom:8px">
                <label>按精确接口放行（格式 product/Action，点击 × 移除）</label>
                <div id="wl-api-chips" class="rb-chips" style="margin-top:4px"></div>
                <input type="text" id="wl-new-api" placeholder="输入 product/Action 后回车添加（如 rds/DescribeDBInstances）" style="max-width:380px;margin-top:4px">
              </div>
              <div style="display:flex;gap:8px;align-items:center;margin-top:8px;flex-wrap:wrap">
                <button class="btn primary sm" type="button" id="wl-save-btn">保存白名单设置</button>
                <button class="btn sm" type="button" id="wl-clear-session-btn">清空会话临时批准</button>
                <span class="hint-text" id="wl-msg" style="margin:0"></span>
              </div>
              <div class="hint-text" id="wl-session-info" style="margin-top:6px"></div>
            </div>
            <div class="hint-text" id="wl-open-note" hidden>当前为宽松模式：所有满足只读规则的 RPC 接口都可直接搜索和调用（仍受严格只读与 .aliyuncs.com 域名校验保护）。</div>
          </div>
        </section>

        <section class="panel" style="margin-bottom:16px" aria-label="工具目录与统计">
          <div class="panel-head">
            <h2 class="panel-title">工具清单与元数据对照</h2>
            <span class="spacer"></span>
            <span class="hint-text" style="margin:0">实时统计仅更新角标，不打断正在输入的参数</span>
          </div>
          <div class="panel-body">
            <div class="obs-filter-bar">
              <input type="text" id="obs-filter-q" placeholder="按工具名、说明或阿里云接口名筛选（如 ECI / ListAlertEvents / metrics）…" style="flex:1;min-width:220px">
              <select id="obs-filter-cat" style="min-width:130px"><option value="">全部分类</option></select>
              <select id="obs-filter-access" style="min-width:130px">
                <option value="">全部权限类型</option>
                <option value="try">仅只读可试跑</option>
                <option value="write">受控写 / 本机写</option>
              </select>
            </div>
            <div id="obs-tool-list" class="obs-tool-list"></div>
          </div>
        </section>

        <div class="obs-two-col">
          <section class="panel" aria-label="实时调用流水">
            <div class="panel-head"><h2 class="panel-title">实时工具调用流水</h2><span class="spacer"></span><span class="panel-sub">Agent 每次工具调用后自动刷新（已脱敏）</span></div>
            <div class="panel-body">
              <div id="obs-recent-list" class="obs-recent-list"></div>
            </div>
          </section>

          <section class="panel" aria-label="元数据接口库">
            <div class="panel-head"><h2 class="panel-title">OpenAPI 元数据接口库</h2><span class="spacer"></span><span class="panel-sub" id="obs-meta-source-hint">本地 canonical + 内置包</span></div>
            <div class="panel-body">
              <div class="obs-filter-bar" style="margin-bottom:8px">
                <input type="text" id="obs-meta-q" placeholder="搜索接口：如 RDS 实例、VPC 交换机、DescribeMetricList…" style="flex:1;min-width:160px">
                <input type="text" id="obs-meta-prod" placeholder="产品(可选) ecs/eci" style="width:110px">
                <button class="btn sm primary" type="button" id="obs-meta-search-btn">搜索</button>
              </div>
              <div class="obs-hot-tags" id="obs-hot-tags">
                <button class="rb-chip" type="button" data-meta-hot="ECS 实例">ECS 实例</button>
                <button class="rb-chip" type="button" data-meta-hot="RDS 实例">RDS 实例</button>
                <button class="rb-chip" type="button" data-meta-hot="ECI 实例">ECI 实例</button>
                <button class="rb-chip" type="button" data-meta-hot="VPC 交换机">VPC 交换机</button>
                <button class="rb-chip" type="button" data-meta-hot="SLB 负载均衡">SLB 负载均衡</button>
              </div>
              <div id="obs-meta-results" class="obs-meta-results"></div>
            </div>
          </section>
        </div>
      </div>
    `;
  }

  const dlg = byId("obs-meta-dialog") as HTMLDialogElement | null;
  if (dlg && !dlg.dataset.ready) {
    dlg.dataset.ready = "1";
    dlg.innerHTML = `
      <div class="d-dialog-head">
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
          <h3 id="obs-meta-dlg-title" style="margin:0;font-family:ui-monospace,Consolas,monospace">接口元数据</h3>
          <span class="rb-risk-pill" id="obs-meta-dlg-badge"></span>
        </div>
        <button class="icon-btn" type="button" id="obs-meta-dlg-close" aria-label="关闭">✕</button>
      </div>
      <div class="d-dialog-body">
        <p class="hint-text" id="obs-meta-dlg-desc" style="margin:0 0 8px;font-size:12.5px;color:var(--ink-2)"></p>
        <div id="obs-meta-dlg-params"></div>
        <div id="obs-try-section" hidden>
          <div style="margin-top:12px"><b style="font-size:12.5px">在线只读试调参数（已按元数据预填模板，可修改）：</b></div>
          <textarea id="obs-try-params" rows="6" style="width:100%;margin-top:6px;font-family:ui-monospace,Consolas,monospace;font-size:12px"></textarea>
          <div style="margin-top:8px;display:flex;gap:8px;align-items:center">
            <button class="btn primary sm" type="button" id="obs-try-run-btn">执行只读调用</button>
            <span class="hint-text" id="obs-try-msg" style="margin:0"></span>
          </div>
          <pre id="obs-try-result" class="obs-result-pre" hidden></pre>
        </div>
      </div>
      <div class="d-dialog-foot">
        <button class="btn" type="button" id="obs-meta-dlg-close2">关闭</button>
      </div>
    `;
  }
}

function renderSummaryLine(): void {
  if (!summary) return;
  const setText = (id: string, t: string) => { const el = byId(id); if (el) el.textContent = t; };
  setText("obs-kpi-tools", String(summary.agent_tools));
  setText("obs-kpi-tools-sub", `${summary.try_allowed_tools} 个支持在线只读试跑`);
  setText("obs-kpi-meta", `${summary.builtin_apis} 接口`);
  setText("obs-kpi-meta-sub", `内置 ${summary.builtin_products} 产品` + (summary.local_canonical_products ? ` + 本地 ${summary.local_canonical_products} 产品` : ""));
  const hint = byId("obs-meta-source-hint");
  if (hint) {
    hint.textContent = summary.local_canonical_dir
      ? `本地 canonical：${summary.local_canonical_dir}（${summary.local_canonical_products} 产品 / ${summary.local_canonical_versions} 版本）`
      : "未检测到本地 canonical 目录，使用内置只读包";
  }
  // Populate category filter
  const catSel = byId("obs-filter-cat") as HTMLSelectElement | null;
  if (catSel && catSel.options.length <= 1) {
    const cats = Array.from(new Set(catalog.map((t) => t.category)));
    for (const c of cats) {
      const opt = document.createElement("option");
      opt.value = c;
      opt.textContent = c;
      catSel.appendChild(opt);
    }
  }
}

function renderCatalogCards(): void {
  const box = byId("obs-tool-list");
  if (!box) return;
  box.innerHTML = catalog.map((t, idx) => {
    const accessCls = t.access === "controlled_write" || t.access === "local_write" ? "write" : (t.access === "meta_query" ? "meta" : "ro");
    const upstreamTags = t.upstream.map((u) => `<span class="obs-up-tag">${esc(u.product)}:${esc(u.action)}</span>`).join("");
    return `<div class="obs-tool-card" data-obs-card="${esc(t.name)}" data-idx="${idx}">
      <div class="obs-tool-head" data-obs-toggle="${idx}" style="cursor:pointer">
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
          <span class="obs-tool-name">${esc(t.name)}</span>
          <span class="rb-chip">${esc(t.category)}</span>
          <span class="obs-access-pill ${accessCls}">${esc(t.access_label)}</span>
          ${t.try_allowed ? "" : '<button class="btn sm" type="button" data-goto="ops" style="margin-left:4px">去快捷运维</button>'}
        </div>
        <div class="obs-stat-badges">
          <span data-obs-calls="${esc(t.name)}" class="obs-badge">调用 0</span>
          <span data-obs-rate="${esc(t.name)}" class="obs-badge">成功率 --</span>
          <span data-obs-avg="${esc(t.name)}" class="obs-badge">均耗时 --</span>
          <button class="btn sm" type="button" data-obs-toggle="${idx}">参数与详情 ▾</button>
        </div>
      </div>
      <div class="obs-tool-desc">${esc(t.description)}</div>
      ${upstreamTags ? `<div class="obs-up-row"><small class="hint-text">底层云接口：</small>${upstreamTags}</div>` : `<div class="obs-up-row"><small class="hint-text">${t.name === "call_aliyun_api" ? "动态调用元数据指定的任意只读接口" : "本地执行，不直接请求云接口"}</small></div>`}
      <div class="obs-tool-body" id="obs-body-${idx}" hidden></div>
    </div>`;
  }).join("");
  applyToolFilter();
}

function applyToolFilter(): void {
  const q = ((byId("obs-filter-q") as HTMLInputElement | null)?.value || "").trim().toLowerCase();
  const cat = (byId("obs-filter-cat") as HTMLSelectElement | null)?.value || "";
  const acc = (byId("obs-filter-access") as HTMLSelectElement | null)?.value || "";
  document.querySelectorAll<HTMLElement>(".obs-tool-card").forEach((card) => {
    const idx = Number(card.getAttribute("data-idx") || "0");
    const t = catalog[idx];
    if (!t) return;
    let show = true;
    if (cat && t.category !== cat) show = false;
    if (acc === "try" && !t.try_allowed) show = false;
    if (acc === "write" && t.try_allowed) show = false;
    if (q) {
      const upNames = t.upstream.map((u) => `${u.product} ${u.action} ${u.description_zh}`).join(" ").toLowerCase();
      const hay = `${t.name} ${t.description} ${upNames}`.toLowerCase();
      if (!hay.includes(q)) show = false;
    }
    card.style.display = show ? "" : "none";
  });
}

function renderToolBody(idx: number): void {
  const body = byId(`obs-body-${idx}`);
  const t = catalog[idx];
  if (!body || !t || body.dataset.loaded) return;
  body.dataset.loaded = "1";

  const props = t.parameters?.properties || {};
  const reqSet = new Set(t.parameters?.required || []);
  const paramRows = Object.entries(props).map(([k, p]) => {
    const isReq = reqSet.has(k);
    return `<tr><td style="font-family:ui-monospace,monospace">${esc(k)}</td><td>${esc(p.type || "string")}</td><td>${isReq ? '<span style="color:var(--p1)">必填</span>' : "可选"}</td><td>${esc((p.description || "").slice(0, 160))}</td></tr>`;
  }).join("");

  const upstreamDetail = t.upstream.map((u) => `
    <div class="obs-up-detail-row">
      <div>
        <b style="font-family:ui-monospace,monospace">${esc(u.product)} / ${esc(u.action)}</b>
        <span class="hint-text" style="margin-left:6px">${esc(u.version)} · ${esc(u.style)} · 参数 ${u.param_count} 个</span>
        <div style="font-size:12px;color:var(--ink-2);margin-top:2px">${esc(u.description_zh)}</div>
      </div>
      <button class="btn sm" type="button" data-meta-detail="${esc(u.product)}|${esc(u.version)}|${esc(u.action)}">元数据参数</button>
    </div>
  `).join("");

  body.innerHTML = `
    <div style="font-size:12px;color:var(--ink-3);margin-bottom:8px">实现机制：${esc(t.impl_note || "—")}</div>
    ${t.upstream.length ? `<div style="margin-bottom:10px"><b style="font-size:12.5px">底层调用的阿里云接口（关联 canonical 元数据）：</b>${upstreamDetail}</div>` : ""}
    <div style="margin-bottom:10px">
      <b style="font-size:12.5px">工具入参 Schema：</b>
      ${paramRows ? `<div class="obs-table-wrap"><table class="obs-table"><thead><tr><th>参数名</th><th>类型</th><th>必填</th><th>说明</th></tr></thead><tbody>${paramRows}</tbody></table></div>` : '<div class="hint-text">无入参</div>'}
    </div>
    ${t.try_allowed ? `
      <div class="obs-try-box">
        <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:6px">
          <b style="font-size:12.5px">在线试运行（只读安全）</b>
          <button class="btn primary sm" type="button" data-try-btn="${idx}">执行试跑</button>
        </div>
        <textarea id="obs-try-input-${idx}" rows="4" style="width:100%;font-family:ui-monospace,Consolas,monospace;font-size:12px" placeholder="JSON 参数对象">${esc(JSON.stringify(t.example_args, null, 2))}</textarea>
        <pre id="obs-try-out-${idx}" class="obs-result-pre" hidden></pre>
      </div>
    ` : `<div class="rb-suggest-banner" style="margin-top:6px">该工具为${esc(t.access_label)}（写操作），为安全起见不提供页面内直接试运行。Runbook 请到「快捷运维」页执行，笔记写入请在 Agent 对话中触发。</div>`}
  `;
}


function isApiInWlLocal(product: string, action: string): boolean {
  if (!wlState) return true;
  if (wlState.mode === "open") return true;
  const pl = product.toLowerCase();
  if (wlSelectedProducts.has(pl)) return true;
  const target = pl + "/" + action.toLowerCase();
  if (wlApiList.some((a) => a.toLowerCase() === target)) return true;
  if (wlState.session_approved.some((a) => a.toLowerCase() === target)) return true;
  return false;
}

async function loadWhitelist(): Promise<void> {
  if (!tauriMode) {
    wlState = { mode: "whitelist", allowed_products: ["ecs", "eci", "rds"], allowed_apis: ["rds/DescribeDBInstances"], session_approved: [] };
    wlSelectedProducts = new Set(wlState.allowed_products);
    wlApiList = [...wlState.allowed_apis];
    renderWhitelistPanel();
    return;
  }
  const st = await invoke<WhitelistConfig>("openapi_whitelist_get");
  wlState = st;
  wlSelectedProducts = new Set(st.allowed_products.map((p) => p.toLowerCase()));
  wlApiList = [...st.allowed_apis];
}

function renderWhitelistPanel(): void {
  if (!wlState) return;
  const isOpen = wlState.mode === "open";
  const bw = byId("wl-mode-whitelist") as HTMLButtonElement | null;
  const bo = byId("wl-mode-open") as HTMLButtonElement | null;
  if (bw) bw.setAttribute("aria-pressed", String(!isOpen));
  if (bo) bo.setAttribute("aria-pressed", String(isOpen));
  const body = byId("wl-config-body");
  const note = byId("wl-open-note");
  if (body) body.hidden = isOpen;
  if (note) note.hidden = !isOpen;

  const baseProducts = Array.from(new Set(["ecs", "eci", "rds", "vpc", "cms", "slb", "alb", "r-kvstore", "amqp-open", "nas", "polardb", "dts", "arms", ...Array.from(wlSelectedProducts)]));
  const pc = byId("wl-prod-chips");
  if (pc) {
    pc.innerHTML = baseProducts.map((p) => {
      const on = wlSelectedProducts.has(p.toLowerCase());
      return `<button type="button" data-wl-prod="${esc(p)}" class="rb-chip" style="cursor:pointer;${on ? "background:rgba(94,166,255,.2);color:var(--accent)" : "opacity:.65"}">${on ? "✓ " : "+ "}${esc(p)}</button>`;
    }).join("");
  }

  const ac = byId("wl-api-chips");
  if (ac) {
    ac.innerHTML = wlApiList.length
      ? wlApiList.map((a, i) => `<span class="rb-chip" style="display:inline-flex;align-items:center;gap:5px">${esc(a)} <b style="cursor:pointer;color:var(--p1)" data-wl-rm-api="${i}">×</b></span>`).join("")
      : '<span class="hint-text" style="margin:0">暂无精确接口（可输入添加，或在下方元数据搜索结果里一键加入）</span>';
  }

  const msg = byId("wl-msg");
  if (msg) msg.textContent = isOpen ? "" : "当前为白名单模式";
  const sInfo = byId("wl-session-info");
  if (sInfo) sInfo.textContent = wlState.session_approved.length ? "本会话临时批准的接口：" + wlState.session_approved.join(", ") : "";
}

async function saveWhitelist(): Promise<void> {
  if (!wlState || !tauriMode) { renderWhitelistPanel(); return; }
  const msg = byId("wl-msg");
  try {
    const st = await invoke<WhitelistConfig>("openapi_whitelist_set", {
      mode: wlState.mode,
      allowedProducts: Array.from(wlSelectedProducts),
      allowedApis: wlApiList,
    });
    wlState = st;
    wlSelectedProducts = new Set(st.allowed_products);
    wlApiList = [...st.allowed_apis];
    renderWhitelistPanel();
    if (msg) msg.textContent = "已保存并立即生效 ✓";
    runMetaSearch().catch(() => {});
  } catch (e) {
    if (msg) msg.textContent = String(e);
  }
}

async function refreshStatsOnly(): Promise<void> {
  if (!tauriMode) return;
  try {
    const snap = await invoke<ObsSnapshot>("agent_tool_obs");
    recentRecords = snap.recent || [];
    const setText = (id: string, t: string) => { const el = byId(id); if (el) el.textContent = t; };
    setText("obs-kpi-calls", `${snap.total_calls} 次`);
    setText("obs-kpi-rate", `成功率 ${snap.success_rate}%（失败 ${snap.total_error} 次）`);
    setText("obs-kpi-avg", `${snap.avg_ms} ms`);
    const localSub = summary?.local_canonical_dir ? "本地 canonical 已挂载" : "纯内置离线包运行";
    setText("obs-kpi-local", localSub);

    // Update badges in-place WITHOUT touching form DOM
    for (const t of catalog) {
      const st = snap.per_tool[t.name];
      const cEl = document.querySelector(`[data-obs-calls="${t.name}"]`);
      const rEl = document.querySelector(`[data-obs-rate="${t.name}"]`);
      const aEl = document.querySelector(`[data-obs-avg="${t.name}"]`);
      if (st) {
        if (cEl) cEl.textContent = `调用 ${st.calls}`;
        if (rEl) {
          const rate = st.calls > 0 ? Math.round((st.success / st.calls) * 100) : 100;
          rEl.textContent = `成功率 ${rate}%`;
          rEl.className = "obs-badge " + (st.error > 0 ? "warn" : "ok");
          rEl.setAttribute("title", st.last_error || "");
        }
        if (aEl) aEl.textContent = `均耗时 ${st.avg_ms}ms`;
      }
    }
    renderRecentList();
  } catch {
    // ignore transient polling errors
  }
}

function renderRecentList(): void {
  const box = byId("obs-recent-list");
  if (!box) return;
  if (!recentRecords.length) {
    box.innerHTML = `<div class="hint-text" style="padding:8px 0">暂无调用记录。在「助手」里让 Agent 执行任务，或在左侧任意只读工具点「试运行」，调用流水会实时出现在这里。</div>`;
    return;
  }
  box.innerHTML = recentRecords.slice(0, 80).map((r) => {
    const time = new Date(r.ts * 1000).toTimeString().slice(0, 8);
    const cls = r.ok ? "ok" : "err";
    return `<div class="obs-rec-row ${cls}">
      <div class="obs-rec-top">
        <span class="obs-rec-time">${esc(time)}</span>
        <span class="obs-rec-tool">${esc(r.tool)}</span>
        <span class="obs-rec-status ${cls}">${r.ok ? "成功" : "失败"}</span>
        <span class="obs-rec-ms num">${r.duration_ms} ms</span>
      </div>
      <div class="obs-rec-io" title="${esc(r.args_preview)}"><b>入参</b> ${esc(r.args_preview.slice(0, 150))}</div>
      <div class="obs-rec-io ${r.ok ? "" : "err-text"}" title="${esc(r.output_preview)}"><b>结果</b> ${esc(r.output_preview.slice(0, 180))}</div>
    </div>`;
  }).join("");
}

async function runMetaSearch(): Promise<void> {
  const q = (byId("obs-meta-q") as HTMLInputElement | null)?.value || "";
  const prod = (byId("obs-meta-prod") as HTMLInputElement | null)?.value || "";
  const box = byId("obs-meta-results");
  if (!box) return;
  if (!tauriMode) {
    box.innerHTML = '<div class="hint-text">预览模式下不连接真实元数据目录。</div>';
    return;
  }
  box.innerHTML = '<div class="hint-text">正在检索元数据…</div>';
  try {
    const res = await invoke<{ count: number; total: number; items: MetaSearchItem[] }>("agent_meta_search", {
      query: q, product: prod || null, limit: 25,
    });
    if (!res.items.length) {
      box.innerHTML = '<div class="hint-text">未搜到匹配的只读接口（可尝试英文接口名片段或指定产品如 rds / ecs / eci）。</div>';
      return;
    }
    box.innerHTML = `<div class="hint-text" style="margin-bottom:6px">命中 ${res.total} 个只读接口，展示前 ${res.count} 个</div>` + res.items.map((it) => {
      const key = `${it.product}|${it.version}|${it.action}`;
      const srcCls = it.meta_source === "local_canonical" ? "local" : "pack";
      const srcLabel = it.meta_source === "local_canonical" ? "本地 canonical" : "内置包";
      const inWl = isApiInWlLocal(it.product, it.action);
      return `<div class="obs-meta-item">
        <div class="obs-meta-item-top">
          <b style="font-family:ui-monospace,monospace;font-size:12.5px">${esc(it.action)}</b>
          <span class="obs-src-tag ${srcCls}">${srcLabel}</span>
          ${it.deprecated ? '<span class="obs-src-tag local">已废弃</span>' : ""}
        </div>
        <div class="obs-meta-item-desc">${esc(it.description_zh || it.product)}</div>
        <div class="obs-meta-item-foot">
          <span class="hint-text" style="margin:0">${esc(it.product)} · ${esc(it.version)} · ${esc(it.api_style)}</span>
          <div style="display:flex;gap:6px;flex-wrap:wrap">
            ${it.api_style === "RPC" && wlState?.mode !== "open" ? `<button class="btn sm" type="button" data-wl-toggle-api="${esc(it.product)}/${esc(it.action)}" style="${inWl ? "color:#4ade80" : "color:var(--accent)"}">${inWl ? "✓ 已放行" : "＋ 加白名单"}</button>` : ""}
            <button class="btn sm" type="button" data-meta-detail="${esc(key)}">参数</button>
            ${it.api_style === "RPC" ? `<button class="btn primary sm" type="button" data-meta-try="${esc(key)}">只读试调</button>` : ""}
          </div>
        </div>
      </div>`;
    }).join("");
  } catch (e) {
    box.innerHTML = `<div class="obs-err">元数据搜索失败：${esc(String(e))}</div>`;
  }
}

async function openMetaDialog(product: string, version: string, action: string, tryMode: boolean): Promise<void> {
  ensureDom();
  const dlg = byId("obs-meta-dialog") as HTMLDialogElement | null;
  if (!dlg) return;
  dialogMode = tryMode ? "try" : "detail";
  dialogProduct = product;
  dialogVersion = version;
  dialogAction = action;

  const title = byId("obs-meta-dlg-title");
  if (title) title.textContent = `${product} · ${action}`;
  const descEl = byId("obs-meta-dlg-desc");
  const paramsEl = byId("obs-meta-dlg-params");
  const trySec = byId("obs-try-section");
  const resultPre = byId("obs-try-result");
  if (trySec) trySec.hidden = !tryMode;
  if (resultPre) { resultPre.hidden = true; resultPre.textContent = ""; }

  try {
    let detail: Record<string, unknown> | null = null;
    if (tryMode) {
      // Use get_api_schema via agent_tool_try_run for RPC interfaces so example args & call_notes come along
      detail = await invoke<Record<string, unknown>>("agent_meta_upstream_detail", { product, version, action });
    } else {
      detail = await invoke<Record<string, unknown>>("agent_meta_upstream_detail", { product, version, action });
    }
    if (descEl) {
      descEl.textContent = `${detail.description_zh || ""}（${detail.version} · ${detail.api_style} · ${detail.http_method} · 共 ${detail.param_count_total ?? 0} 个参数 · 来源：${detail.meta_source === "local_canonical" ? "本地 canonical 文件" : "内置包"}）`;
    }
    const badge = byId("obs-meta-dlg-badge");
    if (badge) {
      badge.textContent = String(detail.api_style || "RPC");
      badge.className = "rb-risk-pill";
    }
    const params = Array.isArray(detail.parameters) ? (detail.parameters as Array<Record<string, unknown>>) : [];
    if (paramsEl) {
      paramsEl.innerHTML = `<div class="obs-table-wrap" style="max-height:230px;overflow-y:auto"><table class="obs-table">
        <thead><tr><th>参数名(raw_name)</th><th>类型/位置</th><th>必填</th><th>说明</th></tr></thead>
        <tbody>${params.map((p) => `<tr><td style="font-family:ui-monospace,monospace;font-size:11.5px">${esc(String(p.raw_name || p.name))}<br><small style="color:var(--ink-3)">${esc(String(p.name))}</small></td><td style="font-size:11.5px">${esc(String(p.type))}<br><small>${esc(String(p.location))}</small></td><td style="font-size:11.5px">${p.required ? "是" : "否"}</td><td style="font-size:11.5px">${esc(String(p.help || "").slice(0, 120))}</td></tr>`).join("")}</tbody>
      </table></div>`;
    }

    if (tryMode) {
      // Auto-build a sensible default params JSON template from schema examples and current region
      const cfg = await invoke<{ region: string }>("get_config");
      const template: Record<string, unknown> = {};
      for (const p of params) {
        const rn = String(p.raw_name || "");
        const req = Boolean(p.required);
        if (!req && rn !== "RegionId" && rn !== "Limit") continue;
        if (rn === "RegionId") { template[rn] = cfg.region || "cn-shanghai"; continue; }
        if (rn === "Limit" || rn === "PageSize" || rn === "PageNumber") {
          template[rn] = rn === "Limit" ? 5 : (rn === "PageSize" ? 10 : 1);
          continue;
        }
        if (p.example !== undefined) template[rn] = p.example;
        else template[rn] = `<填${rn}>`;
      }
      const ta = byId("obs-try-params") as HTMLTextAreaElement | null;
      if (ta) ta.value = JSON.stringify(template, null, 2);
      const msg = byId("obs-try-msg");
      if (msg) msg.textContent = "默认参数已按元数据示例预填，请核对示例值改为真实资源 ID 后再执行";
    }
    if (!dlg.open) dlg.showModal();
  } catch (e) {
    if (descEl) descEl.textContent = "加载元数据失败：" + String(e);
    if (!dlg.open) dlg.showModal();
  }
}

async function runMetaTryCall(): Promise<void> {
  const ta = byId("obs-try-params") as HTMLTextAreaElement | null;
  const out = byId("obs-try-result");
  const msg = byId("obs-try-msg");
  const btn = byId("obs-try-run-btn") as HTMLButtonElement | null;
  if (!ta || !out) return;
  let params: unknown;
  try {
    params = JSON.parse(ta.value.trim() || "{}");
  } catch {
    if (msg) msg.textContent = "参数不是合法 JSON，请检查";
    return;
  }
  if (btn) { btn.disabled = true; btn.textContent = "调用中…"; }
  if (msg) msg.textContent = `正在调用 ${dialogProduct}.${dialogAction}…`;
  try {
    const r = await invoke<{ ok: boolean; result: unknown }>("agent_tool_try_run", {
      toolName: "call_aliyun_api",
      args: { product: dialogProduct, action: dialogAction, params },
    });
    out.hidden = false;
    out.textContent = JSON.stringify(r.result, null, 2);
    if (msg) msg.textContent = r.ok ? "调用成功（已计入上方工具观测统计）" : "接口返回错误";
  } catch (e) {
    out.hidden = false;
    out.textContent = String(e);
    if (msg) msg.textContent = "调用失败";
  } finally {
    if (btn) { btn.disabled = false; btn.textContent = "执行只读调用"; }
    refreshStatsOnly().catch(() => {});
  }
}

async function runToolTry(idx: number): Promise<void> {
  const ta = byId(`obs-try-input-${idx}`) as HTMLTextAreaElement | null;
  const out = byId(`obs-try-out-${idx}`);
  const btn = document.querySelector<HTMLButtonElement>(`[data-try-btn="${idx}"]`);
  const t = catalog[idx];
  if (!ta || !out || !t) return;
  let args: unknown;
  try {
    args = JSON.parse(ta.value.trim() || "{}");
  } catch {
    out.hidden = false;
    out.textContent = "参数不是合法 JSON，请检查 JSON 格式";
    return;
  }
  if (!tauriMode) {
    out.hidden = false;
    out.textContent = "预览模式下不发起真实工具调用。";
    return;
  }
  if (btn) { btn.disabled = true; btn.textContent = "执行中…"; }
  try {
    const r = await invoke<{ ok: boolean; result: unknown }>("agent_tool_try_run", { toolName: t.name, args });
    out.hidden = false;
    out.textContent = (r.ok ? "✓ 成功\n" : "✗ 失败\n") + JSON.stringify(r.result, null, 2);
  } catch (e) {
    out.hidden = false;
    out.textContent = String(e);
  } finally {
    if (btn) { btn.disabled = false; btn.textContent = "执行试跑"; }
    refreshStatsOnly().catch(() => {});
  }
}

function bindEvents(): void {
  byId("obs-filter-q")?.addEventListener("input", applyToolFilter);
  byId("obs-filter-cat")?.addEventListener("change", applyToolFilter);
  byId("obs-filter-access")?.addEventListener("change", applyToolFilter);
  byId("obs-clear-stats")?.addEventListener("click", () => {
    if (tauriMode) invoke("agent_tool_obs_clear").then(() => refreshStatsOnly()).catch(() => {});
  });
  byId("obs-meta-search-btn")?.addEventListener("click", () => { runMetaSearch().catch(() => {}); });
  byId("obs-meta-q")?.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") runMetaSearch().catch(() => {});
  });
  byId("obs-meta-dlg-close")?.addEventListener("click", () => (byId("obs-meta-dialog") as HTMLDialogElement)?.close());
  byId("obs-meta-dlg-close2")?.addEventListener("click", () => (byId("obs-meta-dialog") as HTMLDialogElement)?.close());
  byId("obs-try-run-btn")?.addEventListener("click", () => { runMetaTryCall().catch(() => {}); });
  byId("wl-mode-whitelist")?.addEventListener("click", () => { if (wlState) { wlState.mode = "whitelist"; saveWhitelist().catch(() => {}); } });
  byId("wl-mode-open")?.addEventListener("click", () => { if (wlState) { wlState.mode = "open"; saveWhitelist().catch(() => {}); } });
  byId("wl-save-btn")?.addEventListener("click", () => { saveWhitelist().catch(() => {}); });
  byId("wl-clear-session-btn")?.addEventListener("click", () => {
    if (tauriMode) invoke<WhitelistConfig>("agent_session_approvals_clear").then((st) => { wlState = st; renderWhitelistPanel(); }).catch(() => {});
  });
  byId("wl-new-prod")?.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") {
      const el = ev.currentTarget as HTMLInputElement;
      const v = el.value.trim().toLowerCase();
      if (v && /^[a-z0-9-]+$/.test(v)) { wlSelectedProducts.add(v); el.value = ""; renderWhitelistPanel(); }
    }
  });
  byId("wl-new-api")?.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") {
      const el = ev.currentTarget as HTMLInputElement;
      const v = el.value.trim();
      if (v.includes("/")) { if (!wlApiList.some(x => x.toLowerCase() === v.toLowerCase())) wlApiList.push(v); el.value = ""; renderWhitelistPanel(); }
    }
  });
  document.addEventListener("click", (ev) => {
    const target = ev.target as HTMLElement | null;
    if (!target) return;
    const pBtn = target.closest<HTMLElement>("[data-wl-prod]");
    if (pBtn) {
      const p = (pBtn.getAttribute("data-wl-prod") || "").toLowerCase();
      if (wlSelectedProducts.has(p)) wlSelectedProducts.delete(p); else wlSelectedProducts.add(p);
      renderWhitelistPanel();
      return;
    }
    const rmBtn = target.closest<HTMLElement>("[data-wl-rm-api]");
    if (rmBtn) {
      const idx = Number(rmBtn.getAttribute("data-wl-rm-api"));
      if (Number.isInteger(idx) && idx >= 0 && idx < wlApiList.length) { wlApiList.splice(idx, 1); renderWhitelistPanel(); }
      return;
    }
    const togApi = target.closest<HTMLElement>("[data-wl-toggle-api]");
    if (togApi) {
      const val = togApi.getAttribute("data-wl-toggle-api") || "";
      const parts = val.split("/");
      if (parts.length === 2) {
        const [prod] = parts;
        const idx = wlApiList.findIndex(a => a.toLowerCase() === val.toLowerCase());
        if (idx >= 0) {
          wlApiList.splice(idx, 1);
        } else {
          if (wlSelectedProducts.has(prod.toLowerCase())) {
            hooksRef?.toast("该产品已整体放行（可在上方产品标签中取消整体放行）");
            return;
          }
          wlApiList.push(val);
        }
        saveWhitelist().catch(() => {});
      }
    }
  });


  document.addEventListener("click", (ev) => {
    const target = ev.target as HTMLElement | null;
    if (!target) return;
    const hot = target.closest<HTMLElement>("[data-meta-hot]");
    if (hot) {
      const q = hot.getAttribute("data-meta-hot") || "";
      const input = byId("obs-meta-q") as HTMLInputElement | null;
      if (input) input.value = q;
      runMetaSearch().catch(() => {});
      return;
    }
    const detailBtn = target.closest<HTMLElement>("[data-meta-detail]");
    if (detailBtn) {
      const key = detailBtn.getAttribute("data-meta-detail") || "";
      const [p, v, a] = key.split("|");
      if (p && v && a) openMetaDialog(p, v, a, false).catch(() => {});
      return;
    }
    const tryMetaBtn = target.closest<HTMLElement>("[data-meta-try]");
    if (tryMetaBtn) {
      const key = tryMetaBtn.getAttribute("data-meta-try") || "";
      const [p, v, a] = key.split("|");
      if (p && v && a) openMetaDialog(p, v, a, true).catch(() => {});
      return;
    }
    const toggleBtn = target.closest<HTMLElement>("[data-obs-toggle]");
    if (toggleBtn) {
      if (target.closest("button") && !target.closest("[data-obs-toggle]")) return;
      const idx = Number(toggleBtn.getAttribute("data-obs-toggle"));
      const body = byId(`obs-body-${idx}`);
      if (body) {
        if (body.hidden) {
          renderToolBody(idx);
          body.hidden = false;
        } else {
          body.hidden = true;
        }
      }
      return;
    }
    const tryBtn = target.closest<HTMLElement>("[data-try-btn]");
    if (tryBtn) {
      const idx = Number(tryBtn.getAttribute("data-try-btn"));
      runToolTry(idx).catch(() => {});
      return;
    }
  });
}