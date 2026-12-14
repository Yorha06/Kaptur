# Arsitektur Kaptur Native

Kaptur menggunakan Rust + egui untuk UI dan Windows API untuk pipeline media.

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

- WGC menangkap monitor utama atau HWND jendela target.
- Untuk mode area, frame WGC di-crop sesuai koordinat fisik overlay Win32.
- Frame monitor/jendela yang ukurannya sudah sesuai dikirim sebagai Direct3D surface. Crop dan resize memakai konversi BGRA di CPU.
- Encoder Media Foundation menulis MP4 selama perekaman berlangsung. Tombol Stop tidak menggabungkan segmen atau melakukan encode ulang; encoder hanya menerima EOS dan menyelesaikan container.
- WASAPI menangkap mikrofon dan audio loopback sebagai PCM. Thread mixer tersendiri mencampur keduanya menjadi satu aliran AAC tanpa menunggu callback frame video. Shared pause flag membuang sampel audio selama Pause.
- Durasi MP4 dibaca langsung dari atom `moov/mvhd`.

## Notifikasi dan bahasa

- Saat perekaman dihentikan melalui hotkey global dan file berhasil difinalisasi, worker terpisah menampilkan overlay desktop non-aktif selama sekitar 2,3 detik. Overlay tidak mengambil fokus dan tidak memblokir input.
- Pilihan bahasa antarmuka (Indonesia/English) disimpan bersama preferensi lain di `Data\settings.toml` di folder .exe Kaptur (fallback `%LOCALAPPDATA%\Kaptur` bila folder tidak bisa ditulis). Instalasi lama yang belum memiliki key bahasa otomatis memakai Indonesia.

## Ikon Windows

`ui/logo.png` merupakan sumber tunggal untuk logo aplikasi. `crates/app/build.rs` membuat ICO multi-resolusi 16–256 px pada setiap Cargo build, lalu Win32 resource compiler menanam ikon tersebut ke `kaptur.exe`. Eframe memuat PNG yang sama untuk ikon jendela/taskbar. Inno Setup memakai `ui/kaptur.ico` sebagai ikon installer dan shortcut executable.

## Batas saat ini

- Output native hanya MP4.
- Satu track AAC campuran.
- Tidak ada pembaca durasi MKV lama.
- Thumbnail meminta frame melalui Windows Shell; format yang tidak didukung provider Windows tetap memakai placeholder.
- Capture monitor hanya monitor utama.
- Akselerasi hardware bergantung pada MFT Media Foundation dan dukungan driver GPU.


## Metadata dan thumbnail pustaka

Durasi MP4 dibaca dari atom `moov/mvhd` secara langsung, tanpa mendekode frame. Thumbnail diminta di thread pekerja melalui Windows Shell `IShellItemImageFactory` dengan `SIIGBF_THUMBNAILONLY`, sehingga hasilnya adalah thumbnail video dan bukan ikon file generik. Hasil disimpan sebagai PNG dalam `Data\Cache\Thumbnails` di folder .exe Kaptur; cache key berubah saat path, ukuran, atau waktu modifikasi video berubah. UI tetap responsif dan menampilkan placeholder sementara ekstraksi berjalan. Ketersediaan thumbnail mengikuti provider thumbnail/codec Windows yang terpasang; bila provider tidak dapat menghasilkan thumbnail, placeholder tetap digunakan. Kegagalan menulis cache tidak menggagalkan penampilan thumbnail yang sudah berhasil diekstrak.
