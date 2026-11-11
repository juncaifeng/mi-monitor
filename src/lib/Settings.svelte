<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { METRIC_LABELS, REGIONS } from "./types";
  import type { AppConfig, ThresholdRule } from "./types";

  let config = $state<AppConfig | null>(null);
  let message = $state("");
  let busy = $state(false);

  const isAndroid = /Android/i.test(navigator.userAgent);
  let passphrase = $state("");
  let importBytes = $state<number[] | null>(null);
  let selectedFileName = $state("");
  let fileInput = $state<HTMLInputElement>();

  let newMetric = $state("active_p1");
  let newValue = $state(1);
  let newCooldown = $state(30);

  onMount(async () => {
    try {
      config = await invoke<AppConfig>("get_config");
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
