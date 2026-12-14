@echo off
setlocal EnableExtensions
set "RUSTFLAGS=-D warnings"
cd /d "%~dp0"
title Kaptur 0.1.0 - Run
set "RESULT=0"
set "RUST_BACKTRACE=1"

echo.
if exist "%~dp0target\release\kaptur.exe" goto run_exe

where cargo >nul 2>nul
if errorlevel 1 goto no_cargo

echo The EXE is missing. Building and launching Kaptur...
cargo run --release --locked -p kaptur-app
set "RESULT=%ERRORLEVEL%"
goto finish

:run_exe
echo Launching Kaptur...
"%~dp0target\release\kaptur.exe"
set "RESULT=%ERRORLEVEL%"
goto finish

:no_cargo
echo [ERROR] Rust Cargo was not found and the EXE is missing.
echo Install Rust from https://rustup.rs, then open a new Command Prompt window.
set "RESULT=1"

:finish
echo.
if not "%RESULT%"=="0" echo Kaptur exited with code %RESULT%. See the output above.
echo Process completed. Press any key to close this window.
pause
exit /b %RESULT%
