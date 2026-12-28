import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { esc } from "./model";

interface RunbookOption { value: string; label: string }
interface RunbookField {
  key: string;
  label: string;
  type: string;
  required?: boolean;
  default?: unknown;
  placeholder?: string;
  min?: number;
  max?: number;
  options?: RunbookOption[];
}
export interface RunbookItem {
  id: string;
  name: string;
  short_name: string;
  risk: string;
  risk_label: string;
  description: string;
  supports_auto: boolean;
  fields: RunbookField[];
}

interface AuthStatus {
  enabled: boolean;
  active: boolean;
  expired: boolean;
  expire_at: number;
  seconds_left: number;
  auto_ids: string[];
  auto_targets: string[];
  max_replicas: number;
  max_delta: number;
  cooldown_min: number;
}

interface RunbookStepEvent {
  exec_id?: string;
  status: string;
  step: string;
  message: string;
  ts?: number;
}

interface SuggestPayload {
  runbook_id: string;
  params: Record<string, unknown>;
  precheck: Record<string, unknown>;
  reason: string;
}

interface Hooks {
  switchToOps: () => void;
  toast: (msg: string) => void;
}

let initialized = false;
let tauriMode = false;
let hooksRef: Hooks | null = null;
let catalogCache: RunbookItem[] = [];
let currentRbId = "";
let currentExecId = "";
let lastPrecheckParamsKey = "";
let suggestReasonBanner = "";

const byId = (id: string): HTMLElement | null => document.getElementById(id);

export function registerOpsRunbooks(opts: { isTauri: boolean; switchToOps: () => void; toast: (msg: string) => void }): void {
  if (initialized) return;
  initialized = true;
  tauriMode = opts.isTauri;
  hooksRef = opts;
  ensureDom();
  bindEvents();

  if (tauriMode) {
    listen<RunbookStepEvent>("runbook-event", (ev) => {
      const p = ev.payload;
      if (p && p.exec_id && p.exec_id === currentExecId) {
        appendStepLine(p);
      }
    }).catch(() => {});

    listen<SuggestPayload>("runbook-suggest", (ev) => {
      const p = ev.payload;
      if (!p || !p.runbook_id) return;
      suggestReasonBanner = `Agent 未自动执行（${p.reason || "未获自动授权"}），已为你生成只读预检方案，核对后确认执行。`;
      hooksRef?.switchToOps();
      openRunbookDialog(p.runbook_id, p.params, p.precheck).catch((e) => {
        hooksRef?.toast("打开建议操作失败：" + String(e));
      });
    }).catch(() => {});
  }
}

export function renderOpsView(): void {
  ensureDom();
  const an = byId("rb-android-note");
  if (an) an.style.display = /Android/i.test(navigator.userAgent) ? "block" : "none";
  if (!tauriMode) {
    catalogCache = mockCatalog();
    renderCatalogCards();
    renderAuthPanel(null);
    return;
  }
  invoke<{ runbooks: RunbookItem[] }>("list_runbooks")
    .then((res) => {
      catalogCache = res.runbooks || [];
      renderCatalogCards();
    })
    .catch((e) => {
      const box = byId("rb-catalog");
      if (box) box.innerHTML = `<div class="rb-err">加载 Runbook 失败：${esc(String(e))}</div>`;
    });
  refreshAuthPanel().catch(() => {});
}

function mockCatalog(): RunbookItem[] {
  return [
    {
      id: "k8s.scale_deployment", name: "K8s 服务扩容 / 副本调整", short_name: "服务扩容", risk: "medium",
      risk_label: "中风险（变更线上副本数）", description: "针对 ACK / ASK 集群中的 Deployment 调整副本数（如 menu-backend）。", supports_auto: true,
      fields: [
        { key: "cluster_id", label: "集群 ID", type: "cluster", required: true },
        { key: "namespace", label: "命名空间", type: "string", default: "default" },
        { key: "deployment", label: "Deployment", type: "string", default: "menu-backend" },
        { key: "target_replicas", label: "目标副本数", type: "number", default: 8, min: 1, max: 200 },
      ],
    },
    {
      id: "k8s.clean_container_disk", name: "容器磁盘清理（白名单规则）", short_name: "磁盘清理", risk: "high",
      risk_label: "高风险（仅白名单规则）", description: "按预置白名单规则清理容器历史日志/临时文件，先 dry-run 预览再执行。", supports_auto: true,
      fields: [
        { key: "cluster_id", label: "集群 ID", type: "cluster", required: true },
        { key: "namespace", label: "命名空间", type: "string", default: "default" },
        { key: "deployment", label: "Deployment", type: "string", default: "menu-backend" },
      ],
    },
  ];
}

function ensureDom(): void {
  const view = byId("view-ops");
  if (view && !view.dataset.ready) {
    view.dataset.ready = "1";
    view.innerHTML = `
      <div class="view-head">
        <div>
          <h1 class="view-title">快捷运维 Runbook</h1>
          <p class="view-sub">经过验证的固定执行流程 · 先只读预检预演再执行 · 授权护栏与审计留痕</p>
        </div>
        <span class="spacer"></span>
        <button class="btn sm" type="button" data-goto="settings">前往设置</button>
      </div>
      <div class="view-scroll">
        <section class="panel rb-auth-card" aria-label="Agent 自动执行授权">
          <div class="panel-head">
            <h2 class="panel-title">Agent 自动执行授权（可选）</h2>
            <span class="spacer"></span>
            <span class="conn-pill" id="rb-auth-pill"><i></i>未开启</span>
          </div>
          <div class="panel-body">
            <p class="hint-text" id="rb-android-note" style="margin:0 0 8px;color:var(--p4);display:none">提示：K8s Runbook 的预检与执行通过桌面端内置 kubectl 通道完成，请在电脑端工作台使用本页操作；手机端可查看动作说明。</p>
            <p class="hint-text" style="margin:0 0 10px">开启后，在授权有效期内，Agent 对<strong>指定动作与指定目标白名单</strong>可直接执行固定 Runbook（不弹窗打断），但仍受代码硬护栏约束（只扩不减、增幅/总量上限、冷却间隔、磁盘清理白名单与水位上限）。未开启时 Agent 只会生成预检方案并弹出确认卡片由你手动确认。</p>
            <div class="rb-auth-summary" id="rb-auth-summary"></div>
            <div class="rb-auth-grid">
              <div class="field-col">
                <label>允许自动执行的动作（勾选至少 1 项）</label>
                <label class="rb-check"><input type="checkbox" id="rb-auth-id-scale"> K8s 服务扩容（k8s.scale_deployment）</label>
                <label class="rb-check"><input type="checkbox" id="rb-auth-id-clean"> 容器磁盘清理（k8s.clean_container_disk）</label>
              </div>
              <div class="field-col">
                <label for="rb-auth-targets">允许的目标白名单（每行一个，支持 ns/deploy 或 ns/*）</label>
                <textarea id="rb-auth-targets" rows="3" placeholder="default/menu-backend"></textarea>
              </div>
            </div>
            <div class="rb-num-row">
              <div class="field-col"><label for="rb-auth-minutes">本次授权有效期（分钟）</label><input type="number" id="rb-auth-minutes" value="30" min="5" max="120"></div>
              <div class="field-col"><label for="rb-auth-max-delta">单次自动扩副本最大增幅</label><input type="number" id="rb-auth-max-delta" value="10" min="1" max="50"></div>
              <div class="field-col"><label for="rb-auth-max-replicas">自动扩副本总副本硬上限</label><input type="number" id="rb-auth-max-replicas" value="30" min="2" max="200"></div>
              <div class="field-col"><label for="rb-auth-cooldown">同目标冷却间隔（分钟）</label><input type="number" id="rb-auth-cooldown" value="10" min="1" max="120"></div>
            </div>
            <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:10px;align-items:center">
              <button class="btn primary" type="button" id="rb-auth-save">开启 / 更新授权</button>
              <button class="btn" type="button" id="rb-auth-revoke">立即收回授权</button>
              <span class="hint-text" id="rb-auth-msg" style="margin:0"></span>
            </div>
          </div>
        </section>

        <div class="rb-section-title">可执行运维动作（点击卡片按钮进行预检与执行）</div>
        <div class="rb-catalog" id="rb-catalog"></div>
      </div>
    `;
  }

  const dlg = byId("runbook-dialog") as HTMLDialogElement | null;
  if (dlg && !dlg.dataset.ready) {
    dlg.dataset.ready = "1";
    dlg.className = "d-dialog rb-dialog";
    dlg.innerHTML = `
      <div class="d-dialog-head">
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
          <h3 id="rb-dlg-title" style="margin:0">Runbook 操作</h3>
          <span class="rb-risk-pill" id="rb-dlg-risk"></span>
        </div>
        <button class="icon-btn" type="button" data-close-dialog="runbook-dialog" aria-label="关闭">✕</button>
      </div>
      <div class="d-dialog-body">
        <div class="rb-suggest-banner" id="rb-suggest-banner" hidden></div>
        <div class="rb-dlg-toolbar">
          <button class="btn sm" type="button" id="rb-btn-load-clusters">加载账号 ACK/ASK 集群下拉</button>
          <span class="hint-text" id="rb-cluster-load-msg" style="margin:0">也可直接粘贴集群 ID</span>
          <datalist id="rb-cluster-datalist"></datalist>
        </div>
        <div class="rb-fields" id="rb-dlg-fields"></div>
        <div class="rb-err" id="rb-dlg-err" hidden></div>
        <div style="display:flex;gap:8px;align-items:center;margin:10px 0;flex-wrap:wrap">
          <button class="btn" type="button" id="rb-run-precheck">预检预演（只读，不改资源）</button>
          <span class="hint-text" id="rb-precheck-hint" style="margin:0">先预检确认当前状态与影响范围</span>
        </div>
        <div id="rb-precheck-box" class="rb-precheck-box" hidden></div>
        <label class="rb-confirm-row" style="margin-top:12px">
          <input type="checkbox" id="rb-confirm-check"> 我已核对以上参数与预检结果，确认执行该运维变更
        </label>
        <div id="rb-exec-box" style="margin-top:12px" hidden>
          <div class="rb-exec-title">实时执行进度</div>
          <div id="rb-exec-steps" class="rb-exec-steps"></div>
          <div id="rb-exec-summary" class="rb-exec-summary"></div>
        </div>
      </div>
      <div class="d-dialog-foot">
        <button class="btn" type="button" data-close-dialog="runbook-dialog">关闭</button>
        <button class="btn primary" type="button" id="rb-run-execute" disabled>确认执行</button>
      </div>
    `;
  }
}

function renderCatalogCards(): void {
  const box = byId("rb-catalog");
  if (!box) return;
  box.innerHTML = catalogCache.map((rb) => {
    const riskCls = rb.risk === "high" ? "high" : "medium";
    const fieldTags = rb.fields.map((f) => `<span class="rb-chip">${esc(f.label)}</span>`).join("");
    return `<div class="rb-card">
      <div class="rb-card-top">
        <h3>${esc(rb.name)}</h3>
        <span class="rb-risk-pill ${riskCls}">${esc(rb.risk_label)}</span>
      </div>
      <p class="rb-card-desc">${esc(rb.description)}</p>
      <div class="rb-chips">${fieldTags}</div>
      <div class="rb-card-actions">
        <button class="btn primary sm" type="button" data-rb-open="${esc(rb.id)}">打开操作面板</button>
        <button class="btn sm" type="button" data-rb-demo="${esc(rb.id)}">menu-backend 预检示例</button>
      </div>
    </div>`;
  }).join("");
}

async function refreshAuthPanel(): Promise<void> {
  if (!tauriMode) return;
  try {
    const st = await invoke<AuthStatus>("runbook_get_auth");
    renderAuthPanel(st);
  } catch (e) {
    const msg = byId("rb-auth-msg");
    if (msg) msg.textContent = "读取授权状态失败：" + String(e);
  }
}

function renderAuthPanel(st: AuthStatus | null): void {
  const pill = byId("rb-auth-pill");
  const summary = byId("rb-auth-summary");
  if (st) {
    const scaleCb = byId("rb-auth-id-scale") as HTMLInputElement | null;
    const cleanCb = byId("rb-auth-id-clean") as HTMLInputElement | null;
    if (scaleCb) scaleCb.checked = st.auto_ids.includes("k8s.scale_deployment");
    if (cleanCb) cleanCb.checked = st.auto_ids.includes("k8s.clean_container_disk");
    const ta = byId("rb-auth-targets") as HTMLTextAreaElement | null;
    if (ta && document.activeElement !== ta) ta.value = st.auto_targets.join("\n");
    const setVal = (id: string, v: number) => { const el = byId(id) as HTMLInputElement | null; if (el) el.value = String(v); };
    setVal("rb-auth-max-delta", st.max_delta);
    setVal("rb-auth-max-replicas", st.max_replicas);
    setVal("rb-auth-cooldown", st.cooldown_min);
    if (pill) {
      if (st.active) {
        pill.className = "conn-pill ok";
        pill.innerHTML = `<i></i>自动执行已开启 · 剩余 ${Math.max(1, Math.ceil(st.seconds_left / 60))} 分钟`;
      } else if (st.expired) {
        pill.className = "conn-pill";
        pill.innerHTML = "<i></i>授权已过期（自动失效保护）";
      } else {
        pill.className = "conn-pill";
        pill.innerHTML = "<i></i>未开启（需人工确认）";
      }
    }
    if (summary) {
      summary.textContent = st.active
        ? `允许动作：${st.auto_ids.join(", ") || "无"}；允许目标：${st.auto_targets.join(", ") || "无"}；护栏：单次 ≤ +${st.max_delta}，目标 ≤ ${st.max_replicas}，冷却 ${st.cooldown_min} 分钟，只扩不减。`
        : "当前未开启自动执行：Agent 的任何运维请求都会先完成只读预检并弹出确认卡片，由你手动点击确认后才会执行。";
    }
  }
  if (!st && summary) {
    summary.textContent = "当前未开启自动执行：Agent 的任何运维请求都会先完成只读预检并弹出确认卡片，由你手动点击确认后才会执行。";
  }
}

async function saveAuth(enabled: boolean): Promise<void> {
  const msg = byId("rb-auth-msg");
  const scaleCb = byId("rb-auth-id-scale") as HTMLInputElement | null;
  const cleanCb = byId("rb-auth-id-clean") as HTMLInputElement | null;
  const ta = byId("rb-auth-targets") as HTMLTextAreaElement | null;
  const num = (id: string) => Number((byId(id) as HTMLInputElement | null)?.value || 0);
  const ids: string[] = [];
  if (scaleCb?.checked) ids.push("k8s.scale_deployment");
  if (cleanCb?.checked) ids.push("k8s.clean_container_disk");
  const targets = (ta?.value || "").split("\n").map((s) => s.trim()).filter((s) => s && !s.startsWith("#"));
  try {
    if (msg) msg.textContent = "正在保存…";
    const st = await invoke<AuthStatus>("runbook_set_auth", {
      enabled,
      minutes: num("rb-auth-minutes") || 30,
      autoIds: ids,
      autoTargets: targets,
      maxReplicas: num("rb-auth-max-replicas") || 30,
      maxDelta: num("rb-auth-max-delta") || 10,
      cooldownMin: num("rb-auth-cooldown") || 10,
    });
    renderAuthPanel(st);
    if (msg) msg.textContent = enabled ? "已开启并保存（到期后自动失效）" : "已立即收回自动执行授权";
  } catch (e) {
    if (msg) msg.textContent = String(e).replace(/^Error:\s*/, "");
  }
}

async function loadClustersIntoDatalist(): Promise<Array<{ cluster_id: string; name: string; region_id: string; profile: string }>> {
  const msg = byId("rb-cluster-load-msg");
  if (!tauriMode) {
    if (msg) msg.textContent = "预览模式（示例集群）";
    return [{ cluster_id: "c080cacf15d9646e4a801dcbbdd70857e", name: "业务中台-prd（示例）", region_id: "cn-shanghai", profile: "Serverless" }];
  }
  if (msg) msg.textContent = "正在拉取账号 ACK/ASK 集群…";
  try {
    const res = await invoke<{ clusters: Array<{ cluster_id: string; name: string; region_id: string; profile: string }> }>("runbook_list_clusters", {});
    const dl = byId("rb-cluster-datalist");
    if (dl) {
      dl.innerHTML = (res.clusters || []).map((c) => `<option value="${esc(c.cluster_id)}" label="${esc(c.name)} (${esc(c.region_id)})"></option>`).join("");
    }
    if (msg) msg.textContent = `已加载 ${res.clusters?.length ?? 0} 个集群，可在集群 ID 输入框下拉选择`;
    return res.clusters || [];
  } catch (e) {
    if (msg) msg.textContent = "加载集群失败：" + String(e);
    throw e;
  }
}

function currentItem(): RunbookItem | undefined {
  return catalogCache.find((r) => r.id === currentRbId);
}

async function openRunbookDialog(
  id: string,
  preset?: Record<string, unknown>,
  precheck?: Record<string, unknown>,
): Promise<void> {
  ensureDom();
  if (!catalogCache.length) {
    if (tauriMode) {
      const res = await invoke<{ runbooks: RunbookItem[] }>("list_runbooks");
      catalogCache = res.runbooks || [];
    } else {
      catalogCache = mockCatalog();
    }
  }
  const item = catalogCache.find((r) => r.id === id);
  if (!item) {
    hooksRef?.toast("未知 Runbook：" + id);
    return;
  }
  currentRbId = id;
  currentExecId = "";
  lastPrecheckParamsKey = "";

  const title = byId("rb-dlg-title");
  if (title) title.textContent = item.name;
  const risk = byId("rb-dlg-risk");
  if (risk) {
    risk.textContent = item.risk_label;
    risk.className = "rb-risk-pill " + (item.risk === "high" ? "high" : "medium");
  }

  const banner = byId("rb-suggest-banner");
  if (banner) {
    banner.hidden = !suggestReasonBanner;
    banner.textContent = suggestReasonBanner;
  }
  suggestReasonBanner = "";

  const fieldsBox = byId("rb-dlg-fields");
  if (fieldsBox) {
    fieldsBox.innerHTML = item.fields.map((f) => {
      const val = preset && preset[f.key] !== undefined ? preset[f.key] : (f.default !== undefined ? f.default : "");
      const req = f.required ? ' <span style="color:var(--p1)">*</span>' : "";
      if (f.type === "select") {
        const opts = (f.options || []).map((o) => `<option value="${esc(o.value)}"${String(o.value) === String(val) ? " selected" : ""}>${esc(o.label)}</option>`).join("");
        return `<div class="field-col"><label>${esc(f.label)}${req}</label><select data-rb-key="${esc(f.key)}">${opts}</select></div>`;
      }
      if (f.type === "cluster") {
        return `<div class="field-col"><label>${esc(f.label)}${req}</label><input type="text" list="rb-cluster-datalist" data-rb-key="${esc(f.key)}" value="${esc(String(val))}" placeholder="${esc(f.placeholder || "")}" autocomplete="off"></div>`;
      }
      if (f.type === "number") {
        return `<div class="field-col"><label>${esc(f.label)}${req}</label><input type="number" data-rb-key="${esc(f.key)}" value="${esc(String(val))}" ${f.min !== undefined ? `min="${f.min}"` : ""} ${f.max !== undefined ? `max="${f.max}"` : ""}></div>`;
      }
      return `<div class="field-col"><label>${esc(f.label)}${req}</label><input type="text" data-rb-key="${esc(f.key)}" value="${esc(String(val))}" placeholder="${esc(f.placeholder || "")}" autocomplete="off"></div>`;
    }).join("");
  }

  const errBox = byId("rb-dlg-err");
  if (errBox) { errBox.hidden = true; errBox.textContent = ""; }
  const preBox = byId("rb-precheck-box");
  if (preBox) { preBox.hidden = true; preBox.innerHTML = ""; }
  const execBox = byId("rb-exec-box");
  if (execBox) execBox.hidden = true;
  const cb = byId("rb-confirm-check") as HTMLInputElement | null;
  if (cb) cb.checked = false;
  updateExecuteButton();

  const dlg = byId("runbook-dialog") as HTMLDialogElement | null;
  if (dlg && !dlg.open) dlg.showModal();

  if (precheck) {
    renderPrecheckResult(precheck);
  } else if (collectParams().cluster_id) {
    // Auto prefill check for convenience (read-only)
    runPrecheck().catch(() => {});
  }
}

function collectParams(): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  const item = currentItem();
  const byKey = new Map<string, RunbookField>();
  item?.fields.forEach((f) => byKey.set(f.key, f));
  document.querySelectorAll<HTMLInputElement | HTMLSelectElement>("#rb-dlg-fields [data-rb-key]").forEach((el) => {
    const key = el.getAttribute("data-rb-key") || "";
    const f = byKey.get(key);
    const raw = el.value.trim();
    if (!raw) return;
    if (f?.type === "number") {
      const n = Number(raw);
      if (Number.isFinite(n)) out[key] = n;
    } else {
      out[key] = raw;
    }
  });
  return out;
}

function updateExecuteButton(): void {
  const cb = byId("rb-confirm-check") as HTMLInputElement | null;
  const btn = byId("rb-run-execute") as HTMLButtonElement | null;
  if (!btn) return;
  const paramsMatch = lastPrecheckParamsKey !== "" && lastPrecheckParamsKey === JSON.stringify(collectParams());
  btn.disabled = !(cb?.checked && paramsMatch);
}

function onParamsEdited(): void {
  lastPrecheckParamsKey = "";
  const cb = byId("rb-confirm-check") as HTMLInputElement | null;
  if (cb) cb.checked = false;
  const preBox = byId("rb-precheck-box");
  if (preBox && preBox.innerHTML.trim()) {
    // Keep showing previous precheck but flag it as stale
    preBox.classList.add("stale");
  }
  const hint = byId("rb-precheck-hint");
  if (hint) hint.textContent = "参数已修改，请重新点击「预检预演」后再确认执行";
  updateExecuteButton();
}

async function runPrecheck(): Promise<void> {
  const errBox = byId("rb-dlg-err");
  const preBox = byId("rb-precheck-box");
  const btn = byId("rb-run-precheck") as HTMLButtonElement | null;
  if (errBox) { errBox.hidden = true; errBox.textContent = ""; }
  if (!tauriMode) {
    if (errBox) { errBox.hidden = false; errBox.textContent = "预览模式下不执行真实云端预检。"; }
    return;
  }
  const params = collectParams();
  if (btn) { btn.disabled = true; btn.textContent = "正在只读预检…"; }
  const hint = byId("rb-precheck-hint");
  if (hint) hint.textContent = "正在拉取临时凭证并执行只读检查（约 3～10 秒）…";
  try {
    const res = await invoke<Record<string, unknown>>("runbook_precheck", { runbookId: currentRbId, params });
    renderPrecheckResult(res);
    if (hint) hint.textContent = "预检完成（未修改任何资源），核对无误后勾选下方确认框即可执行";
  } catch (e) {
    lastPrecheckParamsKey = "";
    if (preBox) {
      preBox.hidden = false;
      preBox.classList.remove("stale");
      preBox.innerHTML = `<div class="rb-precheck-err">预检未通过：${esc(String(e).replace(/^Error:\s*/, ""))}</div>`;
    }
    if (hint) hint.textContent = "预检失败，请检查集群连通性与参数";
    updateExecuteButton();
  } finally {
    if (btn) { btn.disabled = false; btn.textContent = "预检预演（只读，不改资源）"; }
  }
}

function renderPrecheckResult(res: Record<string, unknown>): void {
  lastPrecheckParamsKey = JSON.stringify(collectParams());
  const preBox = byId("rb-precheck-box");
  if (!preBox) return;
  preBox.hidden = false;
  preBox.classList.remove("stale");
  const summary = String(res.summary || "预检完成");
  const guard = (res.auto_guard as Record<string, unknown> | undefined) || {};
  const guardAllowed = Boolean(guard.allowed);
  const samples = Array.isArray(res.sample_paths) ? (res.sample_paths as string[]) : [];
  const riskNote = String(res.risk_note || res.impact_note || "");

  let extraInfo = "";
  if (currentRbId === "k8s.clean_container_disk") {
    extraInfo = `<div class="rb-kv-grid">
      <div>磁盘使用率：<b class="num">${esc(String(res.disk_used_percent))}%</b></div>
      <div>目标容器：${esc(String(res.pod || ""))}</div>
      <div>匹配文件数：<b class="num">${esc(String(res.matched_files_label || res.matched_files_count))}</b></div>
      <div>规则：${esc(String(res.rule_label || ""))}</div>
    </div>`;
  } else {
    extraInfo = `<div class="rb-kv-grid">
      <div>当前副本：<b class="num">${esc(String(res.current_replicas))}</b>（就绪 ${esc(String(res.ready_replicas))}）</div>
      <div>目标副本：<b class="num">${esc(String(res.target_replicas))}</b>（变化 ${esc(String(res.delta))}）</div>
      <div>目标位置：<b>${esc(String(res.namespace))}/${esc(String(res.deployment))}</b></div>
      <div>集群：${esc(String(res.cluster_id_masked || ""))}</div>
    </div>`;
  }

  preBox.innerHTML = `
    <div class="rb-pre-summary">✓ ${esc(summary)}</div>
    ${extraInfo}
    <div class="rb-guard-line ${guardAllowed ? "ok" : "warn"}">${guardAllowed ? "✓ 自动护栏预检：通过" : "⚠ 自动模式护栏提示"}：${esc(String(guard.detail || ""))}</div>
    ${riskNote ? `<div class="rb-risk-note">${esc(riskNote)}</div>` : ""}
    ${samples.length ? `<div class="rb-samples"><div class="hint-text" style="margin:4px 0">待清理文件示例（前 ${samples.length} 个）：</div>${samples.map((s) => `<div class="rb-sample-item">${esc(s)}</div>`).join("")}</div>` : ""}
  `;

  const cb = byId("rb-confirm-check") as HTMLInputElement | null;
  if (cb) cb.checked = false;
  updateExecuteButton();
}

function appendStepLine(ev: RunbookStepEvent): void {
  const box = byId("rb-exec-steps");
  if (!box) return;
  const time = ev.ts ? new Date(ev.ts * 1000).toTimeString().slice(0, 8) : "";
  const line = document.createElement("div");
  line.className = "rb-step-line";
  const icon = ev.status === "success" ? "✓" : ev.status === "warning" ? "⚠" : ev.status === "error" ? "✗" : "…";
  line.innerHTML = `<span class="rb-step-time">${esc(time)}</span><span class="rb-step-icon ${esc(ev.status)}">${icon}</span><span class="rb-step-msg">${esc(ev.message)}</span>`;
  box.appendChild(line);
  box.scrollTop = box.scrollHeight;
}

async function executeCurrent(): Promise<void> {
  const cb = byId("rb-confirm-check") as HTMLInputElement | null;
  if (!cb?.checked) return;
  const params = collectParams();
  if (lastPrecheckParamsKey !== JSON.stringify(params)) {
    hooksRef?.toast("参数已变化，请重新预检后再执行");
    return;
  }
  const execBtn = byId("rb-run-execute") as HTMLButtonElement | null;
  const preBtn = byId("rb-run-precheck") as HTMLButtonElement | null;
  const errBox = byId("rb-dlg-err");
  if (errBox) { errBox.hidden = true; errBox.textContent = ""; }

  currentExecId = (window.crypto && crypto.randomUUID) ? crypto.randomUUID() : `rb-${Date.now()}`;
  const execBox = byId("rb-exec-box");
  const stepsBox = byId("rb-exec-steps");
  const summaryBox = byId("rb-exec-summary");
  if (execBox) execBox.hidden = false;
  if (stepsBox) stepsBox.innerHTML = "";
  if (summaryBox) { summaryBox.className = "rb-exec-summary"; summaryBox.textContent = ""; }

  if (execBtn) { execBtn.disabled = true; execBtn.textContent = "执行中…"; }
  if (preBtn) preBtn.disabled = true;
  cb.disabled = true;

  try {
    const res = await invoke<Record<string, unknown>>("runbook_execute", {
      execId: currentExecId,
      runbookId: currentRbId,
      params,
      confirm: true,
    });
    const msg = String(res.message || res.summary || "执行完成");
    if (summaryBox) {
      summaryBox.className = "rb-exec-summary ok";
      summaryBox.textContent = "✓ " + msg;
    }
    hooksRef?.toast("Runbook 执行完成");
  } catch (e) {
    const msg = String(e).replace(/^Error:\s*/, "");
    if (summaryBox) {
      summaryBox.className = "rb-exec-summary err";
      summaryBox.textContent = "✗ 执行未成功：" + msg;
    }
  } finally {
    if (execBtn) execBtn.textContent = "确认执行";
    if (preBtn) preBtn.disabled = false;
    cb.disabled = false;
    cb.checked = false;
    updateExecuteButton();
    refreshAuthPanel().catch(() => {});
  }
}

async function openDemoFor(id: string): Promise<void> {
  const preset: Record<string, unknown> = { namespace: "default", deployment: "menu-backend" };
  if (id === "k8s.scale_deployment") preset.target_replicas = 8;
  else preset.rule = "varlog_older_7d";

  if (tauriMode) {
    try {
      const clusters = await loadClustersIntoDatalist();
      if (Array.isArray(clusters)) {
        const prd = clusters.find((c) => (c.name || "").includes("prd")) || clusters[0];
        if (prd) preset.cluster_id = prd.cluster_id;
      }
    } catch {
      // user can fill cluster manually
    }
  }
  await openRunbookDialog(id, preset);
}

function bindEvents(): void {
  const dlgFields = byId("rb-dlg-fields");
  dlgFields?.addEventListener("input", onParamsEdited);
  dlgFields?.addEventListener("change", onParamsEdited);

  document.addEventListener("click", (ev) => {
    const target = ev.target as HTMLElement | null;
    if (!target) return;
    const openBtn = target.closest<HTMLElement>("[data-rb-open]");
    if (openBtn) {
      const id = openBtn.getAttribute("data-rb-open") || "";
      openRunbookDialog(id).catch((e) => hooksRef?.toast(String(e)));
      return;
    }
    const demoBtn = target.closest<HTMLElement>("[data-rb-demo]");
    if (demoBtn) {
      const id = demoBtn.getAttribute("data-rb-demo") || "";
      openDemoFor(id).catch((e) => hooksRef?.toast(String(e)));
      return;
    }
  });

  byId("rb-btn-load-clusters")?.addEventListener("click", () => { loadClustersIntoDatalist().catch(() => {}); });
  byId("rb-run-precheck")?.addEventListener("click", () => { runPrecheck().catch(() => {}); });
  byId("rb-run-execute")?.addEventListener("click", () => { executeCurrent().catch(() => {}); });
  byId("rb-confirm-check")?.addEventListener("change", updateExecuteButton);
  byId("rb-auth-save")?.addEventListener("click", () => { saveAuth(true).catch(() => {}); });
  byId("rb-auth-revoke")?.addEventListener("click", () => { saveAuth(false).catch(() => {}); });
}