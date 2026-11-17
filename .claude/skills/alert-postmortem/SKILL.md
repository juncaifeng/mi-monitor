---
name: alert-postmortem
description: 把一次告警调查沉淀成结构化结论并写入 memory（incident + pattern + service 知识）。当调查结束、用户要求“记录一下/写个复盘/沉淀结论”时使用。
---

# 告警复盘与记忆沉淀（Postmortem）

## 前置

- 已完成 `alert-investigation` 或 `root-cause-analysis`。
- memory 位于仓库 `memory/`，markdown + git 可审计。

## 流程

1. **先查历史记忆，避免重复**
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert memory search "<服务名或告警关键词>" --pretty
   PYTHONPATH=tools/mi-alert python -m mi_alert memory list --pretty
   ```

2. **写入本次调查**
   ```bash
   PYTHONPATH=tools/mi-alert python -m mi_alert memory add \
     --title "<告警名> @ <服务>" \
     --service "<服务名>" \
     --alert-id "<id>" \
     --root-cause "<一句话根因>" \
     --evidence "<指标/traceId/日志/时间线，用分号分隔>" \
     --tags "p2,db,mq" \
     --body "<可选的详细时间线与处置过程>"
   ```

3. **更新长期知识（人工确认后）**
   - 新故障模式 → `memory/patterns/<pattern>.md`
   - 服务依赖/负责人变化 → `memory/services/<service>.md`
   - 索引由 `memory add` 自动追加到 `memory/INDEX.md`

## 复盘模板

```
## 概要
- 告警：
- 时间：
- 影响：
- 级别：

## 时间线
- HH:MM ...
- HH:MM ...

## 根因
<一句话 + 证据链>

## 处置
- 止血：
- 修复：
- 验证：

## 改进项
- [ ] 监控/阈值
- [ ] 容量/依赖
- [ ] 文档/值班
```

## 注意

- memory 里不要写 AK/SK、口令、完整连接串。
- 一个 incident 一个文件；同类问题优先补充 pattern，而不是重复建 incident。
- 写入后运行 `git status` 确认只新增了预期文件。
