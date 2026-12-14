@echo off
setlocal EnableExtensions
pushd "%~dp0"
title Kaptur - Native Installer Builder

echo.
echo ================================================
echo          KAPTUR - NATIVE INSTALLER BUILDER
echo ================================================
echo.

if not exist "%~dp0build-installer.ps1" goto missing_script
where cargo.exe >nul 2>nul
if errorlevel 1 goto missing_cargo

powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0build-installer.ps1"
set "BUILD_RESULT=%ERRORLEVEL%"
if not "%BUILD_RESULT%"=="0" goto build_failed

echo.
echo [SUCCESS] Installer created successfully.
echo Location: "%~dp0dist"
goto finish

:missing_script
echo [ERROR] build-installer.ps1 was not found.
set "BUILD_RESULT=1"
goto finish

:missing_cargo
echo [ERROR] Rust Cargo was not found.
echo Install stable Rust from https://rustup.rs then run this file again.
set "BUILD_RESULT=1"
goto finish

:build_failed
echo.
echo [ERROR] Installer build failed. Check the error output above.

:finish
echo.
pause
popd
exit /b %BUILD_RESULT%
