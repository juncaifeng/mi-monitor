---
title: rm-uf6sjznis4c942vcr RDS CPU 打满（峰值99.5%）与 order-os 结算异步任务风暴相关
service: rds/rm-uf6sjznis4c942vcr
alert_id: cms:SystemDefault_acs_rds_dashboard_CpuUsage|rm-uf6sjznis4c942vcr|CpuUsage:1794897308514:OK
root_cause: order-os 结算异步任务（SimpleAsyncTaskExecutor，每任务新建线程、线程号累计超 5500 万）对 rm-uf6sjznis4c942vcr 发起无界并发的订单查询/更新 SQL，叠加慢查询放大，导致该 RDS 实例 CPU 从 ~15% 阶跃升至峰值 99.5% 并持续超阈值；同时 order 查询超时/未命中引发 order-os 业务告警。
tags: rds,cpu,order-os,settlement,异步线程池,慢查询
date: 2026-11-17
---

# rm-uf6sjznis4c942vcr RDS CPU 打满（峰值99.5%）与 order-os 结算异步任务风暴相关

## 结论

order-os 结算异步任务（SimpleAsyncTaskExecutor，每任务新建线程、线程号累计超 5500 万）对 rm-uf6sjznis4c942vcr 发起无界并发的订单查询/更新 SQL，叠加慢查询放大，导致该 RDS 实例 CPU 从 ~15% 阶跃升至峰值 99.5% 并持续超阈值；同时 order 查询超时/未命中引发 order-os 业务告警。

## 证据

指标：CPU 基线 ~15-25%（00:15-00:29），00:30 起阶跃至 40-75%，00:58 起持续 85-95%+，01:21 峰值 99.5%，持续 >95% 约 8 分钟；同账号另两台 RDS（rm-uf60onnv7h7lw30v5、rm-uf60773401mgmc733）全程 <6%，排除全局查询风暴。规则：Warn>80% Average，5 次，周期 300s。历史：7 天 12 次、MTTR≈25min。日志：order-os-backend SimpleAsyncTaskExecutor 线程号达 55/56 万，settlement 异步任务无界并发查询订单表，与 CPU 曲线同步飙升。
