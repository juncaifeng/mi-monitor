"""Build a Pydantic AI model from the configured provider."""
from __future__ import annotations

import os

from pydantic_ai.models.anthropic import AnthropicModel
from pydantic_ai.models.openai import OpenAIChatModel
from pydantic_ai.providers.anthropic import AnthropicProvider
from pydantic_ai.providers.openai import OpenAIProvider

from .providers import get_provider
from .settings import Settings


def build_model(settings: Settings, session_id: str = ""):
    # Smoke-test mode: no LLM call, useful for CI / local wiring checks.
    mode = os.environ.get("MI_AGENT_TEST_MODEL")
    if mode:
        if mode == "text":
            from pydantic_ai.messages import ModelResponse, TextPart
            from pydantic_ai.models.function import FunctionModel

            report = chr(10).join([
                "# 告警分析：自检",
                "",
                "## 结论",
                "自检通过（未调用真实模型）",
                "",
                "## 影响面",
                "无",
                "",
                "## 时间线",
                "- 自检",
                "",
                "## 根因",
                "自检",
                "",
                "## 证据链",
                "- 自检",
                "",
                "## 建议",
                "无",
                "",
            ])

            def reply(messages, info):
                return ModelResponse(parts=[TextPart(report)])

            async def stream_reply(messages, info):
                yield report

            return FunctionModel(reply, stream_function=stream_reply)
        from pydantic_ai.models.test import TestModel

        return TestModel()

    provider = get_provider(settings.provider)
    base_url = settings.base_url or provider.get("base_url") or None
    api_key = settings.api_key or provider.get("default_api_key") or ""
    model_name = settings.model.strip()
    if not model_name:
        raise ValueError("请先配置模型名称")

    if provider["type"] == "anthropic":
        if not api_key:
            raise ValueError(f"{provider['name']} 需要 API Key")
        return AnthropicModel(
            model_name,
            provider=AnthropicProvider(api_key=api_key, base_url=base_url),
        )

    if not base_url:
        raise ValueError("请配置 base_url")
    if not api_key and provider["id"] not in ("ollama", "custom"):
        raise ValueError(f"{provider['name']} 需要 API Key")
    headers = {
        key: value.replace("{session}", session_id or "mi-monitor")
        for key, value in (provider.get("default_headers") or {}).items()
    }
    if headers:
        from openai import AsyncOpenAI

        client = AsyncOpenAI(
            base_url=base_url,
            api_key=api_key or "not-needed",
            default_headers=headers,
        )
        return OpenAIChatModel(model_name, provider=OpenAIProvider(openai_client=client))

    return OpenAIChatModel(
        model_name,
        provider=OpenAIProvider(base_url=base_url, api_key=api_key or "not-needed"),
    )
