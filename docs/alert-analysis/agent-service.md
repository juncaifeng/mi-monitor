# Agent 服务（深度分析）

把告警调查做成服务：界面点击告警 → 深度分析 → Agent 追踪 → 流式返回分析文档。

## 架构

```
Svelte 面板（桌面/安卓）
  │ POST /api/analyze → job_id
  │ GET  /api/jobs/{id}/events (SSE)
  ▼
Agent 服务（FastAPI + Pydantic AI）
  ├── 多供应商（OpenAI 兼容 / Anthropic）
  ├── 工具：mi-alert（搜索/详情/历史/关联/指标/链路/日志/memory）
  ├── 技能：.claude/skills 的 4 个 playbook 作为 system prompt
  └── 产出：markdown 报告 + 自动写入 memory/incidents
```

## 对话与会话管理

- **面板内对话页**：面板右上角 💬 进入；告警详情点「深度分析（对话）」自动带上告警
- **独立对话窗口（三栏）**：左会话管理 / 中对话 / 右「告警筛选+引用」与「可观测（日志/指标/链路）」
- **告警引用**：在右侧告警列表筛选并点击选择，不再使用 @ 方式；选中的告警会写入对话上下文
- **可观测**：右侧下半区按所选告警查询 SLS 日志、指标、ARMS 调用链，支持复制日志/traceId
- **快速复制**：每条消息有复制按钮；对话页顶部「复制整个对话」
- **会话管理**：新建 / 切换 / 重命名 / 删除；会话与消息持久化到 `agent-service/data/sessions.db`
- **@ 引用告警**：输入 `@` 或点「@ 告警」→ 搜索并附加告警（最多 20 条，自动去重）
- **关联告警可见**：发送时会把告警级别/名称/状态/时间/实例/ID 写入用户消息，对话历史中可见且可回溯
- **一键生成 Issue**：告警详情点「生成 Issue」→ 自动带上告警并选择 `alert-issue` 技能
- **/ 选择技能**：输入 `/` 或点「/ 技能」→ 选择 `alert-triage` / `alert-investigation` /
  `root-cause-analysis` / `alert-issue` / `alert-postmortem`
- **流式与思考**：SSE 推送 `text` / `thinking` / `tool_call` / `tool_result` / `report`；
  推理模型（如 Kimi K3、GLM-5.3）的思考过程显示在可折叠的「思考过程」中

## 启动

Agent 服务是独立进程，App 不会自动启动：

```bash
# Windows：双击 agent-service/start.bat
# 或
cd agent-service && python -m uvicorn app.main:app --host 0.0.0.0 --port 8787
```

未启动时，对话页会提示“无法连接 Agent 服务”。

## 上下文压缩

会话变长时自动压缩历史，避免超出模型上下文：

- **上下文窗口**：来自 `providers.yaml` 中当前模型的 `context_window`（如 GLM-5.3 131k、
  GPT-4.1 1M）；优先级：设置里的 `context_window_override` > 模型 `context_window` >
  供应商 `default_context_window` > 旧配置 `context_token_limit` > 32000
- **触发条件**：`历史 + 系统提示` 估算 token ≥ `模型上下文窗口 × compact_ratio`
  （默认 0.7），且至少保留 `keep_recent`（默认 6）条最近消息
- **压缩方式**：调用 `.claude/skills/conversation-compaction/SKILL.md` 作为总结提示词，
  保留告警 ID、结论、证据、未决问题；旧消息标记为 compacted，只保留摘要 + 最近消息
- **手动触发**：对话页顶部「压缩」按钮 → `POST /api/sessions/{id}/compact`
- **流式反馈**：SSE 推送 `compaction`（start/done/error）与 `context`（tokens/limit）事件
- **配置**：`context_token_limit` / `compact_ratio` / `keep_recent`（`/api/settings` 或 config.json）

## 常用技能收藏

- 技能选择器（`/ 技能`）每项有 ☆/★ 收藏按钮
- 收藏结果保存在浏览器 localStorage，显示在输入框上方的「常用」区域，点击即添加到本次消息
- 收藏是本地偏好，不写入服务端

## 快速呼出对话窗口

- **全局快捷键**：默认 `Ctrl+Alt+M`（可在设置 → AI 深度分析中修改，留空禁用）
- **托盘菜单**：「打开对话」
- **面板**：💬 进入面板内对话页；对话页的「在新窗口打开」进入独立窗口

## 多供应商

供应商 schema 在 `agent-service/providers.yaml`（可直接编辑，重启生效）。
`GET /api/providers` 返回 schema：

| id | 类型 | 默认 base_url |
|---|---|---|
| deepseek | OpenAI 兼容 | https://api.deepseek.com/v1 |
| qwen | OpenAI 兼容 | https://dashscope.aliyuncs.com/compatible-mode/v1 |
| openai | OpenAI 兼容 | https://api.openai.com/v1 |
| kimi | OpenAI 兼容 | https://api.moonshot.cn/v1 |
| zhipu | OpenAI 兼容 | https://open.bigmodel.cn/api/paas/v4 |
| doubao | OpenAI 兼容 | https://ark.cn-beijing.volces.com/api/v3 |
| openrouter | OpenAI 兼容 | https://openrouter.ai/api/v1 |
| ollama | OpenAI 兼容 | http://127.0.0.1:11434/v1 |
| anthropic | Anthropic | https://api.anthropic.com |
| opencode_go | OpenAI 兼容 | https://opencode.ai/inference/go/openai/v1 |
| custom | OpenAI 兼容 | 自定义 |

模型名可自由填写（`models` 只是建议列表）。配置保存在服务端 `config.json`（不入库），
也可以通过 `PUT /api/settings` 修改。

**OpenCode Go**：Go 订阅要求每个请求带稳定的 `x-opencode-session` 头，服务端会按会话 ID
自动注入；同时发送 `User-Agent: mi-monitor-agent/0.1`。模型如 `kimi-k3`、`glm-5.3`、
`qwen3.8-max`、`deepseek-v4-pro`、`minimax-m3`、`gpt-6-luna`、`claude-haiku-5.5`。

## API

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/health` | 健康检查（UI 的“连接/刷新”按钮） |
| GET | `/api/providers` | 供应商 schema |
| GET/PUT | `/api/settings` | provider/model/base_url/api_key/temperature/max_steps |
| POST | `/api/analyze` | `{alert_id, focus?}` → `{job_id}`（一次性深度分析） |
| GET | `/api/skills` | 技能列表（id/name/description） |
| GET | `/api/alerts/search?q=` | @ 告警选择器的搜索（24h，去重） |
| GET/POST | `/api/sessions` | 会话列表 / 新建 |
| GET/PATCH/DELETE | `/api/sessions/{id}` | 会话详情 / 重命名 / 删除 |
| POST | `/api/chat` | `{session_id?, message, alert_ids[], skills[]}` → `{job_id, session_id}` |
| POST | `/api/sessions/{id}/compact` | 手动压缩上下文（返回摘要与 tokens） |
| GET | `/api/jobs/{id}` | 状态/报告/落库路径 |
| GET | `/api/jobs/{id}/events` | SSE：status / thinking / tool_call / tool_result / text / report / saved / warn / error / end |

鉴权：服务端设置 `service_token` 后，所有 `/api/*` 需要 `Authorization: Bearer <token>`。

## UI 流程

1. 面板告警列表点击一条告警 → 详情抽屉（归一化字段 + 原始 ID）
2. 点「深度分析」→ POST /api/analyze
3. 抽屉实时显示工具调用进度与模型文本
4. 完成后渲染 markdown 报告，并显示落库路径（`memory/incidents/...`）

设置页「AI 深度分析」可配置：服务地址、Token、供应商、模型、Base URL、API Key。

## 手机端

- 服务部署在局域网/公网，手机设置里填 `http://<IP>:8787` + Token
- 安卓已允许明文 HTTP（网络配置），公网建议 HTTPS 反向代理
- 手机与桌面共用同一个服务与同一份 memory

## 本地验证（不消耗真实模型）

```bash
MI_AGENT_TEST_MODEL=text PYTHONPATH="agent-service;tools/mi-alert" \
  python -m uvicorn app.main:app --host 127.0.0.1 --port 8787
```

`MI_AGENT_TEST_MODEL=text` 会返回固定报告，用于验证 SSE/落库链路。
