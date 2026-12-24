@echo off
setlocal
set "ROOT=%~dp0.."
set "BIN=%LOCALAPPDATA%\QuotaGlass\bin"
set "CSC=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if not exist "%CSC%" set "CSC=%WINDIR%\Microsoft.NET\Framework\v4.0.30319\csc.exe"
if not exist "%BIN%" mkdir "%BIN%"
if exist "%BIN%\QuotaGlassTray.exe" tasklist /fi "imagename eq QuotaGlassTray.exe" 2>nul | find /i "QuotaGlassTray.exe" >nul && exit /b 0
"%CSC%" /nologo /target:winexe /optimize+ /out:"%BIN%\QuotaGlassTray.exe" /reference:System.Windows.Forms.dll /reference:System.Drawing.dll /reference:System.Web.Extensions.dll "%~dp0QuotaGlassTray.cs"
if errorlevel 1 exit /b 1
start "" "%BIN%\QuotaGlassTray.exe" "%ROOT%"
