"""Built-in LLM provider schemas.

Every provider is either:
  - openai_compatible: any endpoint implementing /chat/completions
  - anthropic: native Anthropic Messages API
Users can always pick "custom" and enter their own base_url/model.
"""
from __future__ import annotations

from typing import Any

PROVIDERS: list[dict[str, Any]] = [
    {
        "id": "deepseek",
        "name": "DeepSeek",
        "type": "openai_compatible",
        "base_url": "https://api.deepseek.com/v1",
        "models": ["deepseek-chat", "deepseek-reasoner"],
        "api_key_env": "DEEPSEEK_API_KEY",
        "docs": "https://platform.deepseek.com",
    },
    {
        "id": "qwen",
        "name": "通义千问（DashScope 兼容模式）",
        "type": "openai_compatible",
        "base_url": "https://dashscope.aliyuncs.com/compatible-mode/v1",
        "models": ["qwen-max", "qwen-plus", "qwen-turbo", "qwen3-max"],
        "api_key_env": "DASHSCOPE_API_KEY",
        "docs": "https://help.aliyun.com/zh/model-studio",
    },
    {
        "id": "openai",
        "name": "OpenAI",
        "type": "openai_compatible",
        "base_url": "https://api.openai.com/v1",
        "models": ["gpt-4.1", "gpt-4.1-mini", "gpt-4o", "o3-mini"],
        "api_key_env": "OPENAI_API_KEY",
        "docs": "https://platform.openai.com/docs",
    },
    {
        "id": "kimi",
        "name": "Moonshot Kimi",
        "type": "openai_compatible",
        "base_url": "https://api.moonshot.cn/v1",
        "models": ["kimi-latest", "moonshot-v1-8k", "moonshot-v1-32k", "moonshot-v1-128k"],
        "api_key_env": "MOONSHOT_API_KEY",
        "docs": "https://platform.moonshot.cn",
    },
    {
        "id": "zhipu",
        "name": "智谱 GLM",
        "type": "openai_compatible",
        "base_url": "https://open.bigmodel.cn/api/paas/v4",
        "models": ["glm-4-plus", "glm-4-air", "glm-4-flash"],
        "api_key_env": "ZHIPU_API_KEY",
        "docs": "https://open.bigmodel.cn/dev/api",
    },
    {
        "id": "doubao",
        "name": "火山方舟（豆包）",
        "type": "openai_compatible",
        "base_url": "https://ark.cn-beijing.volces.com/api/v3",
        "models": [],
        "models_hint": "填写方舟推理接入点 ID（ep-...）",
        "api_key_env": "ARK_API_KEY",
        "docs": "https://www.volcengine.com/docs/82379",
    },
    {
        "id": "openrouter",
        "name": "OpenRouter",
        "type": "openai_compatible",
        "base_url": "https://openrouter.ai/api/v1",
        "models": ["anthropic/claude-sonnet-4.5", "openai/gpt-4.1", "deepseek/deepseek-chat"],
        "api_key_env": "OPENROUTER_API_KEY",
        "docs": "https://openrouter.ai/docs",
    },
    {
        "id": "ollama",
        "name": "Ollama（本地）",
        "type": "openai_compatible",
        "base_url": "http://127.0.0.1:11434/v1",
        "models": ["qwen2.5:14b", "llama3.1:8b"],
        "default_api_key": "ollama",
        "docs": "https://ollama.com",
    },
    {
        "id": "anthropic",
        "name": "Anthropic Claude",
        "type": "anthropic",
        "base_url": "https://api.anthropic.com",
        "models": ["claude-sonnet-5", "claude-opus-5", "claude-haiku-4-5"],
        "api_key_env": "ANTHROPIC_API_KEY",
        "docs": "https://docs.anthropic.com",
    },
    {
        "id": "custom",
        "name": "自定义 OpenAI 兼容",
        "type": "openai_compatible",
        "base_url": "",
        "models": [],
        "custom": True,
    },
]

_BY_ID = {p["id"]: p for p in PROVIDERS}


def get_provider(provider_id: str) -> dict[str, Any]:
    provider = _BY_ID.get(provider_id)
    if not provider:
        raise ValueError(f"未知供应商: {provider_id}")
    return provider


def public_providers() -> list[dict[str, Any]]:
    return PROVIDERS
