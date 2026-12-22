@echo off
setlocal enabledelayedexpansion
cd /d "%~dp0"

set "APP_EXE=%~dp0bacode-studio.exe"
if not exist "%APP_EXE%" (
    if exist "%~dp0dist\bacode-studio.exe" set "APP_EXE=%~dp0dist\bacode-studio.exe"
)

if /I "%~1"=="add" goto :ADD_MENU
if /I "%~1"=="remove" goto :REMOVE_MENU

:MENU
cls
echo ==================================================
echo  Barcode Studio - Windows Context Menu Manager
echo ==================================================
echo  Executable: %APP_EXE%
echo.
echo   [1] Add / Install Right-Click Context Menu
echo   [2] Remove / Uninstall Right-Click Context Menu
echo   [0] Exit
echo.
set /p "CHOICE=Select option [1/2/0]: "
if "%CHOICE%"=="1" goto :ADD_MENU
if "%CHOICE%"=="2" goto :REMOVE_MENU
if "%CHOICE%"=="0" exit /b 0
goto :MENU

:ADD_MENU
if not exist "%APP_EXE%" (
    echo [ERROR] bacode-studio.exe not found!
    pause
    exit /b 1
)
for %%B in (
    "HKCU\Software\Classes\Directory\Background\shell\BarcodeStudio"
    "HKCU\Software\Classes\DesktopBackground\shell\BarcodeStudio"
    "HKCU\Software\Classes\*\shell\BarcodeStudio"
) do (
    reg add %%B /v "MUIVerb" /t REG_SZ /d "Barcode Studio" /f >nul
    reg add %%B /v "Icon" /t REG_SZ /d "%APP_EXE%,0" /f >nul
    reg add %%B /v "SubCommands" /t REG_SZ /d "" /f >nul
    reg add "%%~B\shell\01Read" /v "MUIVerb" /t REG_SZ /d "Read" /f >nul
    reg add "%%~B\shell\01Read" /v "Icon" /t REG_SZ /d "%APP_EXE%,0" /f >nul
    reg add "%%~B\shell\01Read\command" /ve /t REG_SZ /d "\"%APP_EXE%\" --read" /f >nul
    reg add "%%~B\shell\02Create" /v "MUIVerb" /t REG_SZ /d "Create" /f >nul
    reg add "%%~B\shell\02Create" /v "Icon" /t REG_SZ /d "%APP_EXE%,0" /f >nul
    reg add "%%~B\shell\02Create\command" /ve /t REG_SZ /d "\"%APP_EXE%\" --create-clipboard" /f >nul
)
echo.
echo [OK] Added Barcode Studio to Windows Right-Click Context Menu.
if "%~1"=="" pause
exit /b 0

:REMOVE_MENU
for %%B in (
    "HKCU\Software\Classes\Directory\Background\shell\BarcodeStudio"
    "HKCU\Software\Classes\DesktopBackground\shell\BarcodeStudio"
    "HKCU\Software\Classes\*\shell\BarcodeStudio"
) do (
    reg delete %%B /f >nul 2>&1
)
echo.
echo [OK] Removed Barcode Studio from Windows Right-Click Context Menu.
if "%~1"=="" pause
exit /b 0
