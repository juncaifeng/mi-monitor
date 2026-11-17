"""Service settings persisted to config.json (never committed)."""
from __future__ import annotations

import json
import os
from dataclasses import asdict, dataclass, fields
from pathlib import Path

DEFAULT_CONFIG_PATH = Path(__file__).resolve().parents[1] / "config.json"


@dataclass
class Settings:
    provider: str = "deepseek"
    model: str = "deepseek-chat"
    base_url: str = ""
    api_key: str = ""
    temperature: float = 0.2
    max_steps: int = 20
    context_token_limit: int = 32000
    context_window_override: int = 0
    compact_ratio: float = 0.7
    keep_recent: int = 6
    service_token: str = ""


def config_path() -> Path:
    return Path(os.environ.get("MI_AGENT_CONFIG", DEFAULT_CONFIG_PATH))


def load() -> Settings:
    settings = Settings()
    path = config_path()
    if path.exists():
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            for f in fields(Settings):
                if f.name in data and data[f.name] is not None:
                    setattr(settings, f.name, data[f.name])
        except Exception:
            pass
    # Environment overrides
    env_map = {
        "MI_AGENT_PROVIDER": "provider",
        "MI_AGENT_MODEL": "model",
        "MI_AGENT_BASE_URL": "base_url",
        "MI_AGENT_API_KEY": "api_key",
        "MI_AGENT_TOKEN": "service_token",
    }
    for env, attr in env_map.items():
        value = os.environ.get(env)
        if value:
            setattr(settings, attr, value)
    if os.environ.get("MI_AGENT_TEMPERATURE"):
        settings.temperature = float(os.environ["MI_AGENT_TEMPERATURE"])
    if os.environ.get("MI_AGENT_MAX_STEPS"):
        settings.max_steps = int(os.environ["MI_AGENT_MAX_STEPS"])
    return settings


def save(settings: Settings) -> None:
    path = config_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(asdict(settings), ensure_ascii=False, indent=2), encoding="utf-8")
    try:
        os.chmod(path, 0o600)
    except Exception:
        pass


def public(settings: Settings) -> dict:
    from .providers import resolve_context_window

    data = asdict(settings)
    data["api_key"] = ""
    data["api_key_set"] = bool(settings.api_key)
    data["context_window"] = resolve_context_window(settings)
    return data
