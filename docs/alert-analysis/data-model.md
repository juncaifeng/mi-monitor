# 统一告警模型

所有工具输出同一种结构：

```json
{
  "id": "arms:<name>:<start_time>:<severity>",
  "source": "arms|cms|sls",
  "severity": "P1|P2|P3|P4|info",
  "status": "active|firing|resolved|silenced|error|pending|inactive",
  "title": "告警名/规则名",
  "instance": "实例/应用/project",
  "ts": 1794885045,
  "end_ts": 1794885465,
  "detail": "描述/指标/区域",
  "raw": { "…原始响应…" }
}
```

## ID 规则

| 来源 | 格式 |
|---|---|
| ARMS | `arms:<告警名>:<YYYY-MM-DD HH:mm:ss>:<P级>` |
| CMS | `cms:<规则>|<实例>|<监控项>:<AlertTime毫秒>:<Level>` |
| SLS | `sls:<alert_instance_id>`（无实例 ID 时 `sls:<名称>:<时间戳>:<状态>`） |

ID 是工具之间传递告警的唯一引用；`alert-detail` / `alert-history` / `related-alerts` / `metrics-around` / `logs-around` 都接受 `--id`。

## 时间语义

- 工具入参：`now`、`-30m`、`-24h`、`-7d`，或 ISO / `YYYY-MM-DD HH:mm:ss`（无时区按 **UTC+8**）。
- 输出 `ts` / `end_ts`：Unix 秒。
- ARMS API 使用 UTC+8 字符串；CMS 使用毫秒时间戳；SLS/Prometheus 使用秒。

## 状态映射

| 来源 | 原始 | 归一化 |
|---|---|---|
| ARMS | Active / Silenced / Resolved | active / silenced / resolved |
| CMS | Level=OK 或 `LevelChange` 以 `->OK` 结尾 | resolved；否则 active |
| SLS | firing / resolved / error / pending / inactive | 原样 |

## 级别映射

| 来源 | 原始 | 归一化 |
|---|---|---|
| ARMS | critical / error / warning / page | P1 / P2 / P3 / P4 |
| CMS | P1–P4 / OK | P1–P4 / info |
| SLS | severity 2–3 / 4–5 / 6–7 / 8–9 / 0 | P1 / P2 / P3 / P4 / info |
