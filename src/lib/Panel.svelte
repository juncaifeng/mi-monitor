<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";
  import { invoke } from "@tauri-apps/api/core";
  import { fmtQty, type Dashboard } from "./types";

  let version = $state("");
  getVersion()
    .then((v) => (version = v))
    .catch(() => {});
  import AlertList from "./AlertList.svelte";
  import AlertDetail from "./AlertDetail.svelte";
  import ChatIsland from "./ChatIsland.svelte";
  import Settings from "./Settings.svelte";
  import type { AlertItem } from "./types";

  let {
    dashboard,
    view = $bindable(),
    oncollapse,
    showCollapse = true,
  }: {
    dashboard: Dashboard | null;
    view: "main" | "settings" | "chat";
    oncollapse: () => void;
    showCollapse?: boolean;
  } = $props();

  const isAndroid = /Android/i.test(navigator.userAgent);
  const totals = $derived(dashboard?.totals);
  let selected = $state<AlertItem | null>(null);
  let chatAlert = $state<AlertItem | null>(null);
  let chatSkill = $state<string | null>(null);
  let chatPrompt = $state<string | null>(null);
</script>

<div class="panel">
  {#if view === "chat"}
    <ChatIsland
      mode="panel"
      initialAlert={chatAlert}
      initialSkill={chatSkill}
      initialPrompt={chatPrompt}
      onclose={() => {
        view = "main";
        chatAlert = null;
        chatSkill = null;
        chatPrompt = null;
      }}
      onopenstandalone={() => invoke("open_chat")}
    />
  {:else}
  <header>
    <div class="brand">
      <span class="logo">▲</span>
      mi-monitor
    </div>
    <div class="actions">
      {#if !isAndroid}
        <button class="icon-btn" onclick={() => invoke("open_workbench")} title="打开完整工作台" aria-label="打开完整工作台">
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7.5" height="8.5" rx="1.5"/><rect x="13.5" y="3" width="7.5" height="5.5" rx="1.5"/><rect x="3" y="14.5" width="7.5" height="6.5" rx="1.5"/><rect x="13.5" y="11.5" width="7.5" height="9.5" rx="1.5"/></svg>
        </button>
      {/if}
      {#if view === "settings"}
        <button class="icon-btn" onclick={() => (view = "main")} title="返回">←</button>
      {:else}
        <button class="icon-btn" onclick={() => { chatAlert = null; chatSkill = null; chatPrompt = null; view = "chat"; }} title="对话">💬</button>
        <button class="icon-btn" onclick={() => (view = "settings")} title="设置">⚙</button>
        {#if showCollapse}
          <button class="icon-btn" onclick={oncollapse} title="收起为悬浮条">▾</button>
        {/if}
      {/if}
    </div>
  </header>

  {#if view === "settings"}
    <Settings />
  {:else}
    <section class="kpis">
      <div class="tile">
        <div class="label" title="P1 活跃"><i class="dot p1"></i>P1</div>
        <div class="value">{totals?.active_p1 ?? 0}</div>
      </div>
      <div class="tile">
        <div class="label" title="P2 活跃"><i class="dot p2"></i>P2</div>
        <div class="value">{totals?.active_p2 ?? 0}</div>
      </div>
      <div class="tile">
        <div class="label" title="P3/P4 活跃"><i class="dot p3"></i>P3+</div>
        <div class="value">{totals?.active_p3plus ?? 0}</div>
      </div>
      <div class="tile">
        <div class="label" title="SLS 触发中告警"><i class="dot sls"></i>SLS</div>
        <div class="value">{totals?.sls_firing ?? 0}</div>
      </div>
      <div class="tile">
        <div class="label" title="MQ 积压消息数"><i class="dot mq"></i>MQ</div>
        <div class="value">{fmtQty(dashboard?.mq.backlog)}</div>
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

    <section class="mq">
      <div class="mq-title">
        <span>MQ 积压 Top</span>
        <b>{fmtQty(dashboard?.mq.backlog)}</b>
      </div>
      {#each (dashboard?.mq.queues ?? []).slice(0, 6) as q (q.queue + '@' + q.vhost)}
        <div class="mq-row">
          <span class="mq-q" title={q.queue}>{q.queue}</span>
          <span class="mq-v" title={q.vhost}>{q.vhost}</span>
          <b>{fmtQty(q.value)}</b>
        </div>
      {:else}
        <div class="mq-empty">暂无积压队列</div>
      {/each}
    </section>

    <AlertList
      alerts={dashboard?.alerts ?? []}
      onselect={(alert) => (selected = alert)}
    />

    <footer>
      {#if dashboard?.error}
        <button class="foot-err" title="点击进入设置" onclick={() => (view = "settings")}>
          {dashboard.error}
        </button>
      {:else}
        <span class="foot-ok">轮询正常</span>
      {/if}
      <span class="foot-right">
        {#if version}<span class="foot-ver">v{version}</span>{/if}
        <span class="foot-time">{dashboard?.last_poll ?? "--:--:--"}</span>
      </span>
    </footer>
  {/if}
  {#if selected}
    <AlertDetail
      alert={selected}
      onclose={() => (selected = null)}
      onanalyze={(alert) => {
        selected = null;
        chatAlert = alert;
        chatSkill = null;
        chatPrompt = null;
        view = "chat";
      }}
      onissue={(alert) => {
        selected = null;
        chatAlert = alert;
        chatSkill = "alert-issue";
        chatPrompt =
          "请为这条告警生成 issue 总结文档（标题、影响、时间线、证据、根因、建议、验收标准）。";
        view = "chat";
      }}
    />
  {/if}
  {/if}
</div>

<style>
  .panel {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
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
    width: 30px;
    height: 30px;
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
    grid-template-columns: repeat(5, 1fr);
    gap: 4px;
    padding: 8px 8px 6px;
    flex: none;
  }

  .tile {
    background: var(--surface-2);
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 6px;
    min-width: 0;
  }

  .label {
    display: flex;
    align-items: center;
    gap: 3px;
    font-size: 9px;
    color: var(--ink-3);
    white-space: nowrap;
  }

  .value {
    font-size: 17px;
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

  .dot.mq {
    background: var(--good);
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

  .mq {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 4px 12px 6px;
    flex: none;
  }

  .mq-title {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    color: var(--ink-3);
    margin-bottom: 2px;
  }

  .mq-title b {
    color: var(--good);
    font-size: 13px;
  }

  .mq-row {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 10px;
    color: var(--ink-3);
  }

  .mq-q {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ink-2);
  }

  .mq-v {
    flex: none;
    max-width: 72px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mq-row b {
    flex: none;
    color: var(--ink);
    font-variant-numeric: tabular-nums;
  }

  .mq-empty {
    font-size: 10px;
    color: var(--ink-3);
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
    text-align: left;
    background: none;
    border: none;
    padding: 0;
    font-size: 10px;
    cursor: pointer;
  }

  .foot-ok {
    color: var(--good);
  }

  .foot-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }

  .foot-ver {
    color: var(--ink-3);
    opacity: 0.7;
  }

  .foot-time {
    font-variant-numeric: tabular-nums;
    flex: none;
  }
</style>
