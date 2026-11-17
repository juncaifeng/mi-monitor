# mi-alert 工具参考

所有命令输出 `{"ok": true, "data": …}` 或 `{"ok": false, "error": "…"}`；加 `--pretty` 格式化。
命令前缀：`PYTHONPATH=tools/mi-alert python -m mi_alert`（安装后可直接 `mi-alert`）。

## search-alerts

按时间/来源/名称/实例/级别/状态搜索告警。

```bash
mi-alert search-alerts --source all|arms|cms|sls \
  --start=-24h --end=now \
  --name "<关键词>" --instance "<实例>" \
  --severity P1|P2|P3|P4|P3+ \
  --status active|firing|resolved|silenced|error|pending \
  --limit 50 --pages 3 [--with-raw]
```

- SLS 默认排除 `inactive` 评估记录；显式 `--status inactive` 可查看。
- CMS 自动按 15 天分片。

## alert-detail

```bash
mi-alert alert-detail --id "<id>"
```

返回归一化字段 + `raw` 原始响应。SLS 会按 `alert_instance_id` 或名称回查近 24h。

## alert-rule

```bash
# CMS
mi-alert alert-rule --source cms --name "<规则名>" [--namespace N] [--metric M]

# ARMS
mi-alert alert-rule --source arms --name "<规则名>" \
  [--alert-type APPLICATION_MONITORING_ALERT_RULE] [--cluster-id ID]

# SLS（规则所在 project）
mi-alert alert-rule --source sls --project "<project>" --name "<规则名>"
# 或用告警 ID 反查 project/规则名
mi-alert alert-rule --source sls --id "<id>"
```

## alert-history

```bash
mi-alert alert-history --id "<id>" --days 7 --limit 500
```

返回：`occurrences`、`distinct_days`、`first_ts`、`last_ts`、`status_counts`、`severity_counts`、
`mttr_seconds_avg`（触发→恢复配对）、`recent`（最近 20 条）。

## related-alerts

```bash
mi-alert related-alerts --id "<id>" --minutes 30 --limit 30
```

按同名称/同实例/同来源/时间邻近打分排序。

## metrics-around

```bash
# CMS 告警：自动使用 raw 的 Namespace/MetricName/Dimensions
mi-alert metrics-around --id "<id>" --minutes 30 --period 60

# Prometheus（MQ/自定义指标）
mi-alert metrics-around --start=-30m --end=now \
  --prom-query 'sum(rabbitmq_queue_messages_ready)' --period 60
```

## traces-around / trace-detail

```bash
mi-alert traces-around --start=-30m --end=now \
  --service "<ARMS 应用名>" [--operation O] [--min-duration 500] --limit 20
mi-alert traces-around --id "<id>" --minutes 30
mi-alert trace-detail --trace-id "<TraceID>" [--start=... --end=...]
```

## logs-around

```bash
# SLS 告警：自动使用 raw.project / raw.store
mi-alert logs-around --id "<id>" --start=-30m --end=now --limit 50

# 显式指定
mi-alert logs-around --project "<project>" --logstore "<logstore>" \
  --query '<关键词/traceId>' --start=-30m --end=now
```

## memory

```bash
mi-alert memory search "<关键词>" --limit 20
mi-alert memory list
mi-alert memory add --title "<标题>" [--service S] [--alert-id ID] \
  [--root-cause "..."] [--evidence "..."] [--tags "p2,db"] [--body "..."]
```

## config

```bash
mi-alert config show   # AK 已脱敏
```

## 退出码

- `0`：成功
- `1`：参数/API/查找失败（错误信息在 JSON 的 `error` 字段）
