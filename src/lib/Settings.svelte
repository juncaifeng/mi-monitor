<script lang="ts">
  import { onMount } from "svelte";
  import { openQrExportModal, openQrImportModal } from "./qr-transfer";
  import { invoke } from "@tauri-apps/api/core";
  import { METRIC_LABELS, REGIONS } from "./types";
  import type {
    AgentProvider,
    AgentSettings,
    AppConfig,
    ThresholdRule,
  } from "./types";

  let config = $state<AppConfig | null>(null);
  let message = $state("");
  let busy = $state(false);

  const isAndroid = /Android/i.test(navigator.userAgent);
  let passphrase = $state("");
  let importBytes = $state<number[] | null>(null);
  let selectedFileName = $state("");
  let fileInput = $state<HTMLInputElement>();

  let agentProviders = $state<AgentProvider[]>([]);
  let agentCfg = $state<AgentSettings | null>(null);
  let agentKey = $state("");
  let agentMsg = $state("");
  let agentBusy = $state(false);

  let newMetric = $state("active_p1");
  let newValue = $state(1);
  let newCooldown = $state(30);

  onMount(async () => {
    try {
      config = await invoke<AppConfig>("get_config");
      if (config?.agent_url) loadAgent();
    } catch (e) {
      message = `读取配置失败：${e}`;
    }
  });

  async function save() {
    if (!config) return;
    busy = true;
    message = "";
    try {
      await invoke("save_config", { config });
      message = "配置已保存，下一轮轮询生效";
    } catch (e) {
      message = `保存失败：${e}`;
    } finally {
      busy = false;
    }
  }

  async function testConnection() {
    busy = true;
    message = "测试中…";
    try {
      message = await invoke<string>("test_connection");
    } catch (e) {
      message = `测试失败：${e}`;
    } finally {
      busy = false;
    }
  }

  async function testNotification() {
    try {
      await invoke("test_notification");
      message = "测试通知已发送";
    } catch (e) {
      message = `通知失败：${e}`;
    }
  }

  function agentBase(): string {
    return (config?.agent_url || "").replace(/\/+$/, "");
  }

  function agentHeaders(): Record<string, string> {
    const headers: Record<string, string> = { "Content-Type": "application/json" };
    if (config?.agent_token) headers.Authorization = `Bearer ${config.agent_token}`;
    return headers;
  }

  async function loadAgent() {
    if (!config?.agent_url) {
      agentMsg = "请先填写 Agent 服务地址";
      return;
    }
    agentBusy = true;
    agentMsg = "";
    try {
      const [providersRes, settingsRes] = await Promise.all([
        fetch(`${agentBase()}/api/providers`, { headers: agentHeaders() }),
        fetch(`${agentBase()}/api/settings`, { headers: agentHeaders() }),
      ]);
      if (!providersRes.ok) throw new Error(`providers ${providersRes.status}`);
      if (!settingsRes.ok) throw new Error(`settings ${settingsRes.status}`);
      const providers = await providersRes.json();
      agentProviders = providers.providers ?? [];
      agentCfg = await settingsRes.json();
      agentKey = "";
      agentMsg = "已连接 Agent 服务";
    } catch (e) {
      agentMsg = `连接失败：${e}`;
    } finally {
      agentBusy = false;
    }
  }

  async function saveAgent() {
    if (!agentCfg) return;
    agentBusy = true;
    agentMsg = "";
    try {
      const body: Record<string, unknown> = {
        provider: agentCfg.provider,
        model: agentCfg.model,
        base_url: agentCfg.base_url,
        temperature: agentCfg.temperature,
        max_steps: agentCfg.max_steps,
        context_window_override: agentCfg.context_window_override,
      };
      if (agentKey) body.api_key = agentKey;
      const res = await fetch(`${agentBase()}/api/settings`, {
        method: "PUT",
        headers: agentHeaders(),
        body: JSON.stringify(body),
      });
      if (!res.ok) throw new Error(`${res.status} ${(await res.text()).slice(0, 160)}`);
      agentCfg = await res.json();
      agentKey = "";
      agentMsg = "供应商配置已保存";
    } catch (e) {
      agentMsg = `保存失败：${e}`;
    } finally {
      agentBusy = false;
    }
  }

  const selectedProvider = $derived(
    agentProviders.find((p) => p.id === agentCfg?.provider),
  );
  const selectedModel = $derived(
    selectedProvider?.models.find((m) => m.id === agentCfg?.model),
  );

  function fmtWindow(tokens: number | undefined): string {
    if (!tokens || tokens <= 0) return "未标注";
    return `${Math.round(tokens / 1024)}k`;
  }

  function onProviderChange() {
    if (!agentCfg) return;
    const provider = agentProviders.find((p) => p.id === agentCfg!.provider);
    if (provider) {
      agentCfg.base_url = provider.base_url;
      const ids = provider.models.map((m) => m.id);
      if (ids.length && !ids.includes(agentCfg.model)) {
        agentCfg.model = ids[0];
      }
    }
  }

  async function exportConfig() {
    if (!passphrase) {
      message = "请先输入加密口令";
      return;
    }
    busy = true;
    message = "";
    try {
      const path = await invoke<string>("export_config_encrypted", { passphrase });
      message = `已导出到：${path}`;
      passphrase = "";
    } catch (e) {
      message = `导出失败：${e}`;
    } finally {
      busy = false;
    }
  }

  async function onFileSelected(event: Event) {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    if (file.size > 1_048_576) {
      message = "文件过大（上限 1 MB）";
      input.value = "";
      return;
    }
    selectedFileName = file.name;
    const buffer = new Uint8Array(await file.arrayBuffer());
    importBytes = Array.from(buffer);
    message = "";
  }

  async function importConfig() {
    if (!importBytes) {
      message = "请先选择加密文件";
      return;
    }
    if (!passphrase) {
      message = "请输入口令";
      return;
    }
    busy = true;
    message = "";
    try {
      await invoke("import_config_encrypted", { bytes: importBytes, passphrase });
      config = await invoke<AppConfig>("get_config");
      message = "配置已导入，下一轮轮询生效";
      passphrase = "";
      importBytes = null;
      selectedFileName = "";
      if (fileInput) fileInput.value = "";
    } catch (e) {
      message = `导入失败：${e}`;
    } finally {
      busy = false;
    }
  }

  async function onQrImported(msg: string) {
    try {
      config = await invoke<AppConfig>("get_config");
      passphrase = "";
      importBytes = null;
      selectedFileName = "";
      if (fileInput) fileInput.value = "";
      message = msg;
    } catch (e) {
      message = `配置已导入，但重新读取失败：${e}`;
    }
  }

  function removeRule(index: number) {
    config?.thresholds.splice(index, 1);
  }

  function addRule() {
    if (!config) return;
    const rule: ThresholdRule = {
      id: `rule-${Date.now()}`,
      name: METRIC_LABELS[newMetric] ?? newMetric,
      metric: newMetric,
      op: "gte",
      value: Number(newValue) || 1,
      window_min: newMetric === "new_p2plus_window" ? 30 : 0,
      cooldown_min: Number(newCooldown) || 30,
      enabled: true,
      notify: true,
    };
    config.thresholds.push(rule);
  }
</script>

<div class="settings">
  {#if !config}
    <div class="loading">读取配置中…</div>
  {:else}
    <div class="scroll">
      <section>
        <h3>凭证</h3>
        <div class="field">
          <label for="ak">AccessKey ID</label>
          <input id="ak" bind:value={config.ak} placeholder="LTAI..." autocomplete="off" />
        </div>
        <div class="field">
          <label for="sk">AccessKey Secret</label>
          <input
            id="sk"
            type="password"
            bind:value={config.sk}
            placeholder="secret"
            autocomplete="off"
          />
        </div>
        <div class="field">
          <label for="region">Region</label>
          <select id="region" bind:value={config.region}>
            {#each REGIONS as region}
              <option value={region}>{region}</option>
            {/each}
          </select>
        </div>
        <div class="row">
          <div class="field">
            <label for="interval">轮询间隔（秒）</label>
            <input id="interval" type="number" min="15" max="3600" bind:value={config.interval_secs} />
          </div>
          <div class="field">
            <label for="window">查询窗口（小时）</label>
            <input id="window" type="number" min="1" max="168" bind:value={config.window_hours} />
          </div>
        </div>
      </section>

      <section>
        <h3>数据源</h3>
        <label class="check"><input type="checkbox" bind:checked={config.enable_arms} /> ARMS 应用监控告警</label>
        <label class="check"><input type="checkbox" bind:checked={config.enable_cms} /> CMS 云监控报警</label>
        <label class="check"><input type="checkbox" bind:checked={config.enable_sls} /> SLS 告警中心</label>
        <label class="check"><input type="checkbox" bind:checked={config.autostart} /> 开机自启动</label>
      </section>

      <section>
        <h3>MQ 积压（ARMS Prometheus）</h3>
        <label class="check"><input type="checkbox" bind:checked={config.enable_prom} /> 启用 MQ 积压监控</label>
        <div class="field">
          <label for="prom-region">Prometheus Region</label>
          <select id="prom-region" bind:value={config.prom_region}>
            {#each REGIONS as region}
              <option value={region}>{region}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="prom-instance">实例 ID（URL 中 prometheus 后第一段）</label>
          <input id="prom-instance" bind:value={config.prom_instance_id} placeholder="9947fc4d..." />
        </div>
        <div class="field">
          <label for="prom-uid">主账号 ID（URL 中第二段）</label>
          <input id="prom-uid" bind:value={config.prom_uid} placeholder="1692851808312668" />
        </div>
        <div class="field">
          <label for="prom-product">产品（URL 中第三段）</label>
          <input id="prom-product" bind:value={config.prom_product} placeholder="cloud-product-amqp" />
        </div>
        <div class="field">
          <label for="prom-query">总量 PromQL</label>
          <input id="prom-query" bind:value={config.prom_query} />
        </div>
        <div class="field">
          <label for="prom-top">Top 队列 PromQL（可留空）</label>
          <input id="prom-top" bind:value={config.prom_top_query} />
        </div>
      </section>

      <section>
        <h3>AI 深度分析（Agent 服务）</h3>
        <div class="hint">
          桌面端默认 http://127.0.0.1:8787；手机填局域网/公网地址。模型与 API Key 保存在 Agent 服务端。
        </div>
        <div class="field">
          <label for="agent-url">Agent 服务地址</label>
          <input id="agent-url" bind:value={config.agent_url} placeholder="http://127.0.0.1:8787" />
        </div>
        <div class="field">
          <label for="agent-token">服务 Token（可留空）</label>
          <input id="agent-token" type="password" bind:value={config.agent_token} autocomplete="new-password" />
        </div>
        <div class="field">
          <label for="chat-hotkey">呼出对话窗口快捷键</label>
          <input id="chat-hotkey" bind:value={config.chat_hotkey} placeholder="Ctrl+Alt+M" />
        </div>
        <div class="hint">
          桌面端全局快捷键（应用在后台也生效），留空则禁用；修改后点「保存地址与 Token」生效。
        </div>
        <div class="row">
          <button class="ghost" onclick={loadAgent} disabled={busy || agentBusy}>连接 / 刷新</button>
          <button class="ghost" onclick={save} disabled={busy}>保存地址与 Token</button>
        </div>
        {#if agentCfg}
          <div class="field">
            <label for="agent-provider">供应商</label>
            <select id="agent-provider" bind:value={agentCfg.provider} onchange={onProviderChange}>
              {#each agentProviders as provider}
                <option value={provider.id}>{provider.name}</option>
              {/each}
            </select>
          </div>
          <div class="field">
            <label for="agent-model">模型</label>
            <input
              id="agent-model"
              bind:value={agentCfg.model}
              list="agent-model-list"
              placeholder="deepseek-chat"
            />
            <datalist id="agent-model-list">
              {#each selectedProvider?.models ?? [] as model}
                <option value={model.id}>
                  {model.context_window ? fmtWindow(model.context_window) : ""}
                </option>
              {/each}
            </datalist>
          </div>
          <div class="hint">
            模型上下文：{fmtWindow(selectedModel?.context_window)}（未标注时用供应商默认
            {fmtWindow(selectedProvider?.default_context_window)}，当前生效
            {fmtWindow(agentCfg.context_window)}）
          </div>
          <div class="field">
            <label for="agent-ctx-override">上下文窗口覆盖（0 = 按模型）</label>
            <input
              id="agent-ctx-override"
              type="number"
              min="0"
              bind:value={agentCfg.context_window_override}
            />
          </div>
          <div class="field">
            <label for="agent-base">Base URL（留空用供应商默认）</label>
            <input id="agent-base" bind:value={agentCfg.base_url} />
          </div>
          <div class="field">
            <label for="agent-key">
              API Key {agentCfg.api_key_set ? "（已设置，留空不修改）" : ""}
            </label>
            <input id="agent-key" type="password" bind:value={agentKey} autocomplete="new-password" />
          </div>
          <div class="row">
            <button class="primary" onclick={saveAgent} disabled={agentBusy}>保存到服务</button>
            <button class="ghost" onclick={loadAgent} disabled={agentBusy}>重新读取</button>
          </div>
          {#if agentProviders.find((p) => p.id === agentCfg.provider)?.models_hint}
            <div class="hint">
              {agentProviders.find((p) => p.id === agentCfg.provider)?.models_hint}
            </div>
          {/if}
        {/if}
        {#if agentMsg}
          <div class="hint">{agentMsg}</div>
        {/if}
      </section>

      <section>
        <h3>扫码互传配置</h3>
        <div class="hint">
          手机扫电脑二维码一键导入 AK/SK 与大模型 Key。支持「离线口令码」（无需同一 Wi-Fi）和「局域网极速码」（同一 Wi-Fi 免输口令全量导入）。
        </div>
        <div class="row">
          <button class="primary" onclick={() => openQrImportModal({ onImported: onQrImported })} disabled={busy}>
            {isAndroid ? "扫码导入配置（相机）" : "扫码导入配置"}
          </button>
          {#if !isAndroid}
            <button class="ghost" onclick={() => openQrExportModal()} disabled={busy}>二维码分享配置</button>
          {/if}
        </div>
      </section>

      <section>
        <h3>配置迁移（加密）</h3>
        <div class="hint">
          使用 Argon2id + XChaCha20-Poly1305 加密，口令至少 12 位。请通过安全渠道单独传递口令。
        </div>
        <div class="field">
          <label for="mig-pass">加密口令</label>
          <input
            id="mig-pass"
            type="password"
            bind:value={passphrase}
            placeholder="至少 12 位"
            autocomplete="new-password"
          />
        </div>
        {#if !isAndroid}
          <div class="row">
            <button class="ghost" onclick={exportConfig} disabled={busy}>导出加密配置</button>
          </div>
        {/if}
        <input
          class="file"
          type="file"
          accept=".mienc,application/octet-stream,*/*"
          bind:this={fileInput}
          onchange={onFileSelected}
        />
        <div class="row">
          <button class="ghost" onclick={() => fileInput?.click()} disabled={busy}>选择加密文件</button>
          <button class="primary" onclick={importConfig} disabled={busy || !importBytes}>导入配置</button>
        </div>
        {#if selectedFileName}
          <div class="hint">已选择：{selectedFileName}</div>
        {/if}
      </section>

      <section>
        <h3>阈值提醒</h3>
        {#each config.thresholds as rule, index (rule.id)}
          <div class="rule">
            <input type="checkbox" bind:checked={rule.enabled} title="启用" />
            <div class="rule-main">
              <div class="rule-name">{rule.name}</div>
              <div class="rule-metric">
                {METRIC_LABELS[rule.metric] ?? rule.metric} ≥ {rule.value}
                · 冷却 {rule.cooldown_min} 分
              </div>
            </div>
            <input class="num" type="number" min="0" bind:value={rule.value} title="阈值" />
            <input class="num" type="number" min="0" bind:value={rule.cooldown_min} title="冷却分钟" />
            <button class="del" onclick={() => removeRule(index)} title="删除规则">✕</button>
          </div>
        {/each}
        <div class="add-rule">
          <select bind:value={newMetric}>
            {#each Object.entries(METRIC_LABELS) as [key, label]}
              <option value={key}>{label}</option>
            {/each}
          </select>
          <input class="num" type="number" min="0" bind:value={newValue} title="阈值" />
          <input class="num" type="number" min="0" bind:value={newCooldown} title="冷却分钟" />
          <button class="ghost" onclick={addRule}>添加</button>
        </div>
      </section>
    </div>

    <div class="footer">
      <div class="actions">
        <button class="primary" onclick={save} disabled={busy}>保存</button>
        <button class="ghost" onclick={testConnection} disabled={busy}>测试连接</button>
        <button class="ghost" onclick={testNotification} disabled={busy}>测试通知</button>
      </div>
      {#if message}
        <div class="message">{message}</div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .settings {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }

  .loading {
    padding: 30px;
    text-align: center;
    color: var(--ink-3);
  }

  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 8px 12px 10px;
  }

  section {
    padding: 8px 0;
    border-bottom: 1px solid var(--line);
  }

  section:last-child {
    border-bottom: none;
  }

  h3 {
    margin: 0 0 8px;
    font-size: 11px;
    font-weight: 600;
    color: var(--ink-3);
    letter-spacing: 0.5px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin-bottom: 8px;
    flex: 1;
  }

  .field label {
    font-size: 10px;
    color: var(--ink-3);
  }

  .field input,
  .field select {
    width: 100%;
  }

  .hint {
    font-size: 10px;
    color: var(--ink-3);
    line-height: 1.5;
    margin: 2px 0 6px;
  }

  .file {
    display: none;
  }

  .row {
    display: flex;
    gap: 8px;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--ink-2);
    padding: 3px 0;
    cursor: pointer;
  }

  .rule {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 0;
    border-bottom: 1px dashed var(--line);
  }

  .rule:last-of-type {
    border-bottom: none;
  }

  .rule-main {
    flex: 1;
    min-width: 0;
  }

  .rule-name {
    font-size: 12px;
    color: var(--ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .rule-metric {
    font-size: 9px;
    color: var(--ink-3);
    margin-top: 1px;
  }

  .num {
    width: 52px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .del {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    color: var(--ink-3);
    font-size: 10px;
    flex: none;
  }

  .del:hover {
    background: rgba(208, 59, 59, 0.2);
    color: #ffb3b3;
  }

  .add-rule {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
  }

  .add-rule select {
    flex: 1;
    min-width: 0;
  }

  .footer {
    flex: none;
    border-top: 1px solid var(--line);
    padding: 8px 12px;
  }

  .actions {
    display: flex;
    gap: 6px;
  }

  .primary {
    background: var(--info);
    color: #fff;
    border-radius: 6px;
    padding: 6px 14px;
    font-size: 12px;
    font-weight: 600;
  }

  .primary:hover {
    filter: brightness(1.1);
  }

  .primary:disabled,
  .ghost:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .ghost {
    background: var(--surface-3);
    border: 1px solid var(--line);
    color: var(--ink-2);
    border-radius: 6px;
    padding: 6px 10px;
    font-size: 12px;
  }

  .ghost:hover {
    color: var(--ink);
  }

  .message {
    margin-top: 7px;
    font-size: 10px;
    color: var(--ink-2);
    line-height: 1.45;
    word-break: break-all;
  }
</style>
