# 告警调查 Agent 工具链

现有监控功能（悬浮窗、桌面小组件、告警统计）保持不变；本目录描述的是一套**独立的告警调查工具链**：

```
工具（CLI/JSON） + Skills（分析套路） + Memory（历史结论） → Claude Code 作为 Agent
```

## 快速开始

```bash
# 1) 查看配置（AK/SK 自动从 .env 或桌面端设置读取）
PYTHONPATH=tools/mi-alert python -m mi_alert config show --pretty

# 2) 找告警
PYTHONPATH=tools/mi-alert python -m mi_alert search-alerts \
  --source all --start=-24h --name "数据库" --limit 20 --pretty

# 3) 取详情 / 规则 / 历史
PYTHONPATH=tools/mi-alert python -m mi_alert alert-detail --id "<id>" --pretty
PYTHONPATH=tools/mi-alert python -m mi_alert alert-rule --source arms --name "<规则名>" --pretty
PYTHONPATH=tools/mi-alert python -m mi_alert alert-history --id "<id>" --days 7 --pretty

# 4) 关联 / 指标 / 链路 / 日志
PYTHONPATH=tools/mi-alert python -m mi_alert related-alerts --id "<id>" --minutes 30 --pretty
PYTHONPATH=tools/mi-alert python -m mi_alert metrics-around --id "<id>" --minutes 30 --pretty
PYTHONPATH=tools/mi-alert python -m mi_alert traces-around --service "<应用名>" --start=-30m --end=now --pretty
PYTHONPATH=tools/mi-alert python -m mi_alert logs-around --id "<id>" --start=-30m --end=now --pretty
```

也可以安装成命令：

```bash
pip install -e tools/mi-alert
mi-alert config show --pretty
```

## 目录

| 路径 | 作用 |
|---|---|
| `tools/mi-alert/` | CLI 工具（只读），输出 JSON |
| `agent-service/` | 深度分析 Agent 服务（FastAPI + Pydantic AI，多供应商） |
| `.claude/skills/` | 分析套路：分诊 / 调查 / 根因 / 复盘 |
| `docs/alert-analysis/` | 数据模型、数据源差异、工具参考、记忆规范、Agent 服务 |
| `memory/` | 历史结论与长期知识（markdown + git） |

## Agent 使用方式

在仓库根目录启动 Claude Code，直接说：

- “分诊一下这条告警：<告警名/ID>”
- “追踪一下 <告警名>，看看是不是 DB 慢查询导致的”
- “把这次结论记录到 memory”

Agent 会自动加载 `alert-triage` / `alert-investigation` / `root-cause-analysis` / `alert-postmortem` 技能，并调用 `mi-alert` 工具。
