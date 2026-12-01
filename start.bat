@echo off
setlocal
powershell.exe -NoProfile -File "%~dp0scripts\publish-outback.ps1" %*
set "publish_exit=%errorlevel%"
if not "%publish_exit%"=="0" (
  echo Publishing failed. Review the error above.
)
if "%~1"=="" pause
exit /b %publish_exit%
