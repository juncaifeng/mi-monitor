# 数据源差异与限制

## ARMS（2019-08-08）

- 告警事件：`ListAlertEvents`，时间参数为 **UTC+8** `YYYY-MM-DD HH:mm:ss`。
- 告警规则：`GetAlertRules`，`AlertNames` / `AlertIds` 必须是 **JSON 数组字符串**（如 `["name"]`）；
  `AlertType` 新版必传，默认 `APPLICATION_MONITORING_ALERT_RULE`。
- 静默策略：`ListSilencePolicies`（不是 `ListSilences`）。
- 调用链：`SearchTraces` 返回 `TraceInfos`；`GetTrace` 用 `TraceID`。
- 同一告警会按评估重复出现，统计时按（告警名 + 级别）去重。

## CMS（2019-01-01）

- 报警历史：`DescribeAlertLogList`，时间单位为毫秒。
- **单次查询窗口 ≤ 15 天**，只能查最近 1 年；工具会自动按 15 天分片。
- 同一（规则 + 实例 + 监控项）可能有多条不同级别事件；工具取“最新状态”用于统计。
- 指标查询：`DescribeMetricList`，需要 `Namespace` + `MetricName` + `Dimensions`。
- 静默/黑名单：`DescribeMetricRuleBlackList`；规则：`DescribeMetricRuleList`。

## SLS（2020-12-30，ROA）

- 告警历史在告警中心 project：`sls-alert-<uid>-<region>`，logstore `internal-alert-center-log`。
  **告警中心不一定和主 region 同区域**，工具会自动跨区域发现。
- 每条评估都会写日志：必须过滤 `inactive`（工具默认 `not "alert.status": 'inactive'`）。
- `status=error` 表示**规则执行报错**，不是业务告警。
- 告警规则：`GetAlert` / `ListAlerts`（在规则所属 project 下）。
- 业务日志：`GetLogs`（`POST /logstores/{logstore}/logs`），告警 raw 里的 `project` / `store` 可直接用。
- ROA 签名要点：`Content-MD5` 为 **32 位大写 HEX**，并参与签名。

## Prometheus（ARMS 托管）

- `GetPrometheusApiToken` 换 Bearer Token（缓存 30 分钟）。
- 查询地址：`http://{region}.arms.aliyuncs.com:9090/api/v1/prometheus/{实例}/{uid}/{product}/{region}/api/v1/{query|query_range}`。
- 仅支持 HTTP（9090 端口 TLS 不通）。
