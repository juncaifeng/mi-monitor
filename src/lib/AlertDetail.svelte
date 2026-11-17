<script lang="ts">
  import { fmtTs, severityClass, sourceLabel } from "./types";
  import type { AlertItem } from "./types";

  let {
    alert,
    onclose,
    onanalyze,
    onissue,
  }: {
    alert: AlertItem;
    onclose: () => void;
    onanalyze: (alert: AlertItem) => void;
    onissue: (alert: AlertItem) => void;
  } = $props();

  let copied = $state(false);

  async function copyId() {
    try {
      await navigator.clipboard.writeText(alert.id);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      copied = false;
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
      <button class="primary" onclick={() => onanalyze(alert)}>深度分析（对话）</button>
      <button class="ghost" onclick={() => onissue(alert)}>生成 Issue</button>
    </div>
    <div class="actions secondary">
      <button class="ghost" onclick={copyId}>{copied ? "已复制" : "复制 ID"}</button>
    </div>

    <div class="hint">
      深度分析会打开对话页并自动带上这条告警，Agent 会追踪规则、历史、关联告警、指标、链路和日志。
    </div>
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
    padding: 8px 10px;
    font-weight: 600;
    font-size: 12px;
  }

  .actions.secondary {
    margin-top: 6px;
  }

  .ghost {
    border: 1px solid var(--line);
    border-radius: 7px;
    padding: 8px 10px;
    font-size: 11px;
    color: var(--ink-2);
  }

  .hint {
    margin-top: 10px;
    font-size: 10px;
    line-height: 1.6;
    color: var(--ink-3);
  }
</style>
