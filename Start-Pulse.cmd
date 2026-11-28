@echo off
rem Starts the desktop app built from crates/pulse-app (see README, "Run").
if not exist "%~dp0target\release\pulse-app.exe" (
  echo Build the app first:
  echo   cd crates\pulse-app\ui ^&^& npm ci ^&^& npm run build ^&^& cd ..\..\..
  echo   cargo build --release -p pulse-app -p pulse-cli
  pause
  exit /b 1
)
start "" "%~dp0target\release\pulse-app.exe"
