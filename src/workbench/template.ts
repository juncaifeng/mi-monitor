import { REGIONS } from "../lib/types";

const regionOptions = REGIONS.map(
  (r) => `<option value="${r}">${r}</option>`,
).join("");

export function appTemplate(): string {
  return `
<div class="app">
  <aside class="sidebar">
    <div class="brand">
      <span class="brand-mark" aria-hidden="true">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3 2.9 5.9 6.6 1-4.8 4.6 1.1 6.5L12 18l-5.8 3 1.1-6.5-4.8-4.6 6.6-1L12 3Z"/></svg>
      </span>
      <span class="od-stack" style="--od-gap:0">
        <span class="brand-name">star-monitor</span>
        <span class="brand-sub">ALIYUN OBSERVABILITY</span>
      </span>
    </div>

    <nav class="nav" aria-label="主导航">
      <span class="nav-label">工作台</span>
      <button class="nav-item" type="button" data-nav="overview" aria-current="page">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7.5" height="8.5" rx="1.6"/><rect x="13.5" y="3" width="7.5" height="5.5" rx="1.6"/><rect x="3" y="14.5" width="7.5" height="6.5" rx="1.6"/><rect x="13.5" y="11.5" width="7.5" height="9.5" rx="1.6"/></svg>
        <span>运行大盘</span>
      </button>
      <button class="nav-item" type="button" data-nav="alerts">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M18 8.5a6 6 0 1 0-12 0c0 6-2.5 7.5-2.5 7.5h17S18 14.5 18 8.5Z"/><path d="M10 19.5a2.2 2.2 0 0 0 4 0"/></svg>
        <span>告警中心</span>
        <span class="nav-count num" id="nav-alert-count">0</span>
      </button>
      <button class="nav-item" type="button" data-nav="agent">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.5 13.8 9l5.7 1.8-5.7 1.8L12 18.5l-1.8-5.9L4.5 10.8 10.2 9 12 3.5Z"/><path d="M19 16.5v4M17 18.5h4"/></svg>
        <span>Agent 助手</span>
      </button>
      <button class="nav-item" type="button" data-nav="ops">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2 3 14h8l-1 8 10-12h-8l1-8Z"/></svg>
        <span>快捷运维</span>
      </button>
      <button class="nav-item" type="button" data-nav="tools">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="m8 8-4 4 4 4M16 8l4 4-4 4M13.5 5l-3 14"/></svg>
        <span>工具观测</span>
      </button>
      <span class="nav-label">配置</span>
      <button class="nav-item" type="button" data-nav="settings">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M12 2.8v2.4M12 18.8v2.4M2.8 12h2.4M18.8 12h2.4M5.5 5.5l1.7 1.7M16.8 16.8l1.7 1.7M5.5 18.5l1.7-1.7M16.8 7.2l1.7-1.7"/></svg>
        <span>设置与通知</span>
      </button>
    </nav>

    <div class="sidebar-foot">
      <div class="env-card">
        <span class="env-k" id="env-region"><i class="dot"></i>未配置 Region</span>
        <span class="env-v" id="env-status">正在加载监控数据…</span>
      </div>
    </div>
  </aside>

  <div class="main">
    <header class="topbar">
      <div class="crumb">
        <span>工作台</span><span class="sep">/</span><strong id="crumb-current">运行大盘</strong>
      </div>
      <div class="top-actions">
        <span class="live-tag" id="live-tag"><i class="dot"></i><span id="live-text">实时监控中</span></span>
        <div class="seg" role="group" aria-label="时间范围" id="range-seg">
          <button type="button" aria-pressed="false" data-range="1h">1 小时</button>
          <button type="button" aria-pressed="true" data-range="24h">24 小时</button>
          <button type="button" aria-pressed="false" data-range="7d">7 天</button>
        </div>
        <button class="icon-btn" type="button" data-action="open-float-panel" title="打开桌面悬浮面板" aria-label="打开桌面悬浮面板">
          <svg class="od-icon" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="5" rx="2"/><rect x="7" y="12" width="14" height="8" rx="2"/></svg>
        </button>
        <button class="icon-btn" type="button" id="refresh-btn" title="立即轮询刷新" aria-label="立即轮询刷新">
          <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M20 11a8 8 0 1 0-.6 4.5"/><path d="M20 4.5V11h-6"/></svg>
        </button>
      </div>
    </header>

    <div class="views">
      <!-- Overview -->
      <section class="view" id="view-overview" aria-label="运行大盘">
        <div class="view-scroll">
          <div class="kpi-grid" id="kpi-grid"></div>

          <div class="ov-grid">
            <section class="panel" aria-label="按资源类别统计">
              <div class="panel-head">
                <div>
                  <h2 class="panel-title">按资源类别</h2>
                  <div class="panel-sub" id="ov-cat-sub">当前活跃告警 · 点击类别进入筛选</div>
                </div>
                <span class="spacer"></span>
                <button class="link-btn" type="button" id="caliber-btn-ov">口径说明</button>
                <button class="link-btn" type="button" data-goto="alerts">全部告警
                  <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6l6 6-6 6"/></svg>
                </button>
              </div>
              <div class="panel-body">
                <div class="cat-list" id="cat-list"></div>
              </div>
            </section>

            <section class="panel" aria-label="告警趋势">
              <div class="panel-head">
                <div>
                  <h2 class="panel-title">告警趋势</h2>
                  <div class="panel-sub" id="trend-sub">真实轮询采样 · 按严重等级</div>
                </div>
                <span class="spacer"></span>
                <div class="chart-legend" id="trend-legend"></div>
              </div>
              <div class="panel-body">
                <div class="trend-wrap" id="trend-wrap">
                  <div id="trend-chart"></div>
                  <div class="trend-tip" id="trend-tip" hidden></div>
                </div>
              </div>
            </section>
          </div>

          <div class="ov-grid ov-bottom">
            <section class="panel" aria-label="当前最需关注的告警">
              <div class="panel-head">
                <div>
                  <h2 class="panel-title">Top 告警</h2>
                  <div class="panel-sub" id="ov-top-sub">当前触发中的告警 · 按严重等级排序</div>
                </div>
                <span class="spacer"></span>
                <button class="link-btn" type="button" data-goto="alerts">查看全部
                  <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6l6 6-6 6"/></svg>
                </button>
              </div>
              <div class="panel-body" style="padding-top:8px">
                <div class="alert-table" id="overview-top-alerts"></div>
              </div>
            </section>

            <section class="panel" aria-label="数据源与队列状态">
              <div class="panel-head">
                <div>
                  <h2 class="panel-title">数据源与队列</h2>
                  <div class="panel-sub" id="sources-sub">轮询状态与 MQ 积压 Top</div>
                </div>
              </div>
              <div class="panel-body">
                <div class="sources" id="sources-list"></div>
                <div class="mq-wb-block" id="mq-top-block"></div>
              </div>
            </section>
          </div>
        </div>
      </section>

      <!-- Alerts -->
      <section class="view" id="view-alerts" aria-label="告警中心" hidden>
        <div class="view-head">
          <div>
            <h1 class="view-title">告警中心</h1>
            <p class="view-sub" id="alerts-sub">正在加载…</p>
          </div>
          <span class="spacer"></span>
        </div>
        <div class="alerts-body">
          <aside class="filters" aria-label="筛选">
            <div class="f-group">
              <h3 class="f-title">资源类别</h3>
              <div id="filter-cats"></div>
            </div>
            <div class="f-group">
              <h3 class="f-title">严重等级</h3>
              <div class="sev-filter" id="filter-sev"></div>
            </div>
            <div class="f-group">
              <h3 class="f-title">数据源</h3>
              <div id="filter-sources"></div>
            </div>
            <button class="f-clear" type="button" id="filter-clear">
              <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4l16 16M20 4 4 20"/></svg>
              清除全部筛选
            </button>
          </aside>

          <div class="alerts-main">
            <div class="m-filter-bar" id="m-filter-bar"></div>
            <div class="alerts-toolbar">
              <button class="btn sheet-open-btn" type="button" id="open-filter-sheet-btn">筛选 <span class="count-badge" id="fs-count" hidden>0</span></button>
              <label class="search">
                <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
                <input type="search" id="alert-search" placeholder="搜索告警名称、实例、规则…" aria-label="搜索告警">
              </label>
              <select class="select" id="status-select" aria-label="状态">
                <option value="all">全部状态</option>
                <option value="firing">触发中</option>
                <option value="resolved">已恢复</option>
                <option value="silenced">已静默</option>
              </select>
              <select class="select" id="sort-select" aria-label="排序">
                <option value="severity">按等级排序</option>
                <option value="duration">按持续时长</option>
                <option value="recent">按最近触发</option>
              </select>
            </div>

            <section class="panel stat-card" aria-label="告警统计">
              <div>
                <h2 class="panel-title" style="margin-bottom:8px">类别统计</h2>
                <div class="stat-bars" id="stat-bars"></div>
              </div>
              <div class="stat-side">
                <div class="donut-wrap">
                  <div id="stat-donut"></div>
                  <div class="donut-center" id="donut-center"></div>
                </div>
                <div class="donut-legend" id="donut-legend"></div>
              </div>
            </section>

            <div class="af-bar" id="active-filters" hidden></div>
            <div class="result-count" id="result-count"></div>
            <div class="result-count" style="margin-top:-4px"><button class="link-btn" type="button" id="caliber-btn-al">查看统计口径说明</button></div>
            <div class="panel" id="alert-list-panel" style="padding:10px 4px 6px">
              <div class="row-head" aria-hidden="true">
                <span></span><span>告警名称 / 实例</span><span>资源类别</span><span>当前值 / 状态</span><span>持续</span><span>来源</span><span></span>
              </div>
              <div class="alert-table" id="alert-list"></div>
            </div>
            <div class="empty" id="alert-empty" hidden>
              <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5M8 11h6"/></svg>
              <strong id="alert-empty-title">没有符合条件的告警</strong>
              <p id="alert-empty-desc">试试放宽筛选条件，或清除关键词重新查看。</p>
              <button class="btn sm" type="button" id="empty-clear">清除全部筛选</button>
            </div>
          </div>
        </div>
      </section>

      <!-- Agent -->
      <section class="view" id="view-agent" aria-label="Agent 助手" hidden>
        <div class="agent-body">
          <aside class="sessions" aria-label="会话">
            <button class="btn new-btn" type="button" id="new-session">
              <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5v14M5 12h14"/></svg>
              新建对话
            </button>
            <span class="sess-label">最近会话</span>
            <div class="sess-list" id="sess-list"></div>
            <div class="sess-skills">
              <p>可用技能 <span class="hint-text">（点击选中随消息发送）</span></p>
              <div class="skill-chips" id="skill-chips"></div>
            </div>
          </aside>

          <div class="conv">
            <div class="conv-head">
              <span class="conv-title od-truncate" id="conv-title">新对话</span>
              <span class="model-chip" id="conv-model-chip"><i></i><span id="conv-model-text">连接模型中…</span></span>
              <span class="spacer"></span>
              <button class="icon-btn" type="button" id="conv-compact" title="手动压缩上下文" aria-label="手动压缩上下文" disabled>
                <svg class="od-icon" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3v4l-2-2M16 3v4l2-2M8 21v-4l-2 2M16 21v-4l2 2M3 12h18"/></svg>
              </button>
              <button class="icon-btn" type="button" id="conv-clear" title="删除当前会话" aria-label="删除当前会话">
                <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16M9 7V4.5h6V7M6.5 7l1 12.5h9l1-12.5"/></svg>
              </button>
            </div>
            <div class="m-sess-bar" id="m-sess-bar"></div>
            <div class="conv-scroll od-scroll" id="conv-scroll">
              <div class="conv-inner" id="conv-inner" aria-live="off"></div>
            </div>
            <div class="composer-wrap">
              <div class="composer-picker d-dialog" id="composer-picker" hidden></div>
              <div class="composer">
                <div class="composer-attachments" id="composer-attachments"></div>
                <textarea id="composer-input" rows="1" placeholder="描述你想排查的问题，输入 @ 引用告警，/ 调用技能…" aria-label="给 Agent 发送消息"></textarea>
                <div class="composer-bar">
                  <button class="tool-btn" type="button" id="btn-at" title="引用告警 (@)">
                    <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3.5"/><path d="M15.5 12v1.5a2.5 2.5 0 0 0 5 0V12a8.5 8.5 0 1 0-3.4 6.8"/></svg>
                    引用告警
                  </button>
                  <button class="tool-btn" type="button" id="btn-skills" title="调用技能 (/)">
                    <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M8.5 4.5 4 12l4.5 7.5M15.5 4.5 20 12l-4.5 7.5"/></svg>
                    技能
                  </button>
                  <span class="spacer"></span>
                  <span class="num" style="font-size:10.5px;color:var(--ink-3)" id="token-hint">--</span>
                  <button class="btn sm stop-btn" type="button" id="stop-gen-btn" hidden>停止生成</button>
                  <button class="send-btn" type="button" id="composer-send" aria-label="发送" title="发送 (Enter)">
                    <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5M6 11l6-6 6 6"/></svg>
                  </button>
                </div>
              </div>
              <div class="composer-hint">
                <span>Enter 发送 · Shift + Enter 换行</span>
                <span>Agent 默认只读工具，写操作由服务端策略控制</span>
              </div>
            </div>
          </div>

          <aside class="inspector" id="inspector" aria-label="上下文检查器"></aside>
        </div>
      </section>

      <!-- Settings -->
      <section class="view" id="view-settings" aria-label="设置与通知" hidden>
        <div class="view-head">
          <div>
            <h1 class="view-title">设置与通知</h1>
            <p class="view-sub">凭证仅保存在本机 %APPDATA% 设置文件中，建议使用只读 RAM 子账号；密钥输入框留空表示不修改</p>
          </div>
          <span class="spacer"></span>
          <button class="btn" type="button" id="cfg-qr-export-top">二维码分享</button>
          <button class="btn" type="button" id="cfg-export">导出加密配置</button>
          <button class="btn primary" type="button" id="cfg-save">保存全部设置</button>
        </div>
        <div class="view-scroll">
          <div class="settings-grid">
            <section class="panel" aria-label="扫码互传配置">
              <div class="panel-head"><h2 class="panel-title">扫码导入 / 互传配置</h2><span class="spacer"></span><span class="panel-sub">扫码后立即生效，无需再点保存</span></div>
              <div class="panel-body">
                <p class="hint-text" style="margin:0 0 10px">手机扫电脑二维码一键导入 AK/SK、Region 与大模型 API Key，无需手动输入密钥。支持「离线口令码」（无需同一 Wi-Fi）和「局域网极速码」（同一 Wi-Fi 免输口令全量导入）。</p>
                <div style="display:flex;gap:8px;flex-wrap:wrap">
                  <button class="btn primary" type="button" id="cfg-qr-import" style="flex:1 1 140px;min-height:40px">扫码导入配置</button>
                  <button class="btn" type="button" id="cfg-qr-export" style="flex:1 1 140px;min-height:40px">二维码分享配置</button>
                </div>
                <div style="margin-top:8px"><button class="link-btn" type="button" data-goto="ops" style="font-size:12.5px">前往快捷运维（K8s 服务扩容 / 容器磁盘清理） →</button></div>
                <div style="margin-top:4px"><button class="link-btn" type="button" data-goto="tools" style="font-size:12.5px">查看 Agent 工具与元数据观测 →</button></div>
              </div>
            </section>

            <section class="panel" aria-label="数据源与连接">
              <div class="panel-head"><h2 class="panel-title">数据源连接</h2><span class="spacer"></span><button class="link-btn" type="button" id="test-all-conn">全部测试连接</button></div>
              <div class="panel-body">
                <div class="form-row">
                  <div class="field-col"><label for="set-ak">AccessKey ID（留空不改）</label><input type="text" id="set-ak" value="" autocomplete="off" placeholder="加载中…"></div>
                  <div class="field-col"><label for="set-sk">AccessKey Secret（留空不改）</label><input type="password" id="set-sk" value="" autocomplete="new-password" placeholder="加载中…"></div>
                  <div class="field-col narrow"><label for="set-region">Region</label><select id="set-region">${regionOptions}</select></div>
                </div>
                <div class="setting-row"><div class="od-field od-fill"><span>ARMS 应用监控</span><small class="hint-text">ListAlertEvents 事件与活跃告警</small></div><button class="switch" type="button" role="switch" data-esw="arms" aria-checked="true" aria-label="启用 ARMS"></button></div>
                <div class="setting-row"><div class="od-field od-fill"><span>CMS 云监控</span><small class="hint-text">DescribeAlertLogList 报警历史</small></div><button class="switch" type="button" role="switch" data-esw="cms" aria-checked="true" aria-label="启用 CMS"></button></div>
                <div class="setting-row"><div class="od-field od-fill"><span>SLS 告警中心</span><small class="hint-text">firing 告警与规则执行报错（每轮扫描有少量查询费用）</small></div><button class="switch" type="button" role="switch" data-esw="sls" aria-checked="true" aria-label="启用 SLS"></button></div>
                <div class="setting-row"><div class="od-field od-fill"><span>Prometheus · MQ 积压</span><small class="hint-text">ARMS Prometheus 查询 RabbitMQ 队列积压</small></div><button class="switch" type="button" role="switch" data-esw="prom" aria-checked="true" aria-label="启用 Prometheus"></button></div>
                <div class="conn-list" id="conn-list"></div>
                <div id="conn-test-result" class="hint-text" style="margin-top:10px" role="status"></div>
                <div style="margin-top:12px"><button class="btn sm" type="button" id="test-toast-btn">发送测试通知</button><span class="hint-text" style="margin-left:10px">调用系统通知插件发送 Windows Toast</span></div>
              </div>
            </section>

            <section class="panel" aria-label="Agent 服务">
              <div class="panel-head"><h2 class="panel-title">Agent 助手运行方式</h2><span class="spacer"></span><span class="conn-pill" id="agent-conn-pill"><i></i>检测中</span></div>
              <div class="panel-body">
                <div class="setting-row" style="margin-bottom:10px">
                  <div class="od-field od-fill"><span>Agent 运行模式</span><small class="hint-text">本机内置 Rust：进程内直接运行，无需外部服务（手机端默认）；外部服务：连接电脑上的 Python agent-service</small></div>
                  <div class="seg" role="group" aria-label="Agent 运行模式">
                    <button type="button" data-amode="local">本机内置 Rust</button>
                    <button type="button" data-amode="external">外部服务</button>
                  </div>
                </div>
                <div id="local-agent-box" hidden>
                  <div class="form-row">
                    <div class="field-col wide"><label for="llm-base-url">模型接口 Base URL（OpenAI 兼容）</label><input type="text" id="llm-base-url" value="https://opencode.ai/inference/go/openai/v1"></div>
                    <div class="field-col narrow"><label for="llm-model">模型 ID</label><input type="text" id="llm-model" value="deepseek-v4.1-flash"></div>
                  </div>
                  <div class="form-row" style="margin-top:8px">
                    <div class="field-col wide"><label for="llm-api-key">LLM API Key（留空不改；随加密导出一起备份）</label><input type="password" id="llm-api-key" value="" autocomplete="new-password"></div>
                    <div class="field-col narrow"><label for="llm-context-window">上下文窗口 tokens</label><input type="number" id="llm-context-window" value="131072" min="8192" step="1024"></div>
                  </div>
                  <div style="display:flex;flex-wrap:wrap;align-items:center;gap:8px;margin-top:10px">
                    <button class="btn sm primary" type="button" id="test-local-agent-btn">保存并检测内置 Agent</button>
                    <button class="btn sm" type="button" id="open-classic-chat-local">打开经典对话窗口</button>
                    <span class="hint-text">阿里云 AK/SK 与模型 Key 均只保存在本机，Agent 工具直接发起只读查询。</span>
                  </div>
                </div>
                <div id="external-agent-box">
                <div class="form-row">
                  <div class="field-col wide"><label for="agent-addr">Agent 服务地址</label><input type="text" id="agent-addr" value="http://127.0.0.1:8787"></div>
                  <div class="field-col narrow"><label for="agent-tok">服务 Token（留空不改）</label><input type="password" id="agent-tok" value="" autocomplete="new-password"></div>
                </div>
                <div style="display:flex;flex-wrap:wrap;align-items:center;gap:8px;margin-top:10px">
                  <button class="btn sm primary" type="button" id="test-agent-btn">测试并保存连接</button>
                  <button class="btn sm" type="button" id="open-classic-chat">打开经典对话窗口</button>
                  <span class="hint-text" id="agent-status-text"></span>
                </div>
                <div class="agent-off-box" id="agent-off-box" hidden role="alert">
                  <strong>Agent 服务未启动或不可达</strong>
                  <p>桌面 App 不会自动拉起 Python 服务。请在电脑上双击 <code>agent-service/start.bat</code>（默认监听 8787 端口），或确认此处填写的局域网地址与 Token 正确。</p>
                  <button class="btn sm" type="button" id="retry-agent-btn">重新检测</button>
                </div>
                </div>
              </div>
            </section>

            <section class="panel" aria-label="轮询与自启动">
              <div class="panel-head"><h2 class="panel-title">轮询与窗口</h2></div>
              <div class="panel-body">
                <div class="form-row" style="margin-top:2px">
                  <div class="field-col narrow"><label for="poll-sec">轮询间隔（秒，15–3600）</label><input type="number" id="poll-sec" inputmode="numeric" value="60" min="15" max="3600" step="5"></div>
                  <div class="field-col narrow"><label for="chat-hotkey">对话窗全局快捷键</label><input type="text" id="chat-hotkey" value="Ctrl+Alt+M" placeholder="Ctrl+Alt+M"></div>
                </div>
                <div class="setting-row" style="margin-top:8px"><div class="od-field od-fill"><span>开机自动启动</span><small class="hint-text">保存后立即调用系统自启动开关</small></div><button class="switch" type="button" role="switch" id="cfg-autostart" aria-checked="false" aria-label="开机自动启动"></button></div>
                <div style="margin-top:14px">
                  <h3 class="f-title">当前通知阈值规则（只读）</h3>
                  <div id="threshold-list" class="hint-text"></div>
                </div>
              </div>
            </section>

            <section class="panel" aria-label="配置迁移">
              <div class="panel-head"><h2 class="panel-title">配置迁移与备份</h2></div>
              <div class="panel-body">
                <p class="hint-text" style="margin:0 0 10px">使用 Argon2id + XChaCha20-Poly1305 加密导出 AK/SK、Region、Prometheus/MQ 与通知设置到下载目录的 <code>mi-monitor-config.mienc</code>，口令至少 12 位且不会写入文件。</p>
                <div style="display:flex;gap:8px;flex-wrap:wrap"><button class="btn" type="button" id="cfg-export-2">导出加密配置</button><button class="btn" type="button" id="cfg-import">导入配置文件…</button></div>
                <input type="file" id="cfg-file-input" accept=".mienc" hidden>
              </div>
            </section>

            <section class="panel" id="surface-panel" style="grid-column:1 / -1" aria-label="悬浮窗联动">
              <div class="panel-head">
                <div>
                  <h2 class="panel-title">桌面悬浮窗实时预览</h2>
                  <div class="panel-sub">与桌面悬浮条共享同一份实时数据（320×44 固定尺寸）</div>
                </div>
              </div>
              <div class="panel-body" style="display:flex;flex-wrap:wrap;align-items:center;gap:20px">
                <div style="background:#191d24;border:1px solid var(--line);border-radius:10px;padding:14px;flex:1 1 360px;display:flex;justify-content:center">
                  <div class="sf-mini-bar" id="wb-mini-bar" style="position:static;transform:none"></div>
                </div>
                <div style="display:flex;gap:8px;flex-wrap:wrap">
                  <button class="btn primary" type="button" data-action="open-float-panel">打开悬浮窗面板</button>
                  <button class="btn" type="button" id="open-classic-chat-2">经典 AI 对话</button>
                </div>
              </div>
            </section>

            <section class="panel" id="muted-panel" style="grid-column:1 / -1" aria-label="静音中的告警">
              <div class="panel-head"><h2 class="panel-title">工作台静音中的告警</h2><span class="spacer"></span><span class="panel-sub" id="muted-count">0 条</span></div>
              <div class="panel-body">
                <p class="hint-text" style="margin:0 0 8px">静音中的告警会在工作台列表内沉底并置灰（仅作用于工作台展示，不关闭系统级阈值通知）。</p>
                <div id="muted-list"></div>
              </div>
            </section>
          </div>
        </div>
      </section>

      <section class="view" id="view-ops" aria-label="快捷运维" hidden></section>

      <section class="view" id="view-tools" aria-label="工具观测" hidden></section>
    </div>

    <nav class="d-m-nav" id="d-m-nav" aria-label="移动端导航">
      <button type="button" data-mview="overview" aria-current="page">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7.5" height="8.5" rx="1.6"/><rect x="13.5" y="3" width="7.5" height="5.5" rx="1.6"/><rect x="3" y="14.5" width="7.5" height="6.5" rx="1.6"/><rect x="13.5" y="11.5" width="7.5" height="9.5" rx="1.6"/></svg>
        <span>大盘</span>
      </button>
      <button type="button" data-mview="alerts">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M18 8.5a6 6 0 1 0-12 0c0 6-2.5 7.5-2.5 7.5h17S18 14.5 18 8.5Z"/><path d="M10 19.5a2.2 2.2 0 0 0 4 0"/></svg>
        <span>告警</span>
      </button>
      <button type="button" data-mview="agent">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.5 13.8 9l5.7 1.8-5.7 1.8L12 18.5l-1.8-5.9L4.5 10.8 10.2 9 12 3.5Z"/><path d="M19 16.5v4M17 18.5h4"/></svg>
        <span>助手</span>
      </button>
      <button type="button" data-mview="ops">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2 3 14h8l-1 8 10-12h-8l1-8Z"/></svg>
        <span>运维</span>
      </button>
      <button type="button" data-mview="tools">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="m8 8-4 4 4 4M16 8l4 4-4 4M13.5 5l-3 14"/></svg>
        <span>工具</span>
      </button>
      <button type="button" data-mview="settings">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M12 2.8v2.4M12 18.8v2.4M2.8 12h2.4M18.8 12h2.4M5.5 5.5l1.7 1.7M16.8 16.8l1.7 1.7M5.5 18.5l1.7-1.7M16.8 7.2l1.7-1.7"/></svg>
        <span>设置</span>
      </button>
    </nav>
  </div>
</div>

<dialog class="drawer" id="drawer" aria-labelledby="drawer-title">
  <div class="drawer-head">
    <div class="drawer-kicker">
      <span id="drawer-sev"></span>
      <span class="id od-truncate" id="drawer-id" style="max-width:130px"></span>
      <span class="drawer-pager">
        <button class="icon-btn" type="button" id="drawer-prev" title="上一条" aria-label="上一条告警"><svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M15 6l-6 6 6 6"/></svg></button>
        <span class="num" id="drawer-pos"></span>
        <button class="icon-btn" type="button" id="drawer-next" title="下一条" aria-label="下一条告警"><svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6l6 6-6 6"/></svg></button>
      </span>
      <button class="icon-btn close-btn" type="button" id="drawer-close" aria-label="关闭详情">
        <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5l14 14M19 5 5 19"/></svg>
      </button>
    </div>
    <h2 class="drawer-title" id="drawer-title"></h2>
    <div class="drawer-sub" id="drawer-sub"></div>
  </div>
  <div class="drawer-body" id="drawer-body"></div>
  <div class="drawer-foot">
    <button class="btn" type="button" id="drawer-mute">静音 1h</button>
    <button class="btn primary" type="button" id="drawer-analyze">
      <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.5 13.8 9l5.7 1.8-5.7 1.8L12 18.5l-1.8-5.9L4.5 10.8 10.2 9 12 3.5Z"/></svg>
      <span class="btn-label">交给 Agent 分析</span>
    </button>
    <button class="btn" type="button" id="drawer-copy" aria-label="复制告警 ID">
      <svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5v-2a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/></svg>
      <span class="btn-label">复制 ID</span>
    </button>
  </div>
</dialog>

<dialog class="d-dialog" id="caliber-dialog" aria-labelledby="caliber-title">
  <div class="d-dialog-head"><h3 id="caliber-title">告警统计口径说明</h3><button class="icon-btn" type="button" data-close-dialog="caliber-dialog" aria-label="关闭"><svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M5 5l14 14M19 5 5 19"/></svg></button></div>
  <div class="d-dialog-body prose">
    <p><strong>P1 / P2 / P3+（KPI 卡片）</strong> 是各数据源<strong>去重后的当前实时活跃告警数</strong>，来自 Rust 后台每轮轮询结果：<code>P3+</code> = P3 + P4。顶部切换 1 小时 / 24 小时 / 7 天不会改变实时活跃 KPI。</p>
    <p><strong>按资源类别与 Top 告警</strong> 展示当前触发中的告警（基于监控窗口内拉取并去重后的列表，上限 80 条），按名称与指标关键词本地归类为 CPU、内存、磁盘、网络、消息队列、数据库、应用异常七类。顶部时间范围（1h/24h/7d）作用于告警趋势图的采样窗口。</p>
    <p><strong>规则报错（ERR）</strong> 是 SLS 最近 15 分钟内 <code>alert.status = error</code> 的规则，表示规则执行失败，不属于业务告警，因此单独统计、不并入 P1。</p>
    <p><strong>24h 事件数</strong>（数据源卡片中的数字）是窗口内原始事件/评估日志行数，一条持续告警会产生多条事件，因此远大于去重后的活跃告警数。</p>
    <p><strong>告警趋势</strong> 使用工作台在本地持久化的真实轮询采样（每次轮询后记录 P1/P2/P3+/MQ 数值，保留 7 天），刚启用时采样点较少，随运行时间逐渐丰富，不填充虚构历史数据。</p>
    <p><strong>MQ 积压</strong> 来自 ARMS Prometheus 指标查询，是队列待消费消息数，单独统计、不进入告警条数。</p>
  </div>
  <div class="d-dialog-foot"><button class="btn primary" type="button" data-close-dialog="caliber-dialog">知道了</button></div>
</dialog>

<dialog class="d-dialog sheet-dialog" id="filter-sheet" aria-labelledby="fs-title">
  <div class="d-dialog-head"><h3 id="fs-title">筛选与排序</h3><button class="icon-btn" type="button" data-close-dialog="filter-sheet" aria-label="关闭筛选"><svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M5 5l14 14M19 5 5 19"/></svg></button></div>
  <div class="d-dialog-body" id="filter-sheet-body"></div>
  <div class="d-dialog-foot"><button class="btn" type="button" id="fs-reset-btn">重置筛选</button><button class="btn primary" type="button" id="fs-done-btn">完成</button></div>
</dialog>

<dialog class="d-dialog" id="crypto-dialog" aria-labelledby="crypto-title">
  <div class="d-dialog-head"><h3 id="crypto-title">配置加密</h3><button class="icon-btn" type="button" data-close-dialog="crypto-dialog" aria-label="关闭"><svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M5 5l14 14M19 5 5 19"/></svg></button></div>
  <div class="d-dialog-body">
    <p class="hint-text" id="crypto-desc" style="margin:0 0 10px">请输入加密口令（至少 12 位）。</p>
    <input type="password" id="crypto-pass" autocomplete="off" placeholder="请输入口令（≥12 位）" style="width:100%;min-height:36px">
    <div id="crypto-err" class="hint-text" style="color:var(--p1);margin-top:8px" role="alert"></div>
  </div>
  <div class="d-dialog-foot">
    <button class="btn" type="button" data-close-dialog="crypto-dialog">取消</button>
    <button class="btn primary" type="button" id="crypto-ok">确认</button>
  </div>
</dialog>

<dialog class="d-dialog rb-dialog" id="runbook-dialog" aria-label="Runbook 操作"></dialog>
<dialog class="d-dialog" id="obs-meta-dialog" aria-label="接口元数据详情"></dialog>

<div class="toast" id="toast" role="status" hidden></div>
`;
}
