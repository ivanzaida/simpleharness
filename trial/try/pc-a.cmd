@echo off
rem This computer shows the chats of the other one. Type "offer pc" here to let the other one in.
cd /d "%~dp0"
if not exist window\data mkdir window\data
if not exist me\remote.json (
  set /p LINE=Paste the line from the log of the relay: 
  setlocal enabledelayedexpansion
  bin\remote.exe connect me "!LINE!" || (pause & exit /b 1)
  endlocal
)
powershell -NoProfile -Command "[IO.File]::WriteAllText('%~dp0window\data-folder.json', (@{folder='%~dp0window\data'} | ConvertTo-Json -Compress))"
set SIMPLEHARNESS_DRIVEN=1
set SIMPLEHARNESS_DATA=%~dp0window
set SIMPLEHARNESS_RUNNER=%~dp0bin\none.exe
start "" /b cmd /c "ping -n 4 127.0.0.1 >nul & start "" bin\simpleharness.exe"
bin\remote.exe run me bin\simpleharness-practice.exe "%~dp0data" "%~dp0window\data"
pause
