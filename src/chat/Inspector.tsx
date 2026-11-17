import { useEffect, useState } from "react";
import { Button, Empty, Input, Select, Spin, Tag } from "antd";
import { CopyOutlined, ReloadOutlined, SearchOutlined } from "@ant-design/icons";
import { api, type ApiOptions } from "./api";
import type { AgentAlert } from "./types";

const SEVERITIES = [
  { value: "all", label: "全部级别" },
  { value: "P1", label: "P1" },
  { value: "P2", label: "P2" },
  { value: "P3", label: "P3" },
  { value: "P4", label: "P4" },
];

const STATUSES = [
  { value: "all", label: "全部状态" },
  { value: "active", label: "活跃" },
  { value: "firing", label: "触发中" },
  { value: "resolved", label: "已恢复" },
  { value: "error", label: "执行报错" },
];

function fmtTs(ts: number): string {
  if (!ts) return "--";
  const d = new Date(ts * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function fmtTime(ts: number | string): string {
  const n = typeof ts === "string" ? Number(ts) : ts;
  if (!n || Number.isNaN(n)) return "--";
  const d = new Date(n > 1e12 ? n : n * 1000);
  const pad = (x: number) => String(x).padStart(2, "0");
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function Inspector({
  opts,
  attached,
  onToggle,
  onNotice,
}: {
  opts: ApiOptions;
  attached: AgentAlert[];
  onToggle: (alert: AgentAlert) => void;
  onNotice: (message: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [severity, setSeverity] = useState("all");
  const [status, setStatus] = useState("all");
  const [alerts, setAlerts] = useState<AgentAlert[]>([]);
  const [alertLoading, setAlertLoading] = useState(false);
  const [alertError, setAlertError] = useState("");

  const [tab, setTab] = useState<"logs" | "metrics" | "traces">("logs");
  const [obs, setObs] = useState<any>(null);
  const [obsLoading, setObsLoading] = useState(false);
  const [obsError, setObsError] = useState("");
  const [promQuery, setPromQuery] = useState("");
  const [service, setService] = useState("");
  const [logProject, setLogProject] = useState("");
  const [logStore, setLogStore] = useState("");
  const [logQuery, setLogQuery] = useState("");

  const primary = attached[0] ?? null;

  async function loadAlerts() {
    setAlertLoading(true);
    setAlertError("");
    try {
      const list = await api.searchAlerts(opts, query);
      setAlerts(list);
    } catch (e) {
      setAlertError(String(e));
    } finally {
      setAlertLoading(false);
    }
  }

  async function loadObs(override?: Partial<Record<string, string>>) {
    if (!primary) return;
    setObsLoading(true);
    setObsError("");
    try {
      const params: Record<string, string | number> = {
        alert_id: primary.id,
        minutes: 30,
      };
      if (tab === "logs") {
        params.limit = 50;
        if (logProject) params.project = logProject;
        if (logStore) params.logstore = logStore;
        if (logQuery) params.query = logQuery;
      } else if (tab === "metrics") {
        const q = override?.prom_query ?? promQuery;
        if (q) params.prom_query = q;
      } else {
        params.limit = 20;
        const svc = override?.service ?? service;
        if (svc) params.service = svc;
      }
      const data = await api.observability(opts, tab, params);
      setObs(data);
      if (tab === "metrics" && data?.query && !promQuery) setPromQuery(data.query);
    } catch (e) {
      setObsError(String(e));
    } finally {
      setObsLoading(false);
    }
  }

  useEffect(() => {
    void loadAlerts();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    setObs(null);
    setObsError("");
    if (primary) void loadObs();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [primary?.id, tab]);

  const filtered = alerts.filter(
    (alert) =>
      (severity === "all" || alert.severity === severity) &&
      (status === "all" || alert.status === status),
  );

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      onNotice("已复制");
    } catch {
      onNotice("复制失败");
    }
  }

  return (
    <aside className="inspector">
      <section className="alerts-pane">
        <div className="pane-head">
          <span>告警</span>
          <Button
            size="small"
            type="text"
            icon={<ReloadOutlined />}
            loading={alertLoading}
            onClick={() => void loadAlerts()}
          />
        </div>
        <div className="alert-filters">
          <Input
            size="small"
            value={query}
            placeholder="搜索告警，回车查询"
            prefix={<SearchOutlined />}
            onChange={(event) => setQuery(event.target.value)}
            onPressEnter={() => void loadAlerts()}
          />
          <div className="filter-row">
            <Select
              size="small"
              value={severity}
              options={SEVERITIES}
              onChange={setSeverity}
            />
            <Select
              size="small"
              value={status}
              options={STATUSES}
              onChange={setStatus}
            />
          </div>
        </div>
        {alertError && <div className="pane-error">{alertError}</div>}
        <div className="alert-list">
          {alertLoading ? (
            <div className="pane-loading"><Spin size="small" /></div>
          ) : filtered.length === 0 ? (
            <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无告警" />
          ) : (
            filtered.map((alert) => {
              const checked = attached.some((item) => item.id === alert.id);
              return (
                <button
                  key={alert.id}
                  className={`alert-row ${checked ? "checked" : ""}`}
                  title={alert.title}
                  onClick={() => onToggle(alert)}
                >
                  <span className={`sev ${alert.severity.toLowerCase()}`}>
                    {alert.severity}
                  </span>
                  <span className="ar-main">
                    <span className="ar-title">{alert.title}</span>
                    <span className="ar-meta">
                      {alert.source.toUpperCase()} · {alert.status} · {fmtTs(alert.ts)}
                    </span>
                  </span>
                  <span className="ar-check">{checked ? "✓" : ""}</span>
                </button>
              );
            })
          )}
        </div>
      </section>

      <section className="obs-pane">
        <div className="pane-head">
          <span>可观测</span>
          <Button
            size="small"
            type="text"
            icon={<ReloadOutlined />}
            loading={obsLoading}
            disabled={!primary}
            onClick={() => void loadObs()}
          />
        </div>
        <div className="obs-tabs">
          {(["logs", "metrics", "traces"] as const).map((key) => (
            <button
              key={key}
              className={`obs-tab ${tab === key ? "active" : ""}`}
              onClick={() => setTab(key)}
            >
              {key === "logs" ? "日志" : key === "metrics" ? "指标" : "链路"}
            </button>
          ))}
        </div>
        {!primary ? (
          <div className="pane-empty">在右上选择一条告警，查看日志 / 指标 / 链路</div>
        ) : obsLoading ? (
          <div className="pane-loading"><Spin size="small" /></div>
        ) : obsError ? (
          <div className="pane-error">{obsError}</div>
        ) : tab === "logs" ? (
          <LogsView
            obs={obs}
            copy={copy}
            project={logProject}
            logstore={logStore}
            query={logQuery}
            setProject={setLogProject}
            setLogstore={setLogStore}
            setQuery={setLogQuery}
            run={() => void loadObs()}
          />
        ) : tab === "metrics" ? (
          <MetricsView
            obs={obs}
            promQuery={promQuery}
            setPromQuery={setPromQuery}
            run={() => void loadObs()}
          />
        ) : (
          <TracesView
            obs={obs}
            service={service}
            setService={setService}
            run={() => void loadObs()}
            copy={copy}
          />
        )}
      </section>
    </aside>
  );
}

function LogsView({
  obs,
  copy,
  project,
  logstore,
  query,
  setProject,
  setLogstore,
  setQuery,
  run,
}: {
  obs: any;
  copy: (text: string) => void;
  project: string;
  logstore: string;
  query: string;
  setProject: (v: string) => void;
  setLogstore: (v: string) => void;
  setQuery: (v: string) => void;
  run: () => void;
}) {
  if (!obs) return <div className="pane-empty">暂无数据</div>;
  const rows: any[] = obs.rows ?? [];
  const hint = obs.hint || (obs.error ? String(obs.error) : "");
  return (
    <div className="obs-body">
      {hint && (
        <div className="obs-hint">
          {hint}
          <div className="obs-inputs">
            <Input size="small" value={project} placeholder="SLS project"
              onChange={(e) => setProject(e.target.value)} />
            <Input size="small" value={logstore} placeholder="logstore"
              onChange={(e) => setLogstore(e.target.value)} />
            <Input size="small" value={query} placeholder="查询语句，如 *"
              onChange={(e) => setQuery(e.target.value)} onPressEnter={run} />
            <Button size="small" type="primary" onClick={run}>查询</Button>
          </div>
        </div>
      )}
      <div className="obs-meta">
        {obs.project ? `${obs.project} / ${obs.logstore} · ${obs.count ?? rows.length} 条` : ""}
      </div>
      {rows.length === 0 ? (
        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无日志" />
      ) : (
        rows.map((row, index) => {
          const text = typeof row.raw === "string" ? row.raw : JSON.stringify(row.raw);
          return (
            <div key={index} className="log-row">
              <button className="copy-mini" title="复制" onClick={() => copy(text)}>
                <CopyOutlined />
              </button>
              <pre>{String(text).slice(0, 800)}</pre>
            </div>
          );
        })
      )}
    </div>
  );
}

function buildSparkline(values: number[]): string {
  const nums = values.filter((value) => Number.isFinite(value));
  if (nums.length < 2) return "";
  const min = Math.min(...nums);
  const max = Math.max(...nums);
  const span = max - min || 1;
  return nums
    .map((value, index) =>
      `${(index / (nums.length - 1)) * 100},${27 - ((value - min) / span) * 25}`)
    .join(" ");
}

function MetricsView({
  obs,
  promQuery,
  setPromQuery,
  run,
}: {
  obs: any;
  promQuery: string;
  setPromQuery: (v: string) => void;
  run: () => void;
}) {
  if (!obs) return <div className="pane-empty">暂无数据</div>;
  const points: any[] = obs.points ?? [];
  const result: any[] = obs.result ?? [];
  const series = result[0];
  const values: Array<[number, string]> = series?.values ?? [];
  const numericKey = points.length
    ? Object.keys(points[0]).find(
        (key) => typeof points[0][key] === "number" && key !== "timestamp",
      )
    : undefined;
  const spark = buildSparkline(values.map((value) => Number(value[1])));
  return (
    <div className="obs-body">
      <div className="obs-meta">
        <Tag>{obs.source ?? "metrics"}</Tag>
        {obs.metric ? <span>{obs.metric}</span> : null}
      </div>
      {obs.source === "prometheus" && (
        <div className="obs-inputs">
          <Input size="small" value={promQuery} placeholder="PromQL"
            onChange={(e) => setPromQuery(e.target.value)} onPressEnter={run} />
          <Button size="small" type="primary" onClick={run}>查询</Button>
        </div>
      )}
      {spark && (
        <svg className="spark" viewBox="0 0 100 28" preserveAspectRatio="none">
          <polyline points={spark} fill="none" stroke="#f5a524" strokeWidth="1.5" />
        </svg>
      )}
      <div className="metric-list">
        {points.slice(0, 20).map((point, index) => (
          <div key={index} className="metric-row">
            <span>{fmtTime(point.timestamp ?? point.Timestamp ?? "")}</span>
            <b>{numericKey ? String(point[numericKey]) : JSON.stringify(point).slice(0, 60)}</b>
          </div>
        ))}
        {values.slice(-20).reverse().map((value, index) => (
          <div key={`v${index}`} className="metric-row">
            <span>{fmtTime(value[0])}</span>
            <b>{value[1]}</b>
          </div>
        ))}
        {points.length === 0 && values.length === 0 && (
          <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无指标" />
        )}
      </div>
    </div>
  );
}

function TracesView({
  obs,
  service,
  setService,
  run,
  copy,
}: {
  obs: any;
  service: string;
  setService: (v: string) => void;
  run: () => void;
  copy: (text: string) => void;
}) {
  if (!obs) return <div className="pane-empty">暂无数据</div>;
  const traces: any[] = obs.traces ?? [];
  return (
    <div className="obs-body">
      <div className="obs-inputs">
        <Input size="small" value={service} placeholder="应用名（可选）"
          onChange={(e) => setService(e.target.value)} onPressEnter={run} />
        <Button size="small" type="primary" onClick={run}>查询</Button>
      </div>
      <div className="obs-meta">{obs.count != null ? `共 ${obs.count} 条` : ""}</div>
      {traces.length === 0 ? (
        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无链路" />
      ) : (
        traces.map((trace, index) => (
          <div key={index} className="trace-row">
            <div className="tr-main">
              <span className="tr-svc">{trace.ServiceName ?? "-"}</span>
              <span className="tr-op">{trace.OperationName ?? "-"}</span>
            </div>
            <div className="tr-meta">
              <span>{trace.Duration != null ? `${trace.Duration}ms` : "-"}</span>
              <button className="copy-mini" title="复制 traceId"
                onClick={() => copy(trace.TraceID ?? "")}>
                <CopyOutlined />
              </button>
            </div>
            <div className="tr-id">{trace.TraceID ?? ""}</div>
          </div>
        ))
      )}
    </div>
  );
}
