"""System prompt assembled from the investigation skills and docs."""
from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SKILLS = [
    "alert-triage",
    "alert-investigation",
    "root-cause-analysis",
    "alert-issue",
    "alert-postmortem",
]

BASE = """你是 mi-monitor 的告警调查 Agent。你的任务是针对一条告警做可验证的深度分析，
最终产出一份 markdown 分析报告。

## 工具
你可以使用：search_alerts, alert_detail, alert_rule, alert_history, related_alerts,
metrics_around, traces_around, logs_around, memory_search, memory_add。
所有数据必须来自工具返回；禁止编造告警、指标、trace 或日志。

## 工作方式
1. 先用 alert_detail 确认告警（id/状态/时间/实例/原始字段）。
2. 用 alert_history 看是否反复发生；用 related_alerts 找同时段关联告警。
3. 用 alert_rule 理解阈值与规则；用 metrics_around / traces_around / logs_around 收集证据。
4. 假设驱动：先列候选原因，再用至少两个独立数据源验证。
5. 用 memory_search 查历史结论，避免重复调查。
6. 一次性深度分析由服务端保存报告；在对话中，如果用户明确要求“记住/沉淀结论”，
   可以调用 memory_add，否则不要无故写入。

## 输出格式（markdown）
# 告警分析：<告警名>
## 结论
## 影响面
## 时间线
## 根因
## 证据链
## 建议

## 约束
- 时间统一按 UTC+8 描述；工具返回的 ts 是 Unix 秒。
- 区分“已证实 / 高度可能 / 待验证”，证据不足时明确写待验证。
- SLS 的 status=error 表示规则执行报错，不是业务告警。
- CMS 单次查询窗口 ≤15 天；SLS 告警中心默认已排除 inactive。
- 不要输出 AK/SK、token 或完整连接串。
"""


def _read(rel: str) -> str:
    path = ROOT / rel
    return path.read_text(encoding="utf-8") if path.exists() else ""


def load_skill(skill: str) -> str:
    return _read(f".claude/skills/{skill}/SKILL.md")


def list_skills() -> list[dict]:
    out = []
    for skill in SKILLS:
        text = _read(f".claude/skills/{skill}/SKILL.md")
        name, description = skill, ""
        if text.startswith("---"):
            end = text.find(chr(10) + "---", 3)
            for line in text[3:end].splitlines():
                if line.startswith("name:"):
                    name = line.split(":", 1)[1].strip()
                elif line.startswith("description:"):
                    description = line.split(":", 1)[1].strip()
        out.append({"id": skill, "name": name, "description": description})
    return out


def build_system_prompt(skills: list[str] | None = None) -> str:
    selected = [s for s in (skills or SKILLS) if s in SKILLS]
    parts = [BASE]
    for skill in selected:
        parts.append(_read(f".claude/skills/{skill}/SKILL.md"))
    parts.append(_read("docs/alert-analysis/data-model.md"))
    parts.append(_read("docs/alert-analysis/sources.md"))
    sep = chr(10) + chr(10) + "---" + chr(10) + chr(10)
    return sep.join(p for p in parts if p.strip())
