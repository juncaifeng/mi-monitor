//! Global live approval modal for OpenAPI whitelist requests (works on any workbench view).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { esc } from "./model";

interface ApprovalPayload {
  request_id: string;
  product: string;
  version: string;
  action: string;
  description_zh: string;
  method: string;
  endpoint_preview: string;
  params_json: string;
  timeout_secs: number;
}

let initialized = false;
let tauriMode = false;
let queue: ApprovalPayload[] = [];
let activeReqId: string | null = null;
let countdownTimer: ReturnType<typeof setInterval> | null = null;
let deadlineMs = 0;
let busy = false;

function ensureDom(): void {
  if (document.getElementById("oa-approval-overlay")) return;
  const style = document.createElement("style");
  style.id = "oa-approval-style";
  style.textContent = `
.oa-appr-overlay{position:fixed;inset:0;background:rgba(0,0,0,.55);backdrop-filter:blur(2px);z-index:100000;display:flex;align-items:center;justify-content:center;padding:16px;box-sizing:border-box;font-family:system-ui,-apple-system,"Segoe UI","Microsoft YaHei",sans-serif}
.oa-appr-overlay[hidden]{display:none !important}
.oa-appr-card{width:min(520px,100%);max-height:calc(100vh - 32px);overflow-y:auto;background:#1d212b;border:1px solid #3b4558;border-radius:14px;box-shadow:0 20px 60px rgba(0,0,0,.6);padding:16px 18px;color:#e8edf5;box-sizing:border-box}
.oa-appr-head{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:10px}
.oa-appr-title{font-size:15px;font-weight:700;margin:0;color:#fff}
.oa-appr-badge{font-size:11px;padding:3px 9px;border-radius:999px;background:rgba(251,191,36,.18);color:#fbbf24;border:1px solid rgba(251,191,36,.4)}
.oa-appr-api{background:#151923;border:1px solid #2f384a;border-radius:10px;padding:10px 12px;margin-bottom:10px}
.oa-appr-action{font-family:ui-monospace,Consolas,monospace;font-weight:700;font-size:14px;color:#7cc0ff}
.oa-appr-meta{font-size:11.5px;color:#9aa5b8;margin-top:4px;line-height:1.5}
.oa-appr-desc{font-size:12.5px;color:#cbd3e0;line-height:1.5;margin:6px 0}
.oa-appr-pre{background:#0f1218;border:1px solid #2a3242;border-radius:8px;padding:8px 10px;font-family:ui-monospace,Consolas,monospace;font-size:11.5px;color:#c7d0e0;max-height:150px;overflow:auto;white-space:pre-wrap;word-break:break-all;margin:8px 0}
.oa-appr-timer-bar{height:4px;background:#2a3242;border-radius:4px;overflow:hidden;margin:10px 0 6px}
.oa-appr-timer-fill{height:100%;background:#fbbf24;width:100%;transition:width 1s linear}
.oa-appr-note{font-size:11.5px;color:#94a3b8;line-height:1.5;margin:6px 0 12px}
.oa-appr-btns{display:grid;grid-template-columns:1fr 1fr;gap:8px}
.oa-btn{border:1px solid #3a4458;background:#262d3b;color:#e8edf5;border-radius:8px;padding:9px 8px;font-size:12.5px;font-weight:600;cursor:pointer}
.oa-btn:hover{background:#323b4e}
.oa-btn.reject{background:transparent;border-color:#f87171;color:#f87171}
.oa-btn.once{background:#2d6cdf;border-color:#2d6cdf;color:#fff}
.oa-btn.session{background:#2563eb;border-color:#3b82f6;color:#fff}
.oa-btn.perm{background:#16a34a;border-color:#16a34a;color:#fff}
.oa-btn:disabled{opacity:.5;cursor:not-allowed}
.oa-appr-status{margin-top:8px;font-size:12px;color:#4ade80;min-height:18px}
`;
  document.head.appendChild(style);

  const overlay = document.createElement("div");
  overlay.id = "oa-approval-overlay";
  overlay.className = "oa-appr-overlay";
  overlay.hidden = true;
  overlay.innerHTML = `
    <div class="oa-appr-card" role="dialog" aria-modal="true" aria-labelledby="oa-appr-title">
      <div class="oa-appr-head">
        <h3 class="oa-appr-title" id="oa-appr-title">Agent 申请调用云接口（待你审批）</h3>
        <span class="oa-appr-badge" id="oa-appr-timer-text">剩余 90s</span>
      </div>
      <div class="oa-appr-timer-bar"><div class="oa-appr-timer-fill" id="oa-appr-timer-fill"></div></div>
      <div class="oa-appr-api">
        <div class="oa-appr-action" id="oa-appr-action">--</div>
        <div class="oa-appr-meta" id="oa-appr-meta">--</div>
        <div class="oa-appr-desc" id="oa-appr-desc">--</div>
      </div>
      <div style="font-size:12px;color:#cbd3e0;font-weight:600">本次请求参数（已编码）</div>
      <pre class="oa-appr-pre" id="oa-appr-params">{}</pre>
      <div class="oa-appr-note">批准后该工具调用会<strong>原地继续执行</strong>，结果直接交回 Agent 继续分析，无需你重复发送指令。仅放行白名单已通过的只读 RPC 接口（域名限定 *.aliyuncs.com）。</div>
      <div class="oa-appr-btns">
        <button class="oa-btn reject" type="button" data-oa-dec="reject">拒绝调用</button>
        <button class="oa-btn once" type="button" data-oa-dec="once">仅本次允许</button>
        <button class="oa-btn session" type="button" data-oa-dec="session">本会话内允许</button>
        <button class="oa-btn perm" type="button" data-oa-dec="whitelist">永久加入白名单</button>
      </div>
      <div class="oa-appr-status" id="oa-appr-status"></div>
    </div>
  `;
  document.body.appendChild(overlay);

  overlay.addEventListener("click", (ev) => {
    const btn = (ev.target as HTMLElement)?.closest<HTMLElement>("[data-oa-dec]");
    if (!btn || busy || !activeReqId) return;
    const dec = btn.getAttribute("data-oa-dec") || "";
    decide(dec);
  });
}

function showNext(): void {
  clearCountdown();
  if (activeReqId || queue.length === 0) return;
  const next = queue.shift()!;
  activeReqId = next.request_id;
  busy = false;

  const overlay = document.getElementById("oa-approval-overlay");
  if (overlay) overlay.hidden = false;
  const setText = (id: string, t: string) => { const el = document.getElementById(id); if (el) el.textContent = t; };
  setText("oa-appr-action", `${next.action}`);
  setText("oa-appr-meta", `产品 ${next.product} · 版本 ${next.version} · ${next.method} · 目标域名 ${next.endpoint_preview}`);
  setText("oa-appr-desc", next.description_zh || "");
  setText("oa-appr-params", next.params_json || "{}");
  setText("oa-appr-status", "");
  document.querySelectorAll<HTMLButtonElement>("[data-oa-dec]").forEach((b) => { b.disabled = false; });

  const totalMs = (next.timeout_secs || 90) * 1000;
  deadlineMs = Date.now() + totalMs;
  const tick = () => {
    const leftMs = Math.max(0, deadlineMs - Date.now());
    const secs = Math.ceil(leftMs / 1000);
    setText("oa-appr-timer-text", `剩余 ${secs}s`);
    const fill = document.getElementById("oa-appr-timer-fill") as HTMLElement | null;
    if (fill) fill.style.width = `${Math.max(0, (leftMs / totalMs) * 100)}%`;
    if (leftMs <= 0) {
      clearCountdown();
      if (overlay) overlay.hidden = true;
      activeReqId = null;
      showNext();
    }
  };
  tick();
  countdownTimer = setInterval(tick, 1000);
}

function clearCountdown(): void {
  if (countdownTimer !== null) {
    clearInterval(countdownTimer);
    countdownTimer = null;
  }
}

function decide(decision: string): void {
  if (!activeReqId || busy) return;
  busy = true;
  const reqId = activeReqId;
  document.querySelectorAll<HTMLButtonElement>("[data-oa-dec]").forEach((b) => { b.disabled = true; });
  const status = document.getElementById("oa-appr-status");
  if (status) status.textContent = "正在提交审批决定…";

  invoke<{ ok: boolean; decision: string }>("agent_meta_approve", { requestId: reqId, decision })
    .then(() => {
      clearCountdown();
      const labels: Record<string, string> = {
        reject: "已拒绝（已通知 Agent）",
        once: "已允许本次调用（Agent 正在继续执行）",
        session: "已在本会话内放行（Agent 正在继续执行）",
        whitelist: "已永久加入白名单（Agent 正在继续执行）",
      };
      if (status) status.textContent = labels[decision] || "已提交";
      setTimeout(() => {
        const overlay = document.getElementById("oa-approval-overlay");
        if (overlay) overlay.hidden = true;
        activeReqId = null;
        showNext();
      }, 1100);
    })
    .catch((e) => {
      if (status) status.textContent = "提交失败（可能已超时）：" + String(e);
      setTimeout(() => {
        const overlay = document.getElementById("oa-approval-overlay");
        if (overlay) overlay.hidden = true;
        activeReqId = null;
        showNext();
      }, 1800);
    });
}

export function initOpenApiApprovalPrompt(opts: { isTauri: boolean; toast: (msg: string) => void }): void {
  if (initialized || !opts.isTauri) return;
  initialized = true;
  tauriMode = opts.isTauri;
  ensureDom();
  listen<ApprovalPayload>("openapi-approval-request", (ev) => {
    const p = ev.payload;
    if (!p || !p.request_id) return;
    // Deduplicate if same request id somehow arrives twice
    if (activeReqId === p.request_id || queue.some((q) => q.request_id === p.request_id)) return;
    queue.push(p);
    showNext();
  }).catch(() => {});
}