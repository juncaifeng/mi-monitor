#!/usr/bin/env python3
"""Build the compact built-in read-only OpenAPI metadata pack for the Rust agent.

Input : a local clone of aliyun-openapi-meta (containing canonical/ and metadatas/products.json).
Output: src-tauri/assets/openapi_meta_pack.json (embedded into the binary via include_str!).

Only RPC-style READ-ONLY actions (List/Describe/Get/Query prefix, write/exec words excluded)
with query-location parameters are included. Per-product endpoints come straight from the
official version.json `endpoints` table so special regional domains (e.g. polardb.aliyuncs.com)
are preserved accurately.
"""
from __future__ import annotations

import argparse
import json
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_OUT = REPO_ROOT / "src-tauri" / "assets" / "openapi_meta_pack.json"

# Curated products for cloud/alert troubleshooting on desktop & Android.
BUILTIN_PRODUCTS = [
    "ecs", "eci", "rds", "vpc", "cms", "slb", "alb",
    "r-kvstore", "amqp-open", "nas", "polardb", "dts", "arms",
]

MAX_APIS_PER_PRODUCT = 80
# Always include these live-verified APIs even if below the importance cutoff.
MUST_INCLUDE = {
    "amqp-open": ["ListInstances"],
    "cms": ["DescribeMetricList", "DescribeMetricTop"],
    "dts": ["DescribeSynchronizationJobs"],
    "ecs": ["DescribeInstances", "DescribeSecurityGroups"],
    "eci": ["DescribeContainerGroups", "DescribeContainerGroupStatus", "DescribeContainerGroupEvents", "DescribeContainerLog"],
    "nas": ["DescribeFileSystems"],
    "polardb": ["DescribeDBClusterPerformance", "DescribeDBClusters"],
    "r-kvstore": ["DescribeInstances"],
    "rds": ["DescribeDBInstances"],
    "vpc": ["DescribeEipAddresses", "DescribeVpcs", "DescribeVSwitches"],
    "arms": ["ListTraceApps", "QueryMetricByPage"],
}
READ_RE = re.compile(r"^(List|Describe|Get|Query)[A-Za-z0-9]+$")
WRITE_WORD_RE = re.compile(
    r"(Create|Delete|Modify|Update|Restart|Execute|Exec|Apply|Grant|Revoke|Attach|Detach|Bind|Unbind|Commit|Resize|Copy|Release)",
    re.IGNORECASE,
)


def compact_text(s: str, limit: int) -> str:
    t = " ".join(str(s or "").split())
    return t if len(t) <= limit else t[: limit - 1] + "…"


def pick_field(f: dict, help_limit: int = 120) -> dict:
    out = {
        "name": f.get("name") or "",
        "raw_name": f.get("raw_name") or f.get("name") or "",
        "type": f.get("type") or "string",
    }
    if f.get("required"):
        out["required"] = True
    help_txt = compact_text(f.get("help_zh") or "", help_limit)
    if help_txt:
        out["help"] = help_txt
    if f.get("minimum") is not None:
        out["min"] = f["minimum"]
    if f.get("maximum") is not None:
        out["max"] = f["maximum"]
    return out


def compact_param(p: dict) -> dict | None:
    loc = str(p.get("location") or "query").lower()
    # Only query-located parameters are safe to pass through the generic RPC query/form signer.
    if loc != "query":
        return None
    item = pick_field(p, help_limit=180)
    style = p.get("param_style")
    if style:
        item["style"] = style
    ex = p.get("example")
    if isinstance(ex, (str, int, float)) and not isinstance(ex, bool):
        exs = str(ex).strip().replace("\n", " ")[:80]
        if exs:
            item["example"] = exs
    el_fields = (p.get("element") or {}).get("fields") or []
    if el_fields:
        item["fields"] = [pick_field(f, help_limit=80) for f in el_fields[:20]]
    return item


def choose_version(pdir: Path) -> tuple[Path, dict] | None:
    best = None
    best_key = (-1, "")
    for vdir in pdir.iterdir():
        vfile = vdir / "version.json"
        if not vdir.is_dir() or not vfile.is_file():
            continue
        try:
            vj = json.loads(vfile.read_text(encoding="utf-8"))
        except Exception:
            continue
        if str(vj.get("style") or "").lower() not in ("rpc", ""):
            continue
        apis = vj.get("apis") or {}
        read_cnt = sum(
            1 for a in apis
            if READ_RE.match(a) and not WRITE_WORD_RE.search(a) and (vdir / f"{a}.json").is_file()
        )
        key = (read_cnt, vdir.name)
        if read_cnt > 0 and key > best_key:
            best_key = key
            best = (vdir, vj)
    return best


def extract_endpoints(vj: dict) -> dict[str, str]:
    out: dict[str, str] = {}
    for e in vj.get("endpoints") or []:
        rid = str(e.get("region_id") or "").strip()
        ep = str(e.get("endpoint") or "").strip()
        rname = str(e.get("region_name_zh") or "")
        if rid and ep and ep.endswith(".aliyuncs.com") and "关停" not in rname and "关闭" not in rname:
            out[rid] = ep
    return out


def load_api_tips() -> dict[str, list[str]]:
    """Extract API_TIPS literal from tools/mi-alert/mi_alert/meta_api.py via AST (no import)."""
    import ast
    tips_file = REPO_ROOT / "tools" / "mi-alert" / "mi_alert" / "meta_api.py"
    if not tips_file.is_file():
        return {}
    tree = ast.parse(tips_file.read_text(encoding="utf-8"))
    for node in tree.body:
        if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "API_TIPS" for t in node.targets):
            try:
                return ast.literal_eval(node.value)
            except Exception:
                return {}
    return {}


def build_pack(src: Path) -> dict:
    api_tips = load_api_tips()
    canonical = src / "canonical"
    if not canonical.is_dir():
        raise SystemExit(f"canonical dir not found under {src}")

    pack_products: dict[str, dict] = {}
    for prod in BUILTIN_PRODUCTS:
        pdir = canonical / prod
        if not pdir.is_dir():
            print(f"WARN: skip missing product {prod}")
            continue
        chosen = choose_version(pdir)
        if not chosen:
            print(f"WARN: no RPC version found for {prod}")
            continue
        vdir, vj = chosen
        apis_index = vj.get("apis") or {}

        candidates: list[tuple[float, str, Path]] = []
        for action, info in apis_index.items():
            f = vdir / f"{action}.json"
            if not READ_RE.match(action) or WRITE_WORD_RE.search(action) or not f.is_file():
                continue
            try:
                m = json.loads(f.read_text(encoding="utf-8"))
            except Exception:
                continue
            op = m.get("operation") or {}
            if str(op.get("api_style") or "RPC").upper() != "RPC":
                continue
            raw_params = m.get("parameters") or []
            compact_params = [cp for p in raw_params if (cp := compact_param(p)) is not None]
            # Skip if a non-query parameter was dropped (caller would be unable to supply it)
            if len(compact_params) != len(raw_params):
                continue
            score = float(info.get("importance_score") or m.get("importance_score") or 0.0)
            if action in MUST_INCLUDE.get(prod, []):
                score = 1e9 + score
            candidates.append((score, action, f, m, compact_params))

        # Deduplicate/sort by importance score desc then name, keep top N
        candidates.sort(key=lambda x: (-x[0], x[1]))
        selected = candidates[:MAX_APIS_PER_PRODUCT]

        apis_out: dict[str, dict] = {}
        for _, action, _, m, cparams in selected:
            entry = {
                "desc": compact_text(m.get("description_zh") or action, 140),
                "method": str(m.get("method") or "POST"),
                "params": cparams,
            }
            rel = f"{prod}/{vdir.name}/{action}.json"
            tips = api_tips.get(rel) or []
            if tips:
                entry["tips"] = [compact_text(t, 220) for t in tips[:4]]
            apis_out[action] = entry

        pack_products[prod] = {
            "version": vdir.name,
            "endpoints": extract_endpoints(vj),
            "apis": apis_out,
        }
        print(f"  {prod:12s} version={vdir.name} apis={len(apis_out):3d} endpoints={len(pack_products[prod]['endpoints'])}")

    return {"format": 1, "products": pack_products}


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--src", default=r"E:\git\aliyun-openapi-meta", help="aliyun-openapi-meta checkout root")
    ap.add_argument("--out", default=str(DEFAULT_OUT))
    args = ap.parse_args()
    pack = build_pack(Path(args.src))
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(pack, ensure_ascii=False, separators=(",", ":"))
    out.write_text(text, encoding="utf-8")
    total_apis = sum(len(p["apis"]) for p in pack["products"].values())
    print(f"Wrote {out} ({out.stat().st_size / 1024:.1f} KiB), {len(pack['products'])} products, {total_apis} read-only RPC APIs")


if __name__ == "__main__":
    main()