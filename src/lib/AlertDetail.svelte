<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { marked } from "marked";
  import DOMPurify from "dompurify";
  import { fmtTs, severityClass, sourceLabel } from "./types";
  import type { AlertItem, AppConfig } from "./types";

  let { alert, onclose }: { alert: AlertItem; onclose: () => void } = $props();

  let config = $state<AppConfig | null>(null);
  let running = $state(false);
  let log = $state<string[]>([]);
  let live = $state("");
  let report = $state("");
  let savedFile = $state("");
  let error = $state("");

  const reportHtml = $derived(
    report ? DOMPurify.sanitize(marked.parse(report) as string) : "",
  );

  onMount(() => {
    invoke<AppConfig>("get_config")
      .then((c) => (config = c))
      .catch(() => {});
  });

  function serviceBase(): string {
    return (config?.agent_url || "").replace(/\/+$/, "");
  }

  function authHeaders(): Record<string, string> {
    const headers: Record<string, string> = { "Content-Type": "application/json" };
    if (config?.agent_token) headers.Authorization = `Bearer ${config.agent_token}`;
    return headers;
  }

  function handle(event: any) {
    switch (event.type) {
      case "status":
        log = [...log, `[${event.status}] ${event.provider ?? ""} ${event.model ?? ""}`.trim()];
        break;
      case "tool_call":
        log = [...log, `→ ${event.name} ${event.args && Object.keys(event.args).length ? JSON.stringify(event.args) : ""}`];
        break;
      case "tool_result":
        log = [...log, `✓ ${event.name}`];
        break;
      case "text":
        live += event.delta ?? "";
        break;
      case "report":
        report = event.markdown ?? "";
        live = "";
        break;
      case "saved":
        savedFile = event.file ?? "";
        break;
      case "warn":
        log = [...log, `! ${event.message}`];
        break;
      case "error":
        error = event.message ?? "分析失败";
        break;
    }
  }

  async function analyze() {
    if (!config?.agent_url) {
      error = "请先在设置中配置 Agent 服务地址";
      return;
    }
    running = true;
    log = [];
    live = "";
    report = "";
    savedFile = "";
    error = "";
    try {
      const res = await fetch(`${serviceBase()}/api/analyze`, {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({ alert_id: alert.id }),
      });
      if (!res.ok) throw new Error(`服务返回 ${res.status}：${(await res.text()).slice(0, 200)}`);
      const { job_id } = await res.json();

      const stream = await fetch(`${serviceBase()}/api/jobs/${job_id}/events`, {
        headers: authHeaders(),
      });
      if (!stream.ok) throw new Error(`事件流 ${stream.status}`);
      if (!stream.body) throw new Error("当前环境不支持流式读取");

      const reader = stream.body.getReader();
      const decoder = new TextDecoder();
      let buffer = "";
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        const chunks = buffer.split("\n\n");
        buffer = chunks.pop() || "";
        for (const chunk of chunks) {
          const line = chunk.split("\n").find((l) => l.startsWith("data: "));
          if (!line) continue;
          let event: any;
          try {
            event = JSON.parse(line.slice(6));
          } catch {
            continue;
          }
          handle(event);
          if (event.type === "end") {
            running = false;
            return;
          }
        }
      }
      running = false;
    } catch (e) {
      error = String(e);
      running = false;
    }
  }

  async function copyId() {
    try {
      await navigator.clipboard.writeText(alert.id);
      log = [...log, "已复制告警 ID"];
    } catch {
      error = "复制失败";
    }
  }
</script>

<div class="drawer">
  <div class="sheet">
    <header>
      <span class="chip {severityClass(alert.severity)}">
        {alert.severity === "info" ? "INFO" : alert.severity}
      </span>
      <div class="head">
        <div class="t" title={alert.title}>{alert.title}</div>
        <div class="m">{sourceLabel(alert.source)} · {alert.status} · {fmtTs(alert.ts)}</div>
      </div>
      <button class="x" onclick={onclose} title="关闭">✕</button>
    </header>

    <div class="meta">
      {#if alert.instance}
        <div><span>实例</span><b>{alert.instance}</b></div>
      {/if}
      {#if alert.detail}
        <div><span>详情</span><b>{alert.detail}</b></div>
      {/if}
      <div><span>ID</span><code>{alert.id}</code></div>
    </div>

    <div class="actions">
      <button class="primary" onclick={analyze} disabled={running}>
        {running ? "分析中…" : "深度分析"}
      </button>
      <button class="ghost" onclick={copyId}>复制 ID</button>
    </div>

    {#if error}
      <div class="error">{error}</div>
    {/if}

    {#if log.length || live}
      <div class="progress">
        {#each log as line}<div>{line}</div>{/each}
        {#if live}<div class="live">{live}</div>{/if}
      </div>
    {/if}

    {#if report}
      <article class="report">{@html reportHtml}</article>
      {#if savedFile}<div class="saved">已保存：{savedFile}</div>{/if}
    {/if}
  </div>
</div>

<style>
  .drawer {
    position: absolute;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
    display: flex;
    flex-direction: column;
    z-index: 20;
  }

  .sheet {
    margin-top: 26px;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--surface);
    border-top: 1px solid var(--line);
    border-radius: 12px 12px 0 0;
    padding: 12px;
  }

  header {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }

  .head {
    flex: 1;
    min-width: 0;
  }

  .t {
    font-size: 13px;
    font-weight: 600;
    line-height: 1.35;
  }

  .m {
    margin-top: 2px;
    font-size: 10px;
    color: var(--ink-3);
  }

  .x {
    flex: none;
    width: 28px;
    height: 28px;
    border-radius: 6px;
    color: var(--ink-3);
  }

  .x:hover {
    background: var(--surface-3);
    color: var(--ink);
  }

  .chip {
    flex: none;
    margin-top: 1px;
    padding: 1px 5px;
    border-radius: 4px;
    font-size: 9px;
    font-weight: 700;
    border: 1px solid transparent;
  }

  .sev-p1 { color: #ffb3b3; background: rgba(208, 59, 59, 0.18); border-color: rgba(208, 59, 59, 0.45); }
  .sev-p2 { color: #ffc7ae; background: rgba(236, 131, 90, 0.16); border-color: rgba(236, 131, 90, 0.4); }
  .sev-p3 { color: #ffe08a; background: rgba(250, 178, 25, 0.14); border-color: rgba(250, 178, 25, 0.38); }
  .sev-p4 { color: #a8ccf5; background: rgba(57, 135, 229, 0.14); border-color: rgba(57, 135, 229, 0.35); }
  .sev-info { color: var(--ink-3); background: var(--surface-3); border-color: var(--line); }

  .meta {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 10px;
    color: var(--ink-3);
  }

  .meta div {
    display: flex;
    gap: 6px;
  }

  .meta span {
    flex: none;
    width: 32px;
  }

  .meta b {
    font-weight: 400;
    color: var(--ink-2);
    word-break: break-all;
  }

  code {
    font-size: 9px;
    color: var(--ink-3);
    word-break: break-all;
  }

  .actions {
    display: flex;
    gap: 6px;
    margin-top: 12px;
  }

  .primary {
    flex: 1;
    background: var(--accent);
    color: #0b0b0a;
    border-radius: 7px;
    padding: 7px 10px;
    font-weight: 600;
    font-size: 12px;
  }

  .primary:disabled {
    opacity: 0.6;
  }

  .ghost {
    border: 1px solid var(--line);
    border-radius: 7px;
    padding: 7px 10px;
    font-size: 11px;
    color: var(--ink-2);
  }

  .error {
    margin-top: 10px;
    padding: 7px 8px;
    border-radius: 6px;
    background: rgba(208, 59, 59, 0.14);
    color: #ffb3b3;
    font-size: 10px;
    word-break: break-word;
  }

  .progress {
    margin-top: 10px;
    padding: 8px;
    border-radius: 7px;
    background: var(--surface-2);
    border: 1px solid var(--line);
    font-size: 10px;
    color: var(--ink-3);
    max-height: 160px;
    overflow-y: auto;
    line-height: 1.6;
    word-break: break-all;
  }

  .live {
    margin-top: 6px;
    color: var(--ink-2);
    white-space: pre-wrap;
  }

  .report {
    margin-top: 12px;
    font-size: 11px;
    line-height: 1.65;
    color: var(--ink-2);
  }

  .report :global(h1) { font-size: 14px; margin: 10px 0 6px; color: var(--ink); }
  .report :global(h2) { font-size: 12px; margin: 12px 0 4px; color: var(--ink); }
  .report :global(h3) { font-size: 11px; margin: 8px 0 3px; color: var(--ink); }
  .report :global(ul) { margin: 4px 0; padding-left: 16px; }
  .report :global(li) { margin: 2px 0; }
  .report :global(code) { background: var(--surface-3); padding: 1px 3px; border-radius: 3px; }
  .report :global(pre) { background: var(--surface-2); padding: 8px; border-radius: 6px; overflow-x: auto; }
  .report :global(table) { border-collapse: collapse; width: 100%; margin: 6px 0; }
  .report :global(th), .report :global(td) { border: 1px solid var(--line); padding: 3px 5px; text-align: left; }

  .saved {
    margin-top: 8px;
    font-size: 9px;
    color: var(--good);
    word-break: break-all;
  }
</style>
