@echo off
setlocal EnableExtensions
set "RUSTFLAGS=-D warnings"
cd /d "%~dp0"
title Kaptur 0.1.0 - Build
set "RESULT=0"

echo.
echo ========================================
echo           KAPTUR 0.1.0 - BUILD RELEASE
echo ========================================
echo.

where cargo >nul 2>nul
if errorlevel 1 goto no_cargo

echo [1/1] Compiling Kaptur...
echo.
cargo build --release --locked -p kaptur-app
if errorlevel 1 goto build_failed

if not exist "%~dp0target\release\kaptur.exe" goto missing_exe

echo.
echo [SUCCESS] Build completed.
echo EXE: "%~dp0target\release\kaptur.exe"
goto finish

:no_cargo
echo [ERROR] Rust Cargo was not found.
echo Install Rust from https://rustup.rs, then open a new Command Prompt window.
set "RESULT=1"
goto finish

:build_failed
echo.
echo [ERROR] Compilation failed. See the error message above.
set "RESULT=1"
goto finish

:missing_exe
echo.
echo [ERROR] Cargo reported success, but kaptur.exe was not found.
set "RESULT=1"

:finish
echo.
echo This window will remain open until a key is pressed.
pause
exit /b %RESULT%
