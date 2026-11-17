---
name: alert-triage
description: 对单条告警做首轮分诊——判断严重性/影响面、是否噪声、是否需要升级，并收集规则/历史/关联告警。当用户问“这条告警严重吗/要不要处理”，或需要快速判断一条新告警时使用。
---

# 告警分诊（Alert Triage）

## 前置

- 在仓库根目录执行；命令前缀：
  `PYTHONPATH=tools/mi-alert python -m mi_alert`
- 凭证自动读取 `.env` 或桌面端设置，**禁止输出 AK/SK**。
- 所有命令输出 JSON；加 `--pretty` 便于阅读。

## 流程

1. **定位告警**
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert search-alerts \
     --source all --start=-24h --name "<关键词>" --limit 20 --pretty
   ```
   记下返回的 `id`（后续所有工具都用它）。

2. **取详情、规则、历史**
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert alert-detail --id "<id>" --pretty
   PYTHONPATH=tools/mi-alert python -m mi_alert alert-rule --source <arms|cms|sls> --name "<规则名>" --pretty
   PYTHONPATH=tools/mi-alert python -m mi_alert alert-history --id "<id>" --days 7 --pretty
   ```

3. **看同时段关联告警**
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert related-alerts --id "<id>" --minutes 30 --pretty
   ```

4. **判定**
   | 信号 | 倾向 |
   |---|---|
   | 已恢复且持续 < 2 分钟 | 大概率噪声 |
   | 7 天内高频重复（occurrences 高） | 规则阈值不合理 / 已知抖动 |
   | 同实例同时段多条不同告警 | 真实故障，进入调查 |
   | `status=error`（SLS） | 规则执行报错，不是业务告警 |
   | P1/P2 且 Active/firing | 需要立即升级 |

## 输出模板

```
结论：噪声 / 需处理 / 需升级
影响面：<服务/实例/客户可见性>
依据：
- 状态与时间：<active/resolved，开始/结束>
- 近 7 天：<次数、MTTR、级别分布>
- 关联告警：<同实例/同时段>
建议下一步：<深入调查 / 静默 / 调阈值 / 升级>
```

## 注意

- CMS 单次查询窗口 ≤ 15 天；ARMS/SLS 时间按 UTC+8 展示。
- SLS 告警中心默认已过滤 `inactive` 评估记录；`status=error` 是规则执行报错。
- 单条告警不足以定根因，需要时交给 `alert-investigation`。
