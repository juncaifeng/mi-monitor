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

## 多供应商

`GET /api/providers` 返回内置 schema：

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
| custom | OpenAI 兼容 | 自定义 |

模型名可自由填写（`models` 只是建议列表）。配置保存在服务端 `config.json`（不入库），
也可以通过 `PUT /api/settings` 修改。

## API

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/health` | 健康检查（UI 的“连接/刷新”按钮） |
| GET | `/api/providers` | 供应商 schema |
| GET/PUT | `/api/settings` | provider/model/base_url/api_key/temperature/max_steps |
| POST | `/api/analyze` | `{alert_id, focus?}` → `{job_id}` |
| GET | `/api/jobs/{id}` | 状态/报告/落库路径 |
| GET | `/api/jobs/{id}/events` | SSE：status / tool_call / tool_result / text / report / saved / warn / error / end |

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
