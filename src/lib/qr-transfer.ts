import { invoke } from "@tauri-apps/api/core";
import { toCanvas } from "qrcode";
import jsQR from "jsqr";

const OFFLINE_PREFIX = "MIMONQR1:";

interface OfflineQrResult {
  qr_text: string;
  pin: string;
  expires_in_secs: number;
}

interface LanStartResult {
  url: string;
  port: number;
  expires_in_secs: number;
  expires_at: number;
}

interface LanStatusResult {
  active: boolean;
  served: boolean;
  seconds_left: number;
}

export interface QrImportOptions {
  autoStartCamera?: boolean;
  onImported?: (message: string) => void;
}

function ensureStyles(): void {
  if (document.getElementById("mqr-styles")) return;
  const style = document.createElement("style");
  style.id = "mqr-styles";
  style.textContent = `
.mqr-overlay{position:fixed;inset:0;background:rgba(0,0,0,.66);backdrop-filter:blur(3px);z-index:99999;display:flex;align-items:center;justify-content:center;padding:8px;box-sizing:border-box;font-family:system-ui,-apple-system,"Segoe UI","Microsoft YaHei",sans-serif;color:#e8eaee}
.mqr-card{width:min(440px,100%);max-height:calc(100vh - 16px);overflow-y:auto;background:#1e2128;border:1px solid #323845;border-radius:12px;box-shadow:0 16px 48px rgba(0,0,0,.55);box-sizing:border-box;padding:14px 16px 16px}
.mqr-head{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:10px}
.mqr-title{font-size:15px;font-weight:700;margin:0;color:#f2f4f8}
.mqr-x{background:transparent;border:none;color:#9aa3b2;font-size:20px;line-height:1;cursor:pointer;padding:4px 8px;border-radius:6px}
.mqr-x:hover{background:rgba(255,255,255,.08);color:#fff}
.mqr-tabs{display:flex;gap:6px;background:#151820;border-radius:8px;padding:3px;margin-bottom:12px}
.mqr-tab{flex:1;border:none;background:transparent;color:#aab2c0;font-size:12.5px;font-weight:600;padding:7px 4px;border-radius:6px;cursor:pointer;white-space:nowrap}
.mqr-tab.active{background:#2d6cdf;color:#fff}
.mqr-qr-wrap{display:flex;flex-direction:column;align-items:center;background:#fff;border-radius:10px;padding:10px;margin:0 auto 6px;width:min(280px,100%);box-sizing:border-box;cursor:zoom-in}
.mqr-qr-wrap.mqr-zoom{width:min(392px,100%);cursor:zoom-out}
.mqr-cap{font-size:11px;color:#7d8796;text-align:center;margin:0 0 8px}
.mqr-qr-wrap canvas{display:block;width:100%;min-width:0;max-width:100%;height:auto}
.mqr-ok{color:#4ade80;font-size:11.5px;margin:2px 0 8px;text-align:center}
.mqr-warn{color:#fbbf24;font-size:11.5px;margin:2px 0 8px;text-align:center}
.mqr-err{color:#f87171;font-size:12px;line-height:1.45;margin:6px 0;word-break:break-word}
.mqr-hint{color:#a7b0bf;font-size:12px;line-height:1.55;margin:6px 0}
.mqr-pin-box{display:flex;align-items:center;justify-content:center;gap:10px;background:#151820;border:1px solid #323845;border-radius:10px;padding:10px 12px;margin:8px 0;flex-wrap:wrap}
.mqr-pin-label{font-size:12.5px;color:#aab2c0}
.mqr-pin-num{font-size:24px;font-weight:800;letter-spacing:4px;color:#ffd166;font-variant-numeric:tabular-nums;font-family:ui-monospace,Consolas,monospace}
.mqr-row{display:flex;gap:8px;flex-wrap:wrap;margin-top:8px}
.mqr-btn{display:inline-flex;align-items:center;justify-content:center;gap:6px;border:1px solid #3a4252;background:#2a2f3a;color:#e8eaee;border-radius:8px;padding:8px 12px;font-size:12.5px;font-weight:600;cursor:pointer;min-height:36px;box-sizing:border-box}
.mqr-btn:hover{background:#353c4a}
.mqr-btn.primary{background:#2d6cdf;border-color:#2d6cdf;color:#fff}
.mqr-btn.primary:hover{background:#3b7bf0}
.mqr-btn:disabled{opacity:.5;cursor:not-allowed}
.mqr-btn.block{width:100%}
.mqr-status{padding:8px 10px;border-radius:8px;background:#151820;font-size:12px;color:#c4cbd8;margin:8px 0;line-height:1.5}
.mqr-status.ok{background:rgba(34,197,94,.14);color:#4ade80}
.mqr-status.exp{background:rgba(251,191,36,.12);color:#fbbf24}
.mqr-input{width:100%;box-sizing:border-box;background:#151820;border:1px solid #3a4252;border-radius:8px;color:#f2f4f8;font-size:14px;padding:8px 10px;min-height:38px}
.mqr-input:focus{outline:none;border-color:#2d6cdf}
.mqr-textarea{width:100%;box-sizing:border-box;resize:vertical;min-height:64px;background:#151820;border:1px solid #3a4252;border-radius:8px;color:#d7dde8;font-size:11.5px;padding:8px;font-family:ui-monospace,Consolas,monospace;line-height:1.4}
.mqr-divider{display:flex;align-items:center;gap:10px;color:#6f7888;font-size:11px;margin:12px 0 8px}
.mqr-divider::before,.mqr-divider::after{content:"";flex:1;height:1px;background:#2e3440}
.mqr-cam-box{position:relative;width:100%;max-width:320px;margin:0 auto;aspect-ratio:4/3;background:#0d0f14;border-radius:10px;overflow:hidden;border:1px solid #323845}
.mqr-cam-box video{width:100%;height:100%;object-fit:cover;display:block}
.mqr-reticle{position:absolute;inset:18%;border:2px solid rgba(74,222,128,.85);border-radius:12px;pointer-events:none;box-shadow:0 0 0 999px rgba(0,0,0,.22)}
.mqr-success{background:rgba(34,197,94,.13);border:1px solid rgba(74,222,128,.4);color:#86efac;border-radius:10px;padding:14px;font-size:13px;line-height:1.6;margin:10px 0;text-align:center;white-space:pre-line}
.mqr-mask{font-size:11px;color:#7d8796;word-break:break-all;margin:4px 0 10px}
.mqr-url{font-size:10.5px;color:#8d96a6;word-break:break-all;margin-top:6px;font-family:ui-monospace,Consolas,monospace}
`;
  document.head.appendChild(style);
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function copyText(text: string): Promise<void> {
  if (navigator.clipboard && window.isSecureContext) {
    return navigator.clipboard.writeText(text);
  }
  const ta = document.createElement("textarea");
  ta.value = text;
  ta.style.position = "fixed";
  ta.style.opacity = "0";
  document.body.appendChild(ta);
  ta.select();
  document.execCommand("copy");
  ta.remove();
  return Promise.resolve();
}

interface ModalShell {
  overlay: HTMLDivElement;
  body: HTMLDivElement;
  close: () => void;
  onCleanup: (fn: () => void) => void;
}

function createModal(titleText: string): ModalShell {
  ensureStyles();
  document.querySelectorAll(".mqr-overlay").forEach((n) => n.remove());

  const overlay = el("div", "mqr-overlay");
  overlay.setAttribute("role", "dialog");
  overlay.setAttribute("aria-modal", "true");
  const card = el("div", "mqr-card");
  const head = el("div", "mqr-head");
  const title = el("h3", "mqr-title", titleText);
  const closeBtn = el("button", "mqr-x", "×");
  closeBtn.type = "button";
  closeBtn.setAttribute("aria-label", "关闭");
  head.append(title, closeBtn);
  const body = el("div");
  card.append(head, body);
  overlay.appendChild(card);
  document.body.appendChild(overlay);

  const cleanups: Array<() => void> = [];
  let closed = false;
  const close = (): void => {
    if (closed) return;
    closed = true;
    for (const fn of cleanups.splice(0)) {
      try {
        fn();
      } catch {
        // ignore cleanup errors
      }
    }
    window.removeEventListener("keydown", onKey, true);
    overlay.remove();
  };
  const onKey = (ev: KeyboardEvent): void => {
    if (ev.key === "Escape") {
      ev.stopPropagation();
      close();
    }
  };
  window.addEventListener("keydown", onKey, true);
  closeBtn.onclick = close;
  overlay.addEventListener("mousedown", (ev) => {
    if (ev.target === overlay) close();
  });

  return {
    overlay,
    body,
    close,
    onCleanup: (fn: () => void) => {
      cleanups.push(fn);
    },
  };
}

const CAMERA_SVG = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" style="vertical-align:-2px;margin-right:4px"><path d="M4 7h3l1.5-2h7L17 7h3a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1Z"/><circle cx="12" cy="13" r="3.5"/></svg>';

function attachQrZoom(wrap: HTMLElement, caption: HTMLElement): void {
  wrap.onclick = () => {
    const zoomed = wrap.classList.toggle("mqr-zoom");
    caption.textContent = zoomed ? "已放大 · 点击二维码还原" : "点击二维码可放大，方便手机远距离识别";
  };
}

function isOfflineQrText(text: string): boolean {
  return text.trim().startsWith(OFFLINE_PREFIX);
}

function isLanUrlText(text: string): boolean {
  const t = text.trim();
  return (t.startsWith("http://") || t.startsWith("https://")) && t.includes("#k=");
}

async function renderQrAndSelfCheck(canvas: HTMLCanvasElement, text: string): Promise<boolean> {
  await toCanvas(canvas, text, {
    errorCorrectionLevel: "M",
    margin: 2,
    width: 384,
    color: { dark: "#0b0f17", light: "#ffffff" },
  });
  // qrcode's renderer sets fixed inline style width/height in px; override them
  // so CSS percentage sizing (and click-to-zoom) works responsively.
  canvas.style.width = "100%";
  canvas.style.height = "auto";
  try {
    const probe = document.createElement("canvas");
    probe.width = canvas.width;
    probe.height = canvas.height;
    const ctx = probe.getContext("2d", { willReadFrequently: true });
    if (!ctx) return true;
    ctx.drawImage(canvas, 0, 0);
    const img = ctx.getImageData(0, 0, probe.width, probe.height);
    const decoded = jsQR(img.data, img.width, img.height, { inversionAttempts: "dontInvert" });
    return Boolean(decoded && decoded.data === text);
  } catch {
    return true;
  }
}

/** PC-side modal with both QR export tabs: offline 6-digit PIN & LAN one-time link. */
export function openQrExportModal(opts?: { defaultTab?: "offline" | "lan" }): void {
  const shell = createModal("扫码导入配置到手机");
  const isTauri = Boolean(window.__TAURI_INTERNALS__);

  const tabs = el("div", "mqr-tabs");
  const tabOffline = el("button", "mqr-tab", "离线口令码");
  tabOffline.type = "button";
  const tabLan = el("button", "mqr-tab", "局域网极速码");
  tabLan.type = "button";
  tabs.append(tabOffline, tabLan);
  const panel = el("div");
  shell.body.append(tabs, panel);

  let activeTab: "offline" | "lan" = opts?.defaultTab || "offline";
  let intervalId: ReturnType<typeof setInterval> | null = null;
  let generation = 0;

  const stopLan = (): void => {
    if (isTauri) invoke("stop_qr_lan_share").catch(() => {});
  };

  const clearTimer = (): void => {
    if (intervalId !== null) {
      clearInterval(intervalId);
      intervalId = null;
    }
  };

  shell.onCleanup(() => {
    clearTimer();
    stopLan();
  });

  async function renderOffline(): Promise<void> {
    const myGen = ++generation;
    clearTimer();
    stopLan();
    panel.replaceChildren();

    if (!isTauri) {
      panel.appendChild(el("div", "mqr-err", "当前为浏览器预览模式，请在桌面 App 内生成二维码。"));
      return;
    }
    const loading = el("div", "mqr-status", "正在加密生成离线口令二维码…");
    panel.appendChild(loading);

    let data: OfflineQrResult;
    try {
      data = await invoke<OfflineQrResult>("generate_qr_offline");
    } catch (e) {
      if (myGen !== generation) return;
      loading.className = "mqr-err";
      loading.textContent = "生成失败：" + String(e);
      return;
    }
    if (myGen !== generation) return;
    panel.replaceChildren();

    const wrap = el("div", "mqr-qr-wrap");
    const canvas = el("canvas");
    wrap.appendChild(canvas);
    const cap = el("div", "mqr-cap", "点击二维码可放大，方便手机远距离识别");
    const okLine = el("div", "mqr-ok");
    attachQrZoom(wrap, cap);
    panel.append(wrap, cap, okLine);

    const pinBox = el("div", "mqr-pin-box");
    pinBox.appendChild(el("span", "mqr-pin-label", "手机端输入口令"));
    pinBox.appendChild(el("span", "mqr-pin-num", data.pin));
    const copyPinBtn = el("button", "mqr-btn", "复制口令");
    copyPinBtn.type = "button";
    copyPinBtn.onclick = () => {
      copyText(data.pin)
        .then(() => {
          copyPinBtn.textContent = "已复制 ✓";
          setTimeout(() => { copyPinBtn.textContent = "复制口令"; }, 1500);
        })
        .catch(() => {});
    };
    pinBox.appendChild(copyPinBtn);
    panel.appendChild(pinBox);

    const timerLine = el("div", "mqr-status");
    let deadline = Math.floor(Date.now() / 1000) + data.expires_in_secs;
    const tick = (): void => {
      const left = Math.max(0, deadline - Math.floor(Date.now() / 1000));
      const mm = String(Math.floor(left / 60)).padStart(2, "0");
      const ss = String(left % 60).padStart(2, "0");
      timerLine.textContent = left > 0
        ? `有效期剩余 ${mm}:${ss} · 过期后需重新生成（一次性防截屏重放）`
        : "二维码已过期，请点击下方「重新生成」";
      timerLine.className = left > 0 ? "mqr-status" : "mqr-status exp";
    };
    tick();
    intervalId = setInterval(tick, 1000);
    panel.appendChild(timerLine);

    const btnRow = el("div", "mqr-row");
    const refreshBtn = el("button", "mqr-btn primary", "重新生成");
    refreshBtn.type = "button";
    refreshBtn.onclick = () => { renderOffline().catch(() => {}); };
    const copyQrBtn = el("button", "mqr-btn", "复制二维码文本");
    copyQrBtn.type = "button";
    copyQrBtn.onclick = () => {
      copyText(data.qr_text)
        .then(() => {
          copyQrBtn.textContent = "已复制 ✓";
          setTimeout(() => { copyQrBtn.textContent = "复制二维码文本"; }, 1500);
        })
        .catch(() => {});
    };
    btnRow.append(refreshBtn, copyQrBtn);
    panel.appendChild(btnRow);

    panel.appendChild(el(
      "div",
      "mqr-hint",
      "离线口令码：无需同一 Wi-Fi，内容包含 AK/SK、Region、大模型 API Key/模型与 Prometheus 实例。二维码里只有密文、不含口令，请把 6 位口令单独告诉手机端输入（切勿把口令和二维码截图一起发给别人）。",
    ));

    renderQrAndSelfCheck(canvas, data.qr_text)
      .then((ok) => {
        if (myGen !== generation) return;
        okLine.textContent = ok ? "✓ 自检通过：二维码编码可被正常识别" : "二维码已生成，建议适当放大屏幕方便手机识别";
        if (!ok) okLine.className = "mqr-warn";
      })
      .catch((e) => {
        if (myGen !== generation) return;
        okLine.className = "mqr-err";
        okLine.textContent = "绘制二维码失败：" + String(e);
      });
  }

  async function renderLan(): Promise<void> {
    const myGen = ++generation;
    clearTimer();
    panel.replaceChildren();

    if (!isTauri) {
      panel.appendChild(el("div", "mqr-err", "当前为浏览器预览模式，请在桌面 App 内生成二维码。"));
      return;
    }
    const loading = el("div", "mqr-status", "正在开启一次性局域网加密传输通道…");
    panel.appendChild(loading);

    let data: LanStartResult;
    try {
      data = await invoke<LanStartResult>("start_qr_lan_share");
    } catch (e) {
      if (myGen !== generation) return;
      loading.className = "mqr-err";
      loading.textContent = "开启失败：" + String(e);
      return;
    }
    if (myGen !== generation) {
      stopLan();
      return;
    }
    panel.replaceChildren();

    const wrap = el("div", "mqr-qr-wrap");
    const canvas = el("canvas");
    wrap.appendChild(canvas);
    const cap = el("div", "mqr-cap", "点击二维码可放大 · 手机对准即可免口令导入");
    attachQrZoom(wrap, cap);
    panel.append(wrap, cap);

    const statusLine = el("div", "mqr-status", "等待手机扫码…");
    panel.appendChild(statusLine);

    const refreshBtn = el("button", "mqr-btn primary", "重新生成链接");
    refreshBtn.type = "button";
    refreshBtn.onclick = () => { renderLan().catch(() => {}); };
    const row = el("div", "mqr-row");
    row.appendChild(refreshBtn);
    panel.appendChild(row);

    const details = el("details");
    details.style.marginTop = "8px";
    const summary = el("summary", "mqr-hint", "查看链接地址（供手动粘贴导入）");
    summary.style.cursor = "pointer";
    details.append(summary, el("div", "mqr-url", data.url));
    panel.appendChild(details);

    panel.appendChild(el(
      "div",
      "mqr-hint",
      "局域网极速码：免输口令、全量导入（含阈值规则、模型 Key、AK/SK）。要求手机与电脑在同一 Wi-Fi/局域网；若 Windows 弹出防火墙提示，请勾选「专用网络」允许。密钥放在链接 # 之后，只在手机本地解密，不会通过网络发送；链接 2 分钟内一次性有效，领完即关闭端口。",
    ));

    renderQrAndSelfCheck(canvas, data.url)
      .then((ok) => {
        if (myGen !== generation || !ok) return;
      })
      .catch(() => {});

    const poll = async (): Promise<void> => {
      if (myGen !== generation) return;
      try {
        const st = await invoke<LanStatusResult>("get_qr_lan_share_status");
        if (myGen !== generation) return;
        if (st.served) {
          statusLine.className = "mqr-status ok";
          statusLine.textContent = "✓ 手机已领取配置，临时端口已关闭！请在手机上确认导入成功。";
          clearTimer();
          return;
        }
        if (!st.active || st.seconds_left === 0) {
          statusLine.className = "mqr-status exp";
          statusLine.textContent = "链接已过期（2 分钟未使用），请点击「重新生成链接」。";
          clearTimer();
          return;
        }
        statusLine.className = "mqr-status";
        statusLine.textContent = `等待手机扫码领取…（剩余 ${st.seconds_left} 秒，同一 Wi-Fi 下免输口令）`;
      } catch {
        // transient invoke error: keep polling until timer cleared
      }
    };
    poll().catch(() => {});
    intervalId = setInterval(() => { poll().catch(() => {}); }, 1000);
  }

  function syncTabs(): void {
    tabOffline.classList.toggle("active", activeTab === "offline");
    tabLan.classList.toggle("active", activeTab === "lan");
    if (activeTab === "offline") renderOffline().catch(() => {});
    else renderLan().catch(() => {});
  }

  tabOffline.onclick = () => { if (activeTab !== "offline") { activeTab = "offline"; syncTabs(); } };
  tabLan.onclick = () => { if (activeTab !== "lan") { activeTab = "lan"; syncTabs(); } };
  syncTabs();
}

/** Phone / receiver modal: scans camera frames via jsQR, prompts PIN for offline codes,
 * downloads & decrypts directly for LAN codes, and offers manual paste fallback. */
export function openQrImportModal(opts?: QrImportOptions): void {
  const shell = createModal("扫码导入配置");
  const isTauri = Boolean(window.__TAURI_INTERNALS__);

  let stream: MediaStream | null = null;
  let rafId: number | null = null;
  let scanning = false;
  let busy = false;
  let pendingOfflineText = "";
  let lastHandledText = "";
  let lastHandledAt = 0;

  const camWrap = el("div");
  const errBox = el("div", "mqr-err");
  errBox.hidden = true;
  const statusBox = el("div", "mqr-status", "对准电脑屏幕上的二维码即可自动识别");
  statusBox.hidden = true;

  const pinBox = el("div");
  pinBox.hidden = true;
  const pasteWrap = el("div");
  const ta = el("textarea", "mqr-textarea");
  ta.placeholder = "也可直接粘贴二维码文本（MIMONQR1:...）或局域网链接（http://...#k=...）";
  const pasteBtn = el("button", "mqr-btn primary block", "解析并导入");
  pasteBtn.type = "button";
  pasteBtn.style.marginTop = "8px";
  pasteWrap.append(
    el("div", "mqr-divider", "手动粘贴兜底"),
    ta,
    pasteBtn,
  );

  shell.body.append(camWrap, statusBox, errBox, pinBox, pasteWrap);

  function setErr(msg: string): void {
    errBox.hidden = !msg;
    errBox.textContent = msg;
  }

  function stopCamera(): void {
    scanning = false;
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (stream) {
      stream.getTracks().forEach((t) => t.stop());
      stream = null;
    }
    renderCamIdle();
  }

  function renderCamIdle(): void {
    camWrap.replaceChildren();
    const startBtn = el("button", "mqr-btn primary block");
    startBtn.type = "button";
    startBtn.innerHTML = CAMERA_SVG + "打开相机扫码";
    startBtn.onclick = () => { startCamera().catch(() => {}); };
    camWrap.appendChild(startBtn);
  }

  shell.onCleanup(() => {
    stopCamera();
  });

  async function startCamera(): Promise<void> {
    setErr("");
    if (!navigator.mediaDevices || typeof navigator.mediaDevices.getUserMedia !== "function") {
      setErr("当前环境不支持网页摄像头调用，请使用下方「手动粘贴」导入。");
      renderCamIdle();
      return;
    }
    renderCamIdle();
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        audio: false,
        video: { facingMode: { ideal: "environment" } },
      });
    } catch (e1) {
      try {
        stream = await navigator.mediaDevices.getUserMedia({ audio: false, video: true });
      } catch (e2) {
        setErr(`无法打开相机（${String(e2 || e1)}）。请在手机系统设置中允许 mi-monitor 使用相机权限，或使用下方粘贴导入。`);
        renderCamIdle();
        return;
      }
    }

    camWrap.replaceChildren();
    const box = el("div", "mqr-cam-box");
    const video = el("video");
    video.setAttribute("playsinline", "true");
    video.setAttribute("muted", "true");
    video.muted = true;
    video.autoplay = true;
    video.srcObject = stream;
    const reticle = el("div", "mqr-reticle");
    box.append(video, reticle);
    const stopBtn = el("button", "mqr-btn block", "关闭相机");
    stopBtn.type = "button";
    stopBtn.style.marginTop = "8px";
    stopBtn.onclick = () => stopCamera();
    camWrap.append(box, stopBtn);

    statusBox.hidden = false;
    statusBox.className = "mqr-status";
    statusBox.textContent = "正在取景识别…请将二维码完整放入绿框内";

    try {
      await video.play();
    } catch {
      // autoplay with muted + playsinline usually succeeds; frames loop still checks readyState
    }

    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    scanning = true;
    let lastFrameAt = 0;

    const loop = (now: number): void => {
      if (!scanning || !stream) return;
      rafId = requestAnimationFrame(loop);
      if (busy || now - lastFrameAt < 120) return; // ~8 fps decode is plenty
      lastFrameAt = now;
      if (video.readyState < 2 || !video.videoWidth || !video.videoHeight || !ctx) return;

      const w = video.videoWidth;
      const h = video.videoHeight;
      // Cap longest side to 960px to keep decode fast on mobile CPUs.
      const scale = Math.min(1, 960 / Math.max(w, h));
      const dw = Math.max(1, Math.round(w * scale));
      const dh = Math.max(1, Math.round(h * scale));
      canvas.width = dw;
      canvas.height = dh;
      ctx.drawImage(video, 0, 0, dw, dh);
      try {
        const img = ctx.getImageData(0, 0, dw, dh);
        const code = jsQR(img.data, dw, dh, { inversionAttempts: "attemptBoth" });
        if (code && code.data) {
          handleCandidate(code.data).catch(() => {});
        }
      } catch {
        // ignore per-frame decode hiccups
      }
    };
    rafId = requestAnimationFrame(loop);
  }

  async function handleCandidate(raw: string): Promise<void> {
    const text = raw.trim();
    if (!text || busy) return;
    const nowMs = Date.now();
    if (text === lastHandledText && nowMs - lastHandledAt < 3500) return;
    lastHandledText = text;
    lastHandledAt = nowMs;
    setErr("");

    if (isOfflineQrText(text)) {
      stopCamera();
      showPinPrompt(text);
      return;
    }
    if (isLanUrlText(text)) {
      stopCamera();
      await runLanImport(text);
      return;
    }
    // Some scanner apps/QR generators wrap URLs or prefixes; if it has MIMONQR1 anywhere handle it.
    if (text.includes(OFFLINE_PREFIX)) {
      const idx = text.indexOf(OFFLINE_PREFIX);
      stopCamera();
      showPinPrompt(text.slice(idx));
      return;
    }

    statusBox.hidden = false;
    statusBox.className = "mqr-warn";
    statusBox.textContent = "扫到的是非本应用配置二维码，请对准电脑「配置二维码」窗口中的码。";
  }

  function showPinPrompt(qrText: string): void {
    pendingOfflineText = qrText;
    pinBox.hidden = false;
    pasteWrap.hidden = true;
    pinBox.replaceChildren();
    setErr("");

    const wrap = el("div");
    wrap.style.cssText = "background:#151820;border:1px solid #323845;border-radius:10px;padding:12px;margin:8px 0";
    wrap.appendChild(el("div", "mqr-title", "请输入 6 位数字口令"));
    wrap.appendChild(el("div", "mqr-hint", "离线口令码已识别。请输入电脑屏幕二维码下方显示的 6 位数字（口令不在二维码中）。"));
    const shortTxt = qrText.slice(0, 26) + "…" + qrText.slice(-8);
    wrap.appendChild(el("div", "mqr-mask", shortTxt));

    const input = el("input", "mqr-input");
    input.type = "password";
    input.inputMode = "numeric";
    input.maxLength = 6;
    input.placeholder = "6 位数字口令";
    input.autocomplete = "off";

    const errLine = el("div", "mqr-err");
    errLine.hidden = true;
    const okBtn = el("button", "mqr-btn primary block", "解密并导入");
    okBtn.type = "button";
    okBtn.style.marginTop = "10px";
    const cancelBtn = el("button", "mqr-btn block", "重新扫码");
    cancelBtn.type = "button";
    cancelBtn.style.marginTop = "6px";

    async function submitPin(): Promise<void> {
      const pin = input.value.trim();
      if (pin.length !== 6 || !/^\d{6}$/.test(pin)) {
        errLine.hidden = false;
        errLine.textContent = "请输入 6 位数字口令";
        return;
      }
      if (!isTauri) {
        errLine.hidden = false;
        errLine.textContent = "当前为预览模式，请在 App 内导入";
        return;
      }
      busy = true;
      okBtn.disabled = true;
      okBtn.textContent = "正在解密导入…";
      errLine.hidden = true;
      try {
        const msg = await invoke<string>("import_qr_offline", { text: pendingOfflineText, pin });
        pinBox.hidden = true;
        opts?.onImported?.(msg);
        showSuccess(msg);
      } catch (e) {
        errLine.hidden = false;
        errLine.textContent = String(e).replace(/^Error:\s*/, "");
        input.focus();
        input.select();
      } finally {
        busy = false;
        okBtn.disabled = false;
        okBtn.textContent = "解密并导入";
      }
    }

    okBtn.onclick = () => { submitPin().catch(() => {}); };
    input.onkeydown = (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        submitPin().catch(() => {});
      }
    };
    cancelBtn.onclick = () => {
      pinBox.hidden = true;
      pendingOfflineText = "";
      pasteWrap.hidden = false;
      startCamera().catch(() => {});
    };

    wrap.append(input, errLine, okBtn, cancelBtn);
    pinBox.appendChild(wrap);
    setTimeout(() => input.focus(), 60);
  }

  async function runLanImport(url: string): Promise<void> {
    if (!isTauri) {
      setErr("当前为预览模式，请在 App 内导入。");
      return;
    }
    busy = true;
    pasteBtn.disabled = true;
    statusBox.hidden = false;
    statusBox.className = "mqr-status";
    statusBox.textContent = "正在通过局域网从电脑下载加密配置并在本地解密（约 1～3 秒）…";
    setErr("");
    try {
      const msg = await invoke<string>("import_qr_lan_url", { url });
      opts?.onImported?.(msg);
      showSuccess(msg);
    } catch (e) {
      statusBox.hidden = true;
      setErr(String(e).replace(/^Error:\s*/, ""));
    } finally {
      busy = false;
      pasteBtn.disabled = false;
    }
  }

  function showSuccess(msg: string): void {
    stopCamera();
    shell.body.replaceChildren();
    shell.body.appendChild(el("div", "mqr-success", "✓ 导入成功\n" + msg));
    const doneBtn = el("button", "mqr-btn primary block", "完成");
    doneBtn.type = "button";
    doneBtn.onclick = shell.close;
    shell.body.appendChild(doneBtn);
  }

  pasteBtn.onclick = () => {
    const val = ta.value.trim();
    if (!val) {
      setErr("请先粘贴二维码文本或局域网链接，或点击上方按钮打开相机扫码。");
      return;
    }
    handleCandidate(val).catch(() => {});
  };

  renderCamIdle();
  if (opts?.autoStartCamera !== false) {
    startCamera().catch(() => {});
  }
}