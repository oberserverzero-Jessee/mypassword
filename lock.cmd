@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0lock.ps1"
if errorlevel 1 (
    echo.
    echo Lock failed. Press any key to close this window.
    pause >nul
)
