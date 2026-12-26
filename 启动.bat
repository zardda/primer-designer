@echo off
setlocal
chcp 65001 >nul 2>&1
cd /d "%~dp0"
if not exist "%~dp0primer-designer-gui.exe" (
    echo [ERROR] primer-designer-gui.exe not found in %~dp0
    pause
    exit /b 1
)
start "" "%~dp0primer-designer-gui.exe"
