# mi-monitor Agent 服务

把「告警深度分析」做成 HTTP/SSE 服务，桌面端和手机端共用。

## 启动

**Windows（推荐）**：双击 `agent-service/start.bat`（会自动安装依赖并启动）。

**手动**：

```bash
cd agent-service
pip install -r requirements.txt
cp config.example.json config.json   # 填 provider/model/api_key
uvicorn app.main:app --host 0.0.0.0 --port 8787
```

> Agent 是独立进程，App 不会自动启动它。未启动时，对话页会提示
> “无法连接 Agent 服务”。

也可以只用环境变量：

```bash
MI_AGENT_PROVIDER=deepseek MI_AGENT_MODEL=deepseek-chat MI_AGENT_API_KEY=sk-... \
  uvicorn app.main:app --host 0.0.0.0 --port 8787
```

`service_token` 设置后，所有 `/api/*` 请求需要 `Authorization: Bearer <token>`。

## 供应商

供应商 schema 在 `agent-service/providers.yaml`（可直接编辑，重启生效）：

`GET /api/providers` 返回 schema（OpenAI 兼容 / Anthropic）：

DeepSeek、通义千问（DashScope 兼容）、OpenAI、Kimi、智谱 GLM、火山方舟、OpenRouter、Ollama、Anthropic、**OpenCode Go**，以及自定义 OpenAI 兼容。

OpenCode Go 使用 `https://opencode.ai/inference/go/openai/v1`，服务端会自动注入
`x-opencode-session`（按会话 ID）和 `User-Agent`。

配置通过 `GET/PUT /api/settings` 或 `config.json`；`base_url` 留空时使用供应商默认值。

## API

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/health` | 健康检查 |
| GET | `/api/providers` | 供应商 schema |
| GET/PUT | `/api/settings` | 读取/保存 provider/model/base_url/api_key |
| POST | `/api/analyze` | `{alert_id, focus?}` → `{job_id}` |
| GET | `/api/skills` | 技能列表 |
| GET | `/api/alerts/search?q=` | 告警搜索（@ 选择器） |
| GET/POST | `/api/sessions` | 会话列表 / 新建 |
| GET/PATCH/DELETE | `/api/sessions/{id}` | 详情 / 重命名 / 删除 |
| POST | `/api/chat` | `{session_id?, message, alert_ids[], skills[]}` |
| GET | `/api/jobs/{id}` | 任务状态/报告/落库路径 |
| GET | `/api/jobs/{id}/events` | SSE：status/thinking/tool_call/tool_result/text/report/saved/error/end |

## 会话存储

会话与消息保存在 `agent-service/data/sessions.db`（SQLite，已 gitignore），
面板内对话页与独立对话窗口共用。

## 手机端

手机通过服务地址访问（局域网 IP 或公网域名），在 App 设置里填写：

- Agent 服务地址：如 `http://192.168.1.10:8787`
- 服务 Token：与服务端 `service_token` 一致

公网部署建议放在 HTTPS 反向代理后面。
