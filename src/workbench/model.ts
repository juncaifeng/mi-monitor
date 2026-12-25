import type {
  AlertFilters,
  AlertItem,
  Category,
  HistorySample,
  SevGroup,
  WbAlert,
} from "./types";

export const esc = (s: unknown): string =>
  String(s ?? "").replace(/[&<>"']/g, (c) =>
    ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] || c,
  );

export const clamp = (v: number, lo: number, hi: number): number =>
  Math.min(hi, Math.max(lo, v));

export const uid = (): string =>
  Math.random().toString(36).slice(2, 10) + Date.now().toString(36).slice(-4);

const P: Record<string, string> = {
  sparkles: '<path d="M12 3.5 13.8 9l5.7 1.8-5.7 1.8L12 18.5l-1.8-5.9L4.5 10.8 10.2 9 12 3.5Z"/><path d="M19 16.5v4M17 18.5h4"/>',
  cpu: '<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9.5" y="9.5" width="5" height="5" rx="1"/><path d="M9 2.5V6M15 2.5V6M9 18v3.5M15 18v3.5M2.5 9H6M2.5 15H6M18 9h3.5M18 15h3.5"/>',
  memory: '<rect x="2.5" y="7" width="19" height="10" rx="2"/><path d="M6 10v4M10 10v4M14 10v4M18 10v4M6 17v3M18 17v3"/>',
  disk: '<rect x="3" y="4.5" width="18" height="7" rx="2"/><rect x="3" y="12.5" width="18" height="7" rx="2"/><path d="M6.5 8h.01M6.5 16h.01M11 8h6M11 16h6"/>',
  network: '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.4 2.3 3.7 5.2 3.7 8.5s-1.3 6.2-3.7 8.5c-2.4-2.3-3.7-5.2-3.7-8.5S9.6 5.8 12 3.5Z"/>',
  mq: '<path d="M4 7.5 12 4l8 3.5-8 3.5-8-3.5Z"/><path d="M4 12l8 3.5 8-3.5M4 16.5 12 20l8-3.5"/>',
  db: '<ellipse cx="12" cy="5.5" rx="7.5" ry="3"/><path d="M4.5 5.5v6c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3v-6M4.5 11.5v6c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3v-6"/>',
  app: '<path d="M3.5 12h4l2.5-6.5L13 17l2.5-5h5"/><circle cx="19" cy="5" r="1.5"/>',
  chevron: '<path d="M9 6l6 6-6 6"/>',
  left: '<path d="M15 6l-6 6 6 6"/>',
  check: '<path d="M4.5 12.5l5 5 10-11"/>',
  clock: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>',
  loader: '<path d="M12 3.5a8.5 8.5 0 1 0 8.5 8.5"/>',
  x: '<path d="M5 5l14 14M19 5 5 19"/>',
  checkCircle: '<circle cx="12" cy="12" r="8.5"/><path d="m8.5 12.2 2.4 2.4 4.6-5"/>',
  alertCircle: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12M12 15.5h.01"/>',
  external: '<path d="M14 4h6v6M20 4l-9 9"/><path d="M18 13v5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h5"/>',
};

export const icon = (name: string, size = 16): string =>
  `<svg class="od-icon" viewBox="0 0 24 24" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${P[name] || ""}</svg>`;

export const CATS: Record<Category, { name: string; icon: string; color: string }> = {
  cpu: { name: "CPU", icon: "cpu", color: "var(--c-cpu)" },
  memory: { name: "内存", icon: "memory", color: "var(--c-mem)" },
  disk: { name: "磁盘", icon: "disk", color: "var(--c-disk)" },
  network: { name: "网络", icon: "network", color: "var(--c-net)" },
  mq: { name: "消息队列", icon: "mq", color: "var(--c-mq)" },
  db: { name: "数据库", icon: "db", color: "var(--c-db)" },
  app: { name: "应用异常", icon: "app", color: "var(--c-app)" },
};

export const CAT_ORDER: Category[] = [
  "cpu",
  "memory",
  "disk",
  "network",
  "mq",
  "db",
  "app",
];

export const SEV_META: Record<SevGroup, { color: string; label: string }> = {
  P1: { color: "var(--p1)", label: "P1" },
  P2: { color: "var(--p2)", label: "P2" },
  P3: { color: "var(--p3)", label: "P3" },
  P4: { color: "var(--p4)", label: "P4" },
  ERR: { color: "#ff7b72", label: "规则报错" },
};

export const SEV_RANK: Record<SevGroup, number> = {
  P1: 0,
  P2: 1,
  P3: 2,
  P4: 3,
  ERR: 4,
};

export function classifyAlert(a: AlertItem): Category {
  const hay = `${a.title || ""} ${a.detail || ""} ${a.instance || ""}`.toLowerCase();
  if (/rabbitmq|\bmq\b|amqp|消息队列|队列积压|队列|queue|consumer|消费延迟|消息堆积|积压/.test(hay)) return "mq";
  if (/disk|磁盘|iops|io_?wait|iowait|inode|分区|存储空间|filesystem/.test(hay)) return "disk";
  if (/rds|mysql|redis|polardb|postgres|数据库|慢查询|slow_?query|连接数|死锁|innodb/.test(hay)) return "db";
  if (/memory|\bmem\b|内存|swap|oom|堆内存|heap|\bgc\b/.test(hay)) return "memory";
  if (/\bcpu\b|cpuutilization|loadaverage|系统负载|负载/.test(hay)) return "cpu";
  if (/网络|带宽|丢包|packet|bandwidth|eip|slb|重传|ping/.test(hay)) return "network";
  return "app";
}

export function extractReading(detail: string | null | undefined): { num: number; thr: number | null; unit: string; valueText: string; thresholdText: string | null } | null {
  if (!detail) return null;
  const unitPat = "(%|ms|s|条|次|Mbps|Gbps|MB|GB|个)?";
  const valRe = new RegExp(`(?:当前值|当前为|实测值|current(?:\\s*value)?|value)\\s*[:：=为]?\\s*(-?\\d+(?:\\.\\d+)?)\\s*${unitPat}`, "i");
  const thrRe = new RegExp(`(?:报警阈值|阈值|threshold)\\s*[:：=为]?\\s*(>=|>|<=|<)?\\s*(-?\\d+(?:\\.\\d+)?)\\s*${unitPat}`, "i");
  let vm = valRe.exec(detail);
  if (!vm) {
    const cn = /(?:消息数|积压数|积压|当前值为|使用率|占比|数量为)s*[:：=]?s*(-?d+(?:.d+)?)s*(%|ms|s|条|次|Mbps)?/.exec(detail);
    if (cn) vm = [cn[0], cn[1], cn[2] || ""] as unknown as RegExpExecArray;
  }
  if (!vm) {
    const alt = /(-?d+(?:.d+)?s*(?:%|ms|条|次))s*(?:>|>=|超过|超出|高于)/.exec(detail);
    if (alt) {
      const n = parseFloat(alt[1]);
      const u = (alt[2] || "").trim();
      vm = [alt[0], String(n), u || undefined] as unknown as RegExpExecArray;
    }
  }
  const tm = thrRe.exec(detail);
  if (!vm) return null;
  const num = parseFloat(vm[1]);
  const unit = (vm[2] || "").trim();
  const valueText = `${num}${unit}`;
  if (!Number.isFinite(num)) return null;
  if (!tm) return { num, thr: null, unit, valueText, thresholdText: null };
  const thr = parseFloat(tm[2]);
  const tUnit = (tm[3] || unit || "").trim();
  if (!Number.isFinite(thr)) return { num, thr: null, unit, valueText, thresholdText: null };
  return { num, thr, unit, valueText, thresholdText: `${tm[1] ? tm[1] + " " : ""}${thr}${tUnit}` };
}

export function sevGroupOf(a: AlertItem): SevGroup {
  if (a.status === "error") return "ERR";
  if (a.severity === "P1" || a.severity === "P2" || a.severity === "P3" || a.severity === "P4") {
    return a.severity;
  }
  return "P4";
}

export function fmtTsFull(ts: number): string {
  if (!ts) return "—";
  const d = new Date(ts * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function fmtTimeShort(ts: number): string {
  if (!ts) return "--:--";
  const d = new Date(ts * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function fmtRelativeTime(tsSec: number): string {
  if (!tsSec) return "";
  const diff = Date.now() - tsSec * 1000;
  if (diff < 60_000) return "刚刚";
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} 小时前`;
  return new Date(tsSec * 1000).toLocaleDateString("zh-CN", { month: "2-digit", day: "2-digit" });
}

export function durText(minutes: number): string {
  const m = Math.max(0, Math.round(minutes));
  if (m >= 60) return `${Math.floor(m / 60)} 小时 ${m % 60} 分`;
  return `${m} 分钟`;
}

export function fmtDurShort(minutes: number): string {
  const m = Math.max(0, Math.round(minutes));
  if (m >= 60) return `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m`;
  return `${m}m`;
}

export function toWbAlert(a: AlertItem, nowSec: number): WbAlert {
  const ruleError = a.status === "error";
  const sourceUpper = a.source.toUpperCase();
  const groupKey = `${a.source}|${a.title}|${a.instance || ""}|${a.severity}`;
  const activeLike = a.status === "active" || a.status === "firing";
  const statusLabel = ruleError
    ? "规则报错"
    : a.status === "active" || a.status === "firing"
      ? "触发中"
      : a.status === "resolved"
        ? "已恢复"
        : a.status === "silenced"
          ? "已静默"
          : a.status;
  const sevGroup = sevGroupOf(a);
  const sevText = ruleError ? "ERR" : a.severity.toUpperCase();
  const category = classifyAlert(a);
  const minutes = Math.max(0, (nowSec - a.ts) / 60);
  const r = ruleError ? null : extractReading(a.detail);
  const detailText = (a.detail || "").trim();
  const valueText = ruleError
    ? detailText || "规则报错"
    : r
      ? r.valueText
      : statusLabel;
  const thresholdText = r && r.thresholdText !== null ? r.thresholdText : null;
  const reading =
    r && r.thr !== null
      ? {
          num: r.num,
          thr: r.thr,
          unit: r.unit,
          valueText: r.valueText,
          thresholdText: r.thresholdText || String(r.thr),
        }
      : null;

  return {
    raw: a,
    uid: a.id,
    groupKey,
    sevGroup,
    sevText,
    category,
    sourceUpper,
    statusLabel,
    activeLike,
    ruleError,
    instanceText: a.instance || "—",
    subText: detailText ? detailText.slice(0, 64) : sourceUpper,
    valueText,
    thresholdText,
    reading,
    durationText: ruleError ? "15m 窗" : fmtDurShort(minutes),
    tsText: fmtTsFull(a.ts),
  };
}

export function sevBadge(a: WbAlert): string {
  const cls =
    a.sevGroup === "ERR" ? "err" : a.sevGroup.toLowerCase();
  return `<span class="sev ${cls}">${esc(a.sevText)}</span>`;
}

export function catTag(a: WbAlert): string {
  const meta = CATS[a.category];
  return `<span class="cat-tag" style="--c:${meta.color}"><i></i>${meta.name}</span>`;
}

export function sparkline(vals: number[], color: string, w = 60, h = 20): string {
  const series = vals.length >= 2 ? vals : [vals[0] ?? 0, vals[0] ?? 0];
  const max = Math.max(...series);
  const min = Math.min(...series);
  const span = max - min || 1;
  const pts = series.map((v, i) => [
    (i / (series.length - 1)) * w,
    h - 2 - ((v - min) / span) * (h - 4),
  ]);
  const d = pts.map((p, i) => `${i ? "L" : "M"}${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join(" ");
  return `<svg class="spark" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" aria-hidden="true"><path d="${d}" fill="none" stroke="${color}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
}

export function defaultFilters(): AlertFilters {
  return {
    cat: "all",
    sevs: new Set(),
    source: "all",
    status: "all",
    q: "",
    sort: "severity",
  };
}

export function matchesFilter(
  a: WbAlert,
  f: AlertFilters,
  mutedUntil: Record<string, number>,
  nowSec: number,
  ignore?: "cat" | "sev" | "source",
): boolean {
  if (ignore !== "cat" && f.cat !== "all" && a.category !== f.cat) return false;
  if (ignore !== "sev" && f.sevs.size && !f.sevs.has(a.sevGroup)) return false;
  if (ignore !== "source" && f.source !== "all" && a.raw.source !== f.source) return false;
  if (f.status !== "all") {
    if (f.status === "firing" && !a.activeLike) return false;
    if (f.status !== "firing" && a.raw.status !== f.status) return false;
  }
  if (f.q) {
    const hay = `${a.raw.title} ${a.raw.instance || ""} ${a.raw.detail || ""} ${a.raw.id}`.toLowerCase();
    if (!hay.includes(f.q.toLowerCase())) return false;
  }
  void mutedUntil;
  void nowSec;
  return true;
}

export function filterAndSort(
  list: WbAlert[],
  f: AlertFilters,
  mutedUntil: Record<string, number>,
  nowSec: number,
): WbAlert[] {
  const out = list.filter((a) => matchesFilter(a, f, mutedUntil, nowSec));
  out.sort((x, y) => {
    const mx = (mutedUntil[x.uid] || 0) > nowSec ? 1 : 0;
    const my = (mutedUntil[y.uid] || 0) > nowSec ? 1 : 0;
    if (mx !== my) return mx - my;
    if (f.sort === "duration") return (nowSec - y.raw.ts) - (nowSec - x.raw.ts);
    if (f.sort === "recent") return y.raw.ts - x.raw.ts;
    return SEV_RANK[x.sevGroup] - SEV_RANK[y.sevGroup] || y.raw.ts - x.raw.ts;
  });
  return out;
}

export function countByCat(list: WbAlert[]): Record<Category, number> {
  const out: Record<Category, number> = { cpu: 0, memory: 0, disk: 0, network: 0, mq: 0, db: 0, app: 0 };
  list.forEach((a) => { out[a.category] = (out[a.category] || 0) + 1; });
  return out;
}

const HIST_KEY = "mi-workbench.history.v1";
export function loadHistory(): HistorySample[] {
  try {
    const raw = localStorage.getItem(HIST_KEY);
    if (!raw) return [];
    const arr = JSON.parse(raw);
    if (!Array.isArray(arr)) return [];
    const cutoff = Date.now() / 1000 - 7 * 86400;
    return arr.filter((x) => x && typeof x.ts === "number" && x.ts >= cutoff);
  } catch {
    return [];
  }
}

export function saveHistory(list: HistorySample[]): void {
  try {
    localStorage.setItem(HIST_KEY, JSON.stringify(list.slice(-2000)));
  } catch {
    // ignore quota errors
  }
}

const MUTE_KEY = "mi-workbench.muted.v1";
export function loadMuted(): Record<string, number> {
  try {
    const raw = localStorage.getItem(MUTE_KEY);
    const obj = raw ? JSON.parse(raw) : {};
    const nowSec = Date.now() / 1000;
    const out: Record<string, number> = {};
    for (const [k, v] of Object.entries(obj)) {
      if (typeof v === "number" && v > nowSec) out[k] = v;
    }
    return out;
  } catch {
    return {};
  }
}

export function saveMuted(obj: Record<string, number>): void {
  try {
    localStorage.setItem(MUTE_KEY, JSON.stringify(obj));
  } catch {
    // ignore
  }
}

export function maskAk(ak: string): string {
  if (!ak) return "未配置";
  if (ak.length <= 8) return ak.slice(0, 2) + "****";
  return `${ak.slice(0, 6)}${"•".repeat(8)}${ak.slice(-4)}`;
}
