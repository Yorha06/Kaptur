# Kaptur — Native Windows Screen Recorder

**Version:** 0.1.0  
**Platform:** Windows 10/11 x64  
**Stack:** Rust, egui, Windows Graphics Capture, Direct3D 11, Media Foundation, WASAPI

Kaptur is a native Windows screen recorder for capturing the full desktop, a selected window, or a custom region. It records directly to MP4 and does not require FFmpeg or FFprobe.

## Features

- Full-screen, window, and region capture.
- Live preview and optional mouse cursor capture.
- H.264 and HEVC hardware encoding when supported by the installed Windows media transforms and GPU driver.
- Adjustable resolution, frame rate, and video bitrate.
- Microphone and system-audio capture with input level and gain controls.
- Global start/stop and pause/resume hotkeys.
- Short desktop overlay notification after a recording is saved through the global stop hotkey.
- Recording library with file size, date, MP4 duration, and cached thumbnails.
- Indonesian and English interface labels (main navigation, recording controls, settings, and library).
- Installer generation using Inno Setup 6.

## Catatan perbaikan FPS dan ukuran file

- **Ukuran file:** encoder memakai VBR terbatas (rata-rata = bitrate yang dipilih, puncak 1,5x). Mode "quality" murni tidak lagi dipakai karena banyak encoder GPU mengabaikan batas bitrate (hasilnya ~500 MB/menit). Perkiraan ukuran: bitrate (Mbps) x 7,5 = MB per menit (12 Mbps ~ 90 MB/menit, 18 Mbps ~ 135 MB/menit).
- **Perekaman jendela:** ukuran output diambil dari frame asli WGC, bukan dari `GetWindowRect`, sehingga tidak ada lagi resize CPU per frame.
- **Kelancaran:** pengolahan frame berjalan di thread encoder terpisah; timestamp dirapikan ke grid FPS tetap (monitor 144 Hz tidak lagi membuat jitter).
- Variabel lingkungan opsional: `KAPTUR_QUALITY_MODE=1` (kembali ke mode quality), `KAPTUR_LEGACY_ENCODER=1` (encoder lama).

## Native media pipeline

- **Capture:** Windows Graphics Capture (WGC) and Direct3D 11.
- **Video encoding:** Windows Media Foundation hardware transforms.
- **Audio capture:** WASAPI microphone and system loopback.
- **Audio output:** AAC, mixed into one track.
- **Container:** MP4. The file is written during recording and finalized when recording stops.
- **Duration:** read from MP4 movie-header metadata.
- **Thumbnails:** requested through Windows Shell on a background worker and stored in the local thumbnail cache.

No FFmpeg or FFprobe executable is bundled or invoked. Hardware encoder availability depends on the user's GPU, driver, and Windows media transforms.

## Requirements for building

1. Windows 10/11 x64.
2. Rust stable with the MSVC toolchain. Install from [rustup.rs](https://rustup.rs).
3. Visual Studio Build Tools with **Desktop development with C++**.
4. Inno Setup 6 to produce the installer.

FFmpeg and FFprobe are not required.

## Build and run

Build the application:

```powershell
cargo build --release --locked -p kaptur-app
```

Run the application:

```powershell
cargo run --release --locked -p kaptur-app
```

Or use `run-kaptur.bat` / `build-kaptur.bat`.

## Build the installer

Install Inno Setup 6, then double-click:

```text
build-installer.bat
```

The installer will be written to:

```text
dist/Kaptur-Setup-0.1.0.exe
```

The installer contains the compiled application. Users do not need Rust, Visual Studio, FFmpeg, or FFprobe. GPU driver availability is still required for hardware encoding.

## Repository layout

```text
crates/
  app/             Application UI, recorder orchestration, and Windows overlays
  capture-audio/   WASAPI audio capture and mixing
  capture-video/   Video capture interfaces
  common/          Shared settings and types
  core/            Core recording interfaces
  encode/          Encoding interfaces
  mux/             MP4 muxing interfaces
ui/                Application logo and Windows icon
installer/         Inno Setup installer definition
docs/              Architecture notes
.github/workflows/ Windows CI build
```

## Known limitations

- Recording output is MP4.
- Microphone and system audio are mixed into one AAC track.
- Existing MKV files can remain in the recording folder, but native duration metadata currently supports MP4 only.
- Thumbnail extraction depends on the Windows thumbnail provider and installed codecs.
- Multi-monitor selection is not yet exposed; desktop capture uses the primary monitor.
- Some detailed runtime and device error messages may remain in Indonesian when English is selected.
- Hardware acceleration is requested, but the exact encoder selected by Windows depends on installed Media Foundation transforms and drivers.

## GitHub Actions

The Windows workflow runs tests and builds the release binary on `windows-latest` for pushes and pull requests.

## Development status

This source tree is reset to the initial repository baseline (`0.1.0`). Run the Windows workflow and perform a real recording test on a clean Windows 10/11 machine before publishing a release installer.

No open-source license has been assigned yet. Add a `LICENSE` file before presenting the repository as reusable open-source software.
