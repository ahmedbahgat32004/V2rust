@echo off
setlocal
title V2RayRust - restore network
net session >nul 2>&1
if %errorlevel% neq 0 (
    echo Asking for administrator rights...
    powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
    exit /b
)
echo Closing V2RayRust so its kill-switch filters go with it...
rem The kill switch is a filter set owned by the app's own process. Windows
rem removes every one of them when that process ends, so closing it here is
rem what turns the block off. Nothing is left in the firewall afterwards.
powershell -NoProfile -ExecutionPolicy Bypass -Command "$ErrorActionPreference='SilentlyContinue'; Get-Process -Name V2RayRust -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Milliseconds 600"
echo Removing the V2RayRust tunnel routes and DNS...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$ErrorActionPreference='SilentlyContinue'; $n='V2RayRust'; Get-NetRoute -InterfaceAlias $n | Remove-NetRoute -Confirm:$false; Set-DnsClientServerAddress -InterfaceAlias $n -ResetServerAddresses; Get-Process -Name xray,sing-box | Stop-Process -Force; netsh winhttp reset proxy; Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings' -Name ProxyEnable -Value 0; Remove-Item (Join-Path $env:APPDATA 'V2RayRust\tunnel-active') -ErrorAction SilentlyContinue; Remove-Item (Join-Path $env:APPDATA 'V2RayRust\killswitch-active') -ErrorAction SilentlyContinue; Write-Host ''; Write-Host 'Done. Your network settings are back to normal.'"
echo.
pause
