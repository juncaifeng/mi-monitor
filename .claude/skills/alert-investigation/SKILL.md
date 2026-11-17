---
name: alert-investigation
description: 对一条告警做深度追踪——重建 ±30 分钟时间线，关联同实例告警、指标、调用链和日志，判断故障范围。当用户要求“查一下这条告警/追踪一下/为什么告警”时使用。
---

# 告警深度调查（Alert Investigation）

## 前置

- 先用 `alert-triage` 拿到告警 `id` 和基本信息。
- 命令前缀：`PYTHONPATH=tools/mi-alert python -m mi_alert`

## 流程

1. **告警详情**
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert alert-detail --id "<id>" --pretty
   ```
   从 `raw` 里提取：服务/应用名、实例、Namespace、MetricName、Dimensions、traceId 等。

2. **时间线：±30 分钟关联告警**
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert related-alerts --id "<id>" --minutes 30 --pretty
   ```
   重点看：同实例、同服务、同一时间桶的告警。

3. **指标**
   ```bash
   # CMS 来源会自动用告警的 Namespace/MetricName 查询
   PYTHONPATH=tools/mi-alert python -m mi_alert metrics-around --id "<id>" --minutes 30 --pretty

   # 其他来源：用 Prometheus 查询（MQ/自定义指标）
   PYTHONPATH=tools/mi-alert python -m mi_alert metrics-around \
     --start=-30m --end=now --prom-query 'sum(rabbitmq_queue_messages_ready)' --pretty
   ```

4. **调用链**
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert traces-around \
     --start=-30m --end=now --service "<应用名>" --min-duration 500 --limit 20 --pretty
   PYTHONPATH=tools/mi-alert python -m mi_alert trace-detail --trace-id "<TraceID>" --pretty
   ```

5. **日志**
   ```bash
   # SLS 告警可用 --id 自动定位 project/logstore
   PYTHONPATH=tools/mi-alert python -m mi_alert logs-around --id "<id>" \
     --start=-30m --end=now --limit 50 --pretty

   # 或显式指定业务日志库
   PYTHONPATH=tools/mi-alert python -m mi_alert logs-around \
     --project "<project>" --logstore "<logstore>" \
     --query '<关键词或 traceId>' --start=-30m --end=now --pretty
   ```

## 关联判断

- **同一实例** + **同一时间窗** + **不同告警** → 上游/下游依赖故障。
- **指标突增/突降** 与告警开始时间对齐 → 确认触发源。
- **Trace 耗时/错误率** 集中在某个 operation → 定位到接口级。
- **日志错误签名**（异常类、错误码）跨服务重复 → 找共同依赖（DB/MQ/缓存）。

## 输出模板

```
时间线：
- HH:MM 告警 A 触发（P2，实例 X）
- HH:MM 关联告警 B/C
- HH:MM 指标 M 从 a → b
- HH:MM Trace 显示 <operation> P99 从 x → y
- HH:MM 日志出现 <错误签名> n 次
范围：<受影响服务/实例/接口>
疑似触发源：<指标/依赖/变更>
待验证：<下一步证据>
```

## 注意

- 时间统一换算成 UTC+8 展示，但工具内部已处理。
- `traces-around` 的 `--service` 用 ARMS 应用名（可从告警描述里的“应用: xxx”提取）。
- 日志量大时先用关键词/traceId 收窄，再放宽。
