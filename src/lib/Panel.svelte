<script lang="ts">
  import type { Dashboard } from "./types";
  import AlertList from "./AlertList.svelte";
  import Settings from "./Settings.svelte";

  let {
    dashboard,
    view = $bindable(),
    oncollapse,
  }: {
    dashboard: Dashboard | null;
    view: "main" | "settings";
    oncollapse: () => void;
  } = $props();

  const totals = $derived(dashboard?.totals);
</script>

<div class="panel">
  <header>
    <div class="brand">
      <span class="logo">◮</span>
      mi-monitor
    </div>
    <div class="actions">
      {#if view === "settings"}
        <button class="icon-btn" onclick={() => (view = "main")} title="返回">←</button>
      {:else}
        <button class="icon-btn" onclick={() => (view = "settings")} title="设置">⚙</button>
        <button class="icon-btn" onclick={oncollapse} title="收起为悬浮条">▾</button>
      {/if}
    </div>
  </header>

  {#if view === "settings"}
    <Settings />
  {:else}
    <section class="kpis">
      <div class="tile">
        <div class="label"><i class="dot p1"></i>P1 活跃</div>
        <div class="value">{totals?.active_p1 ?? 0}</div>
      </div>
      <div class="tile">
        <div class="label"><i class="dot p2"></i>P2 活跃</div>
        <div class="value">{totals?.active_p2 ?? 0}</div>
      </div>
      <div class="tile">
        <div class="label"><i class="dot p3"></i>P3+ 活跃</div>
        <div class="value">{totals?.active_p3plus ?? 0}</div>
      </div>
      <div class="tile">
        <div class="label"><i class="dot sls"></i>SLS 触发</div>
        <div class="value">{totals?.sls_firing ?? 0}</div>
      </div>
    </section>

    <section class="sources">
      <div class="source">
        <span class="src-name">ARMS</span>
        <span class="src-meta">24h {dashboard?.arms.total_24h ?? 0} 条</span>
        <span class="src-meta">活跃 {(dashboard?.arms.active_p1 ?? 0) + (dashboard?.arms.active_p2 ?? 0) + (dashboard?.arms.active_p3plus ?? 0)}</span>
      </div>
      <div class="source">
        <span class="src-name">CMS</span>
        <span class="src-meta">24h {dashboard?.cms.total_24h ?? 0} 条</span>
        <span class="src-meta">活跃 {totals?.cms_active ?? 0}</span>
      </div>
      <div class="source">
        <span class="src-name">SLS</span>
        <span class="src-meta">24h {dashboard?.sls.total_24h ?? 0} 个</span>
        <span class="src-meta">规则报错 {totals?.sls_rule_errors ?? 0}</span>
      </div>
    </section>

    <AlertList alerts={dashboard?.alerts ?? []} />

    <footer>
      {#if dashboard?.error}
        <span class="foot-err" title={dashboard.error}>{dashboard.error}</span>
      {:else}
        <span class="foot-ok">轮询正常</span>
      {/if}
      <span class="foot-time">{dashboard?.last_poll ?? "--:--:--"}</span>
    </footer>
  {/if}
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    height: 100vh;
    overflow: hidden;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 10px 8px 12px;
    border-bottom: 1px solid var(--line);
    flex: none;
  }

  .brand {
    font-size: 13px;
    font-weight: 600;
    letter-spacing: 0.2px;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .logo {
    color: var(--warning);
    font-size: 14px;
  }

  .actions {
    display: flex;
    gap: 2px;
  }

  .icon-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--ink-3);
    font-size: 13px;
  }

  .icon-btn:hover {
    background: var(--surface-3);
    color: var(--ink);
  }

  .kpis {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 6px;
    padding: 10px 10px 6px;
    flex: none;
  }

  .tile {
    background: var(--surface-2);
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 7px 8px;
  }

  .label {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 10px;
    color: var(--ink-3);
    white-space: nowrap;
  }

  .value {
    font-size: 20px;
    font-weight: 650;
    line-height: 1.15;
    margin-top: 2px;
    color: var(--ink);
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    display: inline-block;
    flex: none;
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

  .sources {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 4px 12px 6px;
    flex: none;
  }

  .source {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
    color: var(--ink-3);
  }

  .src-name {
    width: 40px;
    color: var(--ink-2);
    font-weight: 600;
    font-size: 11px;
  }

  .src-meta {
    font-variant-numeric: tabular-nums;
  }

  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 12px;
    border-top: 1px solid var(--line);
    font-size: 10px;
    color: var(--ink-3);
    flex: none;
  }

  .foot-err {
    color: var(--serious);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .foot-ok {
    color: var(--good);
  }

  .foot-time {
    font-variant-numeric: tabular-nums;
    flex: none;
  }
</style>
