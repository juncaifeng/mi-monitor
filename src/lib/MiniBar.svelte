<script lang="ts">
  import type { Dashboard } from "./types";

  let {
    dashboard,
    onexpand,
  }: { dashboard: Dashboard | null; onexpand: () => void } = $props();

  const p1 = $derived(dashboard?.totals.active_p1 ?? 0);
  const p2 = $derived(dashboard?.totals.active_p2 ?? 0);
  const p3 = $derived(dashboard?.totals.active_p3plus ?? 0);
  const sls = $derived(dashboard?.totals.sls_firing ?? 0);
  const mq = $derived(dashboard?.mq.backlog ?? 0);
  const hasError = $derived(!!dashboard?.error);
</script>

<div class="bar">
  <div class="drag" data-tauri-drag-region>
    <span class="pill" title="P1 活跃告警">
      <i class="dot p1"></i>P1 <b>{p1}</b>
    </span>
    <span class="pill" title="P2 活跃告警">
      <i class="dot p2"></i>P2 <b>{p2}</b>
    </span>
    <span class="pill" title="P3/P4 活跃告警">
      <i class="dot p3"></i>P3+ <b>{p3}</b>
    </span>
    {#if sls > 0}
      <span class="pill" title="SLS 触发中告警">
        <i class="dot sls"></i>SLS <b>{sls}</b>
      </span>
    {/if}
    <span class="pill" title="MQ 积压消息数">
      <i class="dot mq"></i>MQ <b>{Math.round(mq)}</b>
    </span>
  </div>
  <div class="tail">
    {#if hasError}
      <span class="err" title={dashboard?.error ?? ""}>!</span>
    {:else}
      <span class="time">{(dashboard?.last_poll ?? "--:--").slice(0, 5)}</span>
    {/if}
    <button class="expand" onclick={onexpand} title="展开面板">▴</button>
  </div>
</div>

<style>
  .bar {
    display: flex;
    align-items: center;
    height: 44px;
    padding: 0 6px 0 10px;
    gap: 4px;
  }

  .drag {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 100%;
    min-width: 0;
    overflow: hidden;
  }

  .pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    color: var(--ink-2);
    white-space: nowrap;
  }

  .pill b {
    color: var(--ink);
    font-weight: 600;
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    display: inline-block;
  }

  .dot.p1 {
    background: var(--critical);
  }

  .dot.p2 {
    background: var(--serious);
  }

  .dot.p3 {
    background: var(--warning);
  }

  .dot.sls {
    background: var(--info);
  }

  .dot.mq {
    background: var(--good);
  }

  .divider {
    width: 1px;
    height: 14px;
    background: var(--line);
  }

  .tail {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }

  .time {
    font-size: 11px;
    color: var(--ink-3);
    font-variant-numeric: tabular-nums;
  }

  .err {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--critical);
    color: #fff;
    font-size: 11px;
    font-weight: 700;
  }

  .expand {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--ink-3);
    font-size: 12px;
  }

  .expand:hover {
    background: var(--surface-3);
    color: var(--ink);
  }
</style>
