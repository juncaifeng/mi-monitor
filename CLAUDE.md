# mi-monitor 项目说明

## 现有监控功能（不要破坏）

- `src-tauri/`：Rust + Tauri 桌面/Android 应用（悬浮窗、面板、桌面小组件、加密配置迁移）
- `src/`：Svelte 5 前端
- 构建与发布全部走 GitHub Actions（`.github/workflows/`），不在本地构建

## 告警调查 Agent 工具链（新增）

- `tools/mi-alert/`：只读调查 CLI（JSON 输出）
  - 运行：`PYTHONPATH=tools/mi-alert python -m mi_alert <command> --pretty`
  - 凭证自动读取 `.env` 或桌面设置，**禁止输出 AK/SK**
- `.claude/skills/`：调查套路
  - `alert-triage`（分诊）、`alert-investigation`（追踪）、
    `root-cause-analysis`（根因）、`alert-postmortem`（复盘）
- `docs/alert-analysis/`：数据模型、数据源差异、工具参考、memory 规范
- `memory/`：历史结论（markdown + git），写入用 `mi-alert memory add`

## 约定

- 时间：入参支持 `-30m/-24h/-7d`，无时区按 UTC+8；输出统一 Unix 秒。
- SLS 告警中心默认排除 `inactive`；`status=error` 是规则执行报错。
- CMS 单次查询窗口 ≤ 15 天（工具自动分片）。
- 调查结论先查 `memory`，避免重复；结论写入 `memory/incidents/`。
