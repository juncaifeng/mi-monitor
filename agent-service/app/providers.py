"""Built-in LLM provider schemas.

Every provider is either:
  - openai_compatible: any endpoint implementing /chat/completions
  - anthropic: native Anthropic Messages API
Users can always pick "custom" and enter their own base_url/model.
"""
from __future__ import annotations

from pathlib import Path

from typing import Any

YAML_PATH = Path(__file__).resolve().parents[1] / "providers.yaml"


def _load_yaml() -> list[dict[str, Any]] | None:
    if not YAML_PATH.exists():
        return None
    try:
        import yaml  # type: ignore
    except ImportError:
        return None
    try:
        data = yaml.safe_load(YAML_PATH.read_text(encoding="utf-8")) or {}
        providers = data.get("providers")
        if isinstance(providers, list) and providers:
            return providers
    except Exception:
        return None
    return None


BUILTIN: list[dict[str, Any]] = [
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
        "id": "opencode_go",
        "name": "OpenCode Go",
        "type": "openai_compatible",
        "base_url": "https://opencode.ai/inference/go/openai/v1",
        "models": [
            "kimi-k3", "kimi-k3.1-pro", "glm-5.3", "glm-5.3-flash",
            "qwen3.8-max", "qwen3.8-flash", "qwen3.7-plus",
            "deepseek-v4-pro", "deepseek-v4.1-flash",
            "minimax-m3", "minimax-m3.1-flash",
            "gpt-6-luna", "gpt-5.6-luna", "claude-haiku-5.5",
            "gemini-4-argon", "grok-4.7",
        ],
        "api_key_env": "OPENCODE_API_KEY",
        "default_headers": {
            "x-opencode-session": "{session}",
            "User-Agent": "mi-monitor-agent/0.1",
        },
        "docs": "https://opencode.ai/v2/docs/console/go/",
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

PROVIDERS: list[dict[str, Any]] = _load_yaml() or BUILTIN
_BY_ID = {p["id"]: p for p in PROVIDERS}


DEFAULT_CONTEXT_WINDOW = 32000


def normalize_models(models: Any) -> list[dict[str, Any]]:
    """Accept both ["model"] and [{id, context_window, max_output}]."""
    out: list[dict[str, Any]] = []
    for model in models or []:
        if isinstance(model, str):
            out.append({"id": model, "context_window": 0, "max_output": 0})
        elif isinstance(model, dict) and model.get("id"):
            out.append({
                "id": str(model["id"]),
                "context_window": int(model.get("context_window") or 0),
                "max_output": int(model.get("max_output") or 0),
            })
    return out


def get_provider(provider_id: str) -> dict[str, Any]:
    provider = _BY_ID.get(provider_id)
    if not provider:
        raise ValueError(f"未知供应商: {provider_id}")
    return provider


def public_providers() -> list[dict[str, Any]]:
    out = []
    for provider in PROVIDERS:
        item = dict(provider)
        item["models"] = normalize_models(provider.get("models"))
        out.append(item)
    return out


def resolve_context_window(settings: Any) -> int:
    """Resolve the context window from the selected model schema.

    Priority: explicit override > model.context_window > provider.default_context_window
    > legacy context_token_limit > DEFAULT_CONTEXT_WINDOW.
    """
    override = int(getattr(settings, "context_window_override", 0) or 0)
    if override > 0:
        return override
    try:
        provider = get_provider(settings.provider)
    except ValueError:
        provider = {}
    for model in normalize_models(provider.get("models")):
        if model["id"] == settings.model and model["context_window"] > 0:
            return model["context_window"]
    provider_default = int(provider.get("default_context_window", 0) or 0)
    if provider_default > 0:
        return provider_default
    legacy = int(getattr(settings, "context_token_limit", 0) or 0)
    return legacy if legacy > 0 else DEFAULT_CONTEXT_WINDOW
