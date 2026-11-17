#!/usr/bin/env bash
set -e
cd "$(dirname "$0")"
[ -f config.json ] || cp config.example.json config.json
python -m pip install -q -r requirements.txt
PYTHONPATH=".:../tools/mi-alert" python -m uvicorn app.main:app --host 0.0.0.0 --port 8787
