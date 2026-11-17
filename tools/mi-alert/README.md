# mi-alert

只读告警调查 CLI（ARMS / CMS / SLS / Prometheus），输出 JSON，供人和 Agent 使用。

```bash
# 无需安装
PYTHONPATH=tools/mi-alert python -m mi_alert search-alerts --source all --start=-24h --pretty

# 或安装
pip install -e tools/mi-alert
mi-alert config show --pretty
```

配置读取顺序：环境变量 `ALI_AK`/`ALI_SK` → 仓库 `.env` → mi-monitor 桌面设置 → `~/.mi-alert/config.json`。

完整命令见 `docs/alert-analysis/tool-reference.md`。
