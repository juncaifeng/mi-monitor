# Memory 规范

Memory 用 markdown + git 管理，目标是让 Agent 在下次调查时**先查历史、再下结论**。

## 目录

```
memory/
├── INDEX.md                 # 自动追加的索引（memory add 维护）
├── services/<service>.md    # 服务知识：负责人、依赖、SLO、已知故障模式
├── patterns/<pattern>.md    # 告警特征 → 可能原因 → 验证步骤
└── incidents/<date>-<slug>.md  # 单次调查结论
```

## 写什么

- **incident**：一次具体告警的结论、时间线、证据、处置。
- **pattern**：可复用的故障模式（同类告警出现多次时提炼）。
- **service**：服务级长期知识（依赖、负责人、容量、历史问题）。

## 不写什么

- AK/SK、口令、完整连接串、token。
- 未经验证的猜测（标注“待验证”可以，但不要写成结论）。
- 与代码/git 已能推导的内容。

## 检索约定

- 关键词优先用：服务名、告警名、指标名、错误签名、traceId。
- `memory search` 做大小写不敏感的子串匹配，返回文件/行号/片段。
- 新结论写入后，同类问题优先补充 `patterns/`，避免重复 incident。

## 模板

见 `memory/services/_TEMPLATE.md` 和 `memory/patterns/_TEMPLATE.md`。
