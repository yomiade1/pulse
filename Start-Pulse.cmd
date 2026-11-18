@echo off
if not exist "%~dp0artifacts\Pulse-Windows\Pulse.Desktop.exe" (
  echo Build the standalone app first with: powershell -File Build.ps1 -Publish
  pause
  exit /b 1
)
start "" "%~dp0artifacts\Pulse-Windows\Pulse.Desktop.exe"
