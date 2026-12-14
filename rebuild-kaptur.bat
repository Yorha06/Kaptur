@echo off
setlocal EnableExtensions
set "RUSTFLAGS=-D warnings"
cd /d "%~dp0"
title Kaptur 0.1.0 - Rebuild and Run
set "BUILD_RESULT=0"
set "APP_RESULT=0"
set "RUST_BACKTRACE=1"

echo.
echo ========================================
echo        KAPTUR 0.1.0 - REBUILD AND RUN
echo ========================================
echo.

where cargo >nul 2>nul
if errorlevel 1 goto no_cargo

echo [1/2] Cleaning previous build artifacts...
cargo clean
if errorlevel 1 goto build_failed

echo.
echo [2/2] Compiling Kaptur...
cargo build --release --locked -p kaptur-app
if errorlevel 1 goto build_failed

if not exist "%~dp0target\release\kaptur.exe" goto missing_exe

echo.
echo [SUCCESS] Build completed. Launching Kaptur...
echo This Command Prompt window will remain open while the application is running.
echo.
"%~dp0target\release\kaptur.exe"
set "APP_RESULT=%ERRORLEVEL%"
if not "%APP_RESULT%"=="0" goto app_failed

echo.
echo Kaptur closed normally.
goto finish

:no_cargo
echo [ERROR] Rust Cargo was not found.
echo Install Rust from https://rustup.rs, then open a new Command Prompt window.
set "BUILD_RESULT=1"
goto finish

:build_failed
echo.
echo [ERROR] Build failed. Check the compiler output above.
set "BUILD_RESULT=1"
goto finish

:missing_exe
echo.
echo [ERROR] Build completed, but target\release\kaptur.exe was not found.
set "BUILD_RESULT=1"
goto finish

:app_failed
echo.
echo [ERROR] Kaptur exited with code %APP_RESULT%.
echo If the application crashes, the panic/backtrace will be shown above.
set "BUILD_RESULT=%APP_RESULT%"

goto finish

:finish
echo.
echo ========================================
echo Process completed. The Command Prompt window will remain open.
echo ========================================
pause
exit /b %BUILD_RESULT%
