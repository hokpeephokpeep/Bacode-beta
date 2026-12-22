@echo off
setlocal enabledelayedexpansion
cd /d "%~dp0"

echo ==================================================
echo  Bacode Studio - Test, Release Build and EXE Update
echo ==================================================

echo [1/5] Running unit tests (cargo test)...
cargo test
if errorlevel 1 (
    echo [ERROR] cargo test failed! Aborting update.
    exit /b 1
)

echo.
echo [2/5] Building release executable (cargo build --release)...
cargo build --release
if errorlevel 1 (
    echo [ERROR] cargo build --release failed! Aborting update.
    exit /b 1
)

set "SRC_EXE=target\x86_64-pc-windows-gnu\release\bacode-studio.exe"
if not exist "%SRC_EXE%" (
    echo [ERROR] Release binary not found at %SRC_EXE%
    exit /b 1
)

echo.
echo [3/5] Closing any running bacode-studio.exe...
tasklist /FI "IMAGENAME eq bacode-studio.exe" 2>nul | find /I "bacode-studio.exe" >nul
if not errorlevel 1 (
    taskkill /IM bacode-studio.exe /F >nul 2>&1
    timeout /t 1 /nobreak >nul
)

echo.
echo [4/5] Updating root and dist executables...
if not exist "dist" mkdir "dist"
copy /Y "%SRC_EXE%" "bacode-studio.exe" >nul
if errorlevel 1 (
    echo [ERROR] Failed to copy to bacode-studio.exe
    exit /b 1
)
copy /Y "%SRC_EXE%" "dist\bacode-studio.exe" >nul
if errorlevel 1 (
    echo [ERROR] Failed to copy to dist\bacode-studio.exe
    exit /b 1
)
if exist "WebView2Loader.dll" (
    if not exist "dist\WebView2Loader.dll" copy /Y "WebView2Loader.dll" "dist\WebView2Loader.dll" >nul
)
if exist "assets\logos" (
    if not exist "dist\assets\logos" mkdir "dist\assets\logos"
    xcopy /Y /Q "assets\logos\*.svg" "dist\assets\logos\" >nul
)
if exist "assets\fonts" (
    if not exist "dist\assets\fonts" mkdir "dist\assets\fonts"
    xcopy /Y /Q "assets\fonts\*.*" "dist\assets\fonts\" >nul
)
if exist "context-menu.bat" (
    copy /Y "context-menu.bat" "dist\context-menu.bat" >nul
)

echo.
echo [5/5] Running self-test on updated bacode-studio.exe...
.\bacode-studio.exe --self-test
if errorlevel 1 (
    echo [ERROR] bacode-studio.exe --self-test failed!
    exit /b 1
)

echo.
echo ==================================================
echo  UPDATE COMPLETE: bacode-studio.exe + dist\ ready
echo ==================================================
if /I "%~1"=="--pause" pause
exit /b 0
