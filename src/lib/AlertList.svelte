<script lang="ts">
  import { fmtTs, severityClass, sourceLabel } from "./types";
  import type { AlertItem } from "./types";

  let {
    alerts,
    onselect,
  }: { alerts: AlertItem[]; onselect?: (alert: AlertItem) => void } = $props();

  function statusLabel(status: string): string {
    switch (status) {
      case "active":
        return "活跃";
      case "firing":
        return "触发中";
      case "resolved":
        return "已恢复";
      case "silenced":
        return "静默";
      case "error":
        return "执行报错";
      default:
        return status;
    }
  }
</script>

<div class="list-wrap">
  {#if alerts.length === 0}
    <div class="empty">暂无告警数据</div>
  {:else}
    <ul class="list">
      {#each alerts as alert (alert.id)}
        <li
          class="item"
          class:resolved={alert.status === "resolved"}
          role="button"
          tabindex="0"
          onclick={() => onselect?.(alert)}
          onkeydown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              onselect?.(alert);
            }
          }}
        >
          <span class="chip {severityClass(alert.severity)}">
            {alert.severity === "info" ? "INFO" : alert.severity}
          </span>
          <div class="body">
            <div class="title" title={alert.title}>{alert.title}</div>
            <div class="meta">
              <span>{sourceLabel(alert.source)}</span>
              <span>·</span>
              <span>{statusLabel(alert.status)}</span>
              {#if alert.instance}
                <span>·</span>
                <span class="inst" title={alert.instance}>{alert.instance}</span>
              {/if}
            </div>
          </div>
          <span class="time">{fmtTs(alert.ts)}</span>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .list-wrap {
    flex: 1;
    overflow-y: auto;
    min-height: 0;
    padding: 2px 6px 6px;
  }

  .empty {
    padding: 24px 0;
    text-align: center;
    color: var(--ink-3);
    font-size: 12px;
  }

  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .item {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    padding: 6px 6px;
    border-radius: 7px;
    cursor: pointer;
  }

  .item:focus-visible {
    outline: 1px solid var(--accent);
    outline-offset: -1px;
  }

  .item:hover {
    background: var(--surface-2);
  }

  .item.resolved {
    opacity: 0.55;
  }

  .chip {
    flex: none;
    margin-top: 1px;
    padding: 1px 5px;
    border-radius: 4px;
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.3px;
    border: 1px solid transparent;
  }

  .sev-p1 {
    color: #ffb3b3;
    background: rgba(208, 59, 59, 0.18);
    border-color: rgba(208, 59, 59, 0.45);
  }

  .sev-p2 {
    color: #ffc7ae;
    background: rgba(236, 131, 90, 0.16);
    border-color: rgba(236, 131, 90, 0.4);
  }

  .sev-p3 {
    color: #ffe08a;
    background: rgba(250, 178, 25, 0.14);
    border-color: rgba(250, 178, 25, 0.38);
  }

  .sev-p4 {
    color: #a8ccf5;
    background: rgba(57, 135, 229, 0.14);
    border-color: rgba(57, 135, 229, 0.35);
  }

  .sev-info {
    color: var(--ink-3);
    background: var(--surface-3);
    border-color: var(--line);
  }

  .body {
    flex: 1;
    min-width: 0;
  }

  .title {
    font-size: 12px;
    color: var(--ink);
    line-height: 1.35;
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .meta {
    display: flex;
    gap: 4px;
    margin-top: 2px;
    font-size: 10px;
    color: var(--ink-3);
    min-width: 0;
  }

  .inst {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .time {
    flex: none;
    font-size: 10px;
    color: var(--ink-3);
    font-variant-numeric: tabular-nums;
    margin-top: 2px;
  }
</style>
