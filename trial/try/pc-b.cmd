@echo off
rem The agents work on this computer. Only made-up ones, in a made-up project beside this file.
cd /d "%~dp0"
if not exist me\remote.json (
  set /p LINE=Paste the line that the first computer shows: 
  setlocal enabledelayedexpansion
  bin\remote.exe connect me "!LINE!" || (pause & exit /b 1)
  endlocal
)
if not exist data bin\simpleharness-practice.exe --project "%~dp0ferry-times" "%~dp0data"
echo Leave this window open.
bin\remote.exe run me bin\simpleharness-practice.exe "%~dp0data"
pause
