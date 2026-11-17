@echo off
cd /d %~dp0
if not exist config.json copy config.example.json config.json
echo [mi-agent] installing dependencies...
python -m pip install -q -r requirements.txt
echo [mi-agent] starting on http://0.0.0.0:8787
set PYTHONPATH=.;..\tools\mi-alert
python -m uvicorn app.main:app --host 0.0.0.0 --port 8787
pause
