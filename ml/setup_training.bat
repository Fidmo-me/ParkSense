@echo off
rem AI-DRAFT: launcher written by an AI assistant. It only starts setup_training.ps1 (read that file).
rem ExecutionPolicy Bypass applies to this one run only; nothing is changed system-wide.
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup_training.ps1" %*
echo.
pause
