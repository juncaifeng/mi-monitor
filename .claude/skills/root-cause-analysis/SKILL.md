---
name: root-cause-analysis
description: 假设驱动的根因分析——提出候选原因，用指标/链路/日志逐项验证，区分症状与根因。当用户要求“根因是什么/为什么会这样/怎么定位”时使用。
---

# 根因分析（Root Cause Analysis）

## 原则

1. **先列假设，再验证**，不要从单条告警直接下结论。
2. 每个结论必须有**可复现的证据**（指标点、traceId、日志片段、规则定义）。
3. 区分：触发源（symptom）→ 直接原因 → 根因（root cause）。
4. 证据不足时明确写“待验证”，不要编造。

## 流程

1. **明确现象**
   - 告警名、级别、开始/结束、影响实例。
   - 用 `alert-detail` 和 `alert-history` 确认：单次还是反复、持续多久、是否恢复。

2. **列候选假设**（示例）
   - 流量突增 / 依赖超时 / DB 慢查询 / MQ 积压 / 发布变更 / 资源不足 / 网络抖动
   - 每个假设写出**可验证的预期**（例如：DB 慢查询 → 指标 `db.slow_count` 上升 + trace 中 DB span 耗时增加）

3. **逐项取数**
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert metrics-around --id "<id>" --minutes 30 --pretty
   PYTHONPATH=tools/mi-alert python -m mi_alert traces-around --service "<svc>" --start=-30m --end=now --pretty
   PYTHONPATH=tools/mi-alert python -m mi_alert logs-around --id "<id>" --start=-30m --end=now --pretty
   ```
   必要时用 Prometheus 查 MQ/自定义指标：
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert metrics-around \
     --start=-30m --end=now --prom-query '<PromQL>' --pretty
   ```

4. **交叉验证**
   - 指标变化时间是否与告警开始时间对齐（±1 个采集周期）。
   - trace 中哪个 span 最先变慢/报错（找最深的异常点）。
   - 日志错误签名是否与指标/trace 指向同一依赖。

5. **结论分级**
   - 已证实：证据充分且互相印证。
   - 高度可能：主要证据支持，但缺一个维度。
   - 待验证：只有间接信号。

## 输出模板

```
现象：<告警/时间/影响面>
假设与验证：
| 假设 | 预期证据 | 实际结果 | 结论 |
|---|---|---|---|
| DB 慢查询 | db.slow_count ↑ | 185→210 | 支持 |
| 流量突增 | QPS ↑ | 持平 | 排除 |
根因：<一句话>
证据链：
1. <指标 + 时间点>
2. <traceId + span>
3. <日志片段>
影响与建议：<止血/修复/长期改进>
```

## 注意

- 不要把“告警恢复”当成“根因已解决”。
- 不要把同一时间窗的巧合当成因果，至少两个独立数据源印证。
- 结论写完后，用 `alert-postmortem` 落库到 memory。
