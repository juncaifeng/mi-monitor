---
title: order-manager 数据库慢调用高频告警根因：/order/list 慢 SELECT coco_order.oc_order_info（9.7s）
service: arms-order-manager-backend-pro
alert_id: arms:3分钟内“数据库”慢调次数较高:2026-11-17 11:10:45:P2
root_cause: /order/list 接口对 coco_order.oc_order_info 的 SELECT 查询慢（最高 9.7s），缺少有效索引/深分页，导致数据库慢调用次数周期性超阈值；规则层面 41 个应用共享同一阈值加剧重复告警。
tags: ARMS,慢SQL,order-manager,RDS,告警治理
date: 2026-11-17
---

# order-manager 数据库慢调用高频告警根因：/order/list 慢 SELECT coco_order.oc_order_info（9.7s）

## 结论

/order/list 接口对 coco_order.oc_order_info 的 SELECT 查询慢（最高 9.7s），缺少有效索引/深分页，导致数据库慢调用次数周期性超阈值；规则层面 41 个应用共享同一阈值加剧重复告警。

## 证据

1) alert_detail raw：Start 11:10:45 / End 11:17:45，值185，rule_id mig_apm_v2_17029170；2) alert_history：7天71次全resolved；3) rule：Pids 41个 + AutoAddNewApplication=true，创建于 2025-01-22 后未调优；4) traces_around 告警窗口：TraceID 00276077fc17948848863946814e9174 内 SELECT coco_order 9678ms → POST /order/list 10343ms；5) related_alerts：仅 score=0 的 SLS error 状态噪声告警。

## 详情

2026-11-17 11:10:45 ARMS P2 告警：arms-order-manager-backend-pro 数据库慢调用 3 分钟均值 185 次（阈值150）。告警窗口内抓到 POST /order/list（OrderController.orderList）单次 10.34s，其中 SELECT coco_order（coco_order.oc_order_info）9.68s，为数据库慢调用主因；同类 /order/list 慢查询在后续时段持续出现（500ms~720ms 的 /order/mobile/detailInfo）。规则 17029170 覆盖 41 个应用且自动纳管新应用，7 天内触发 71 次（P2×19/P3×52，全部 resolved，MTTR ~745s），涉及 order-manager 与 menu-backend 两个不同 RDS 实例，属常态化慢查询。关联 SLS「order-os服务未查询到订单」告警批量出现且 status=error（规则执行报错），与本告警无关，需单独修复该 SLS 告警规则。
