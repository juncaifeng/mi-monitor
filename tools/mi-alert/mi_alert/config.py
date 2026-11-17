"""Configuration discovery for the mi-alert CLI.

Order (first hit wins for each field):
  1. environment variables ALI_AK / ALI_SK / MI_REGION
  2. repository .env
  3. mi-monitor desktop settings.json
  4. ~/.mi-alert/config.json
"""
from __future__ import annotations

import json
import os
import sys
from dataclasses import dataclass, field
from pathlib import Path


APP_ID = "com.juncaifeng.mimonitor"
LEGACY_APP_ID = "com.juncaifeng.mi-monitor"


@dataclass
class Config:
    ak: str = ""
    sk: str = ""
    region: str = "cn-hangzhou"
    prom_region: str = "cn-shanghai"
    prom_instance_id: str = ""
    prom_uid: str = ""
    prom_product: str = "cloud-product-amqp"
    prom_query: str = "sum(rabbitmq_queue_messages_ready)"
    window_hours: int = 24
    sources: list[str] = field(default_factory=list)

    @property
    def masked_ak(self) -> str:
        return self.ak[:6] + "****" if self.ak else ""


def _repo_root() -> Path:
    here = Path(__file__).resolve()
    for parent in [here.parent, *here.parents]:
        if (parent / ".git").exists() or (parent / ".env").exists():
            return parent
    return here.parents[3]


def _read_env_file(path: Path) -> dict[str, str]:
    out: dict[str, str] = {}
    if not path.exists():
        return out
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = line.split("=", 1)
        out[k.strip()] = v.strip().strip('"').strip("'")
    return out


def _settings_candidates() -> list[Path]:
    home = Path.home()
    candidates: list[Path] = []
    if sys.platform.startswith("win"):
        appdata = os.environ.get("APPDATA")
        if appdata:
            candidates += [Path(appdata) / APP_ID / "settings.json",
                           Path(appdata) / LEGACY_APP_ID / "settings.json"]
    elif sys.platform == "darwin":
        base = home / "Library" / "Application Support"
        candidates += [base / APP_ID / "settings.json", base / LEGACY_APP_ID / "settings.json"]
    else:
        base = Path(os.environ.get("XDG_CONFIG_HOME", home / ".config"))
        candidates += [base / APP_ID / "settings.json", base / LEGACY_APP_ID / "settings.json"]
    candidates.append(home / ".mi-alert" / "config.json")
    return candidates


def load_config() -> Config:
    cfg = Config()
    cfg.sources = []

    # 1) environment
    if os.environ.get("ALI_AK"):
        cfg.ak = os.environ["ALI_AK"]
        cfg.sources.append("env")
    if os.environ.get("ALI_SK"):
        cfg.sk = os.environ["ALI_SK"]
    if os.environ.get("MI_REGION"):
        cfg.region = os.environ["MI_REGION"]

    # 2) repo .env
    env_file = _repo_root() / ".env"
    env = _read_env_file(env_file)
    if env:
        if not cfg.ak and env.get("ALI_AK"):
            cfg.ak = env["ALI_AK"]
            cfg.sources.append(str(env_file))
        if not cfg.sk and env.get("ALI_SK"):
            cfg.sk = env["ALI_SK"]

    # 3/4) desktop settings.json / user config
    for path in _settings_candidates():
        if not path.exists():
            continue
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except Exception:
            continue
        if not cfg.ak and data.get("ak"):
            cfg.ak = data["ak"]
            cfg.sources.append(str(path))
        if not cfg.sk and data.get("sk"):
            cfg.sk = data["sk"]
        cfg.region = data.get("region") or cfg.region
        cfg.prom_region = data.get("prom_region") or cfg.prom_region
        cfg.prom_instance_id = data.get("prom_instance_id") or cfg.prom_instance_id
        cfg.prom_uid = data.get("prom_uid") or cfg.prom_uid
        cfg.prom_product = data.get("prom_product") or cfg.prom_product
        cfg.prom_query = data.get("prom_query") or cfg.prom_query
        cfg.window_hours = int(data.get("window_hours") or cfg.window_hours)
        break

    return cfg


def require_credentials(cfg: Config) -> None:
    if not cfg.ak or not cfg.sk:
        raise SystemExit(
            "未找到 AK/SK。请设置 ALI_AK/ALI_SK 环境变量，或在仓库 .env / "
            "mi-monitor 设置中配置。"
        )
