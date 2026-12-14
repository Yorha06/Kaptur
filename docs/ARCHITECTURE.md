# Kaptur Native Architecture

Kaptur uses Rust + egui for the UI and Windows APIs for the media pipeline.

## Pipeline

```text
Windows Graphics Capture
        │
        ▼
Direct3D 11 frame ────────────────┐
        │                         │
        │ (crop/resize only)       │ direct surface
        ▼                         │
BGRA crop/resize                  │
        └────────────┬────────────┘
                     ▼
          Media Foundation encoder
                     ▲
                     │ PCM 48 kHz stereo
              WASAPI mic + loopback
                     │
             PCM mixer / AAC input
                     ▼
             MP4 Media Foundation
                     │
               Flush / finalize
```

- WGC captures the primary monitor or the HWND of the target window.
- In region mode, WGC frames are cropped to the physical coordinates of the Win32 overlay.
- Monitor/window frames that already match the target size are passed on as Direct3D surfaces. Crop and resize use a CPU-side BGRA conversion.
- The Media Foundation encoder writes the MP4 while recording is in progress. The Stop button does not merge segments or re-encode; the encoder only receives EOS and finalizes the container.
- WASAPI captures the microphone and loopback audio as PCM. A dedicated mixer thread combines both into a single AAC stream without waiting for video frame callbacks. A shared pause flag discards audio samples while paused.
- MP4 duration is read directly from the `moov/mvhd` atom.

## Notifications and language

- When recording is stopped through the global hotkey and the file has been finalized successfully, a separate worker shows a non-activating desktop overlay for about 2.3 seconds. The overlay does not take focus and does not block input.
- The interface language choice (Indonesian/English) is stored with the other preferences in `Data\settings.toml` in the Kaptur .exe folder (falling back to `%LOCALAPPDATA%\Kaptur` if the folder is not writable). Older installations that do not yet have a language key automatically use Indonesian.

## Windows icon

`ui/logo.png` is the single source for the application logo. `crates/app/build.rs` generates a multi-resolution 16–256 px ICO on every Cargo build, and the Win32 resource compiler embeds that icon into `kaptur.exe`. Eframe loads the same PNG for the window/taskbar icon. Inno Setup uses `ui/kaptur.ico` as the installer icon and the executable shortcut icon.

## Current limitations

- Native output is MP4 only.
- A single mixed AAC track.
- No duration reader for legacy MKV files.
- Thumbnails request frames through the Windows Shell; formats not supported by a Windows provider keep using a placeholder.
- Monitor capture uses the primary monitor only.
- Hardware acceleration depends on the Media Foundation MFTs and GPU driver support.

## Library metadata and thumbnails

MP4 duration is read directly from the `moov/mvhd` atom, without decoding any frames. Thumbnails are requested on a worker thread through the Windows Shell `IShellItemImageFactory` with `SIIGBF_THUMBNAILONLY`, so the result is a video thumbnail rather than a generic file icon. Results are stored as PNG in `Data\Cache\Thumbnails` in the Kaptur .exe folder; the cache key changes when the video's path, size, or modification time changes. The UI stays responsive and shows a placeholder while extraction is running. Thumbnail availability depends on the installed Windows thumbnail providers/codecs; if a provider cannot produce a thumbnail, the placeholder remains in use. A failure to write the cache does not prevent an already extracted thumbnail from being displayed.
