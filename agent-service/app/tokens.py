"""Token estimation helpers (no third-party dependencies)."""
from __future__ import annotations


def estimate_tokens(text: str) -> int:
    """Rough estimate: CJK chars ≈ 1 token, others ≈ 1/4 token."""
    cjk = sum(1 for ch in text if "一" <= ch <= "鿿")
    return int(cjk + (len(text) - cjk) / 4)
