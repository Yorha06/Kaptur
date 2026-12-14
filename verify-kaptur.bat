@echo off
setlocal EnableExtensions
set "RUSTFLAGS=-D warnings"
cd /d "%~dp0"
title Kaptur 0.1.0 - Verify and Build
set "RESULT=0"

where cargo >nul 2>nul
if errorlevel 1 goto no_cargo

echo ========================================
echo KAPTUR 0.1.0 - VERIFY
echo ========================================
echo.
echo [1/2] Running desktop overlay coordinate unit tests...
cargo test --locked -p kaptur-app
if errorlevel 1 goto test_failed

echo.
echo [2/2] Building the Windows release...
cargo build --release --locked -p kaptur-app
if errorlevel 1 goto build_failed

echo.
echo [OK] Tests and build completed.
echo EXE: target\release\kaptur.exe
goto finish

:no_cargo
echo [ERROR] Cargo was not found. Install stable Rust from https://rustup.rs.
set "RESULT=1"
goto finish

:test_failed
echo [ERROR] Unit tests failed. Check the output above.
set "RESULT=1"
goto finish

:build_failed
echo [ERROR] Build failed. Check the output above.
set "RESULT=1"

goto finish

:finish
echo.
echo This Command Prompt window will remain open so you can review the test/build results.
pause
exit /b %RESULT%
