# Rust 内置 Agent 内核选型 Spike 报告

日期：2026-12-25
测试模型：OpenCode Go / `deepseek-v4.1-flash`（`https://opencode.ai/inference/go/openai/v1`）

## 1. OpenCode Go 原始 SSE 报文特征（实测抓取）

- 思考流字段：`delta.reasoning_content`（不是标准 OpenAI 的 `reasoning`）。
- 正文流字段：`delta.content`，**可能整段在单个 chunk 内一次性发出**（例如测试“只回复两个字”时正文只有 1 个 content chunk），因此必须累加拼接且兼容任意 chunk 粒度。
- 结束帧：`choices[0].finish_reason = "stop"` 且 `delta: {}`。
- **独立 usage 帧**：正文结束后有一帧 `"choices": []`（空数组）携带 `usage`（含 `prompt_tokens`、`completion_tokens`），解析器绝不能直接索引 `choices[0]`。
- 最后为 `data: [DONE]`。
- **网关强制 Header**：不带 `x-opencode-session` 时返回 HTTP 400：`{"type":"error","error":{"type":"MissingSessionID","message":"Request is missing x-opencode-session and cannot be routed efficiently."}}`。OpenCode Go 会话 Header 应按会话 ID 注入。

## 2. 自研轻量 Agent 循环实测（PASS）

仅依赖项目已有的 `reqwest 0.12 (rustls-tls / ring)` + `tokio` + `serde_json` + `tokio-util`（CancellationToken）。

| 实验 | 结果 | 实测数据 |
|---|---|---|
| 多轮串行工具调用 | **PASS** | 2 个工具串行依赖（先 `lookup_service_instance` 拿 `instance_id`/`metric_name`，再传给 `query_jvm_metric`）。模型严格按 `[lookup, query]` 顺序调用，第 2 步精准收到第 1 步返回的 `i-spike-verify-7391`，最终回答含真实数值 `42.7` 与 `evidence_code=EV-9982-ZQ`。总耗时 9.6s，3 个 LLM 轮次，2 次工具执行。 |
| 流式 thinking / text 解析 | **PASS** | 收到 `thinking_delta` 8 帧（累计 317 字符），`text_delta` 3 帧，usage 帧正常回调（无空 choices 索引 panic），答案正确。 |
| CancellationToken 停止生成 | **PASS** | 请求生成 2000 字长文，后台定时 2.5s 触发 `cancel()`，Agent 循环在 **2.52s** 返回 `Cancelled` 事件（含已接收的部分内容），未触发 `Done`，HTTP 流立即 drop 关闭。 |

## 3. rig（rig-core 0.47.2）对比实测

- **默认连接失败**：`rig` 默认 `OpenAIConfig::client()` 未带 `x-opencode-session`，流返回 `Err(ProviderResponse(400 MissingSessionID))`；且 `model.stream(req)` 本身返回 `Ok(stream)`，错误延迟到流读取阶段才暴露。
- **Header 注入成本**：需额外依赖 `rig-reqwest` 子 crate 并包装 **reqwest 0.13**（`rig` 0.47 使用 reqwest 0.13.5，与项目现有 reqwest 0.12 并存）才能注入默认 Header。
- **注入 Header 后**：流式 `Reasoning`（14 项）与 `Text`（6 项）解析正常（Unknown=0）；工具调用能聚合为 `ToolCall`；drop 流可中断。
- **生态现状**：0.47 将多轮 Agent 循环拆至 `rig-agent`；0.48 处于 rc 预发布重构期（`Model`/`Driver`/`OpenAIConfig` 新架构），API 变动较大。默认 TLS 栈拉入 `aws-lc-sys`。

## 4. 结论

选择**自研轻量内核**移植进 `src-tauri/src/agent/`：与项目现有 reqwest 0.12 / ring 栈完全复用（不重复引入 reqwest 0.13 与 aws-lc），OpenCode Go 协议细节与取消行为 100% 自主可控，核心循环代码精简且已在真机端点实测验证。
