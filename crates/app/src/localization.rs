pub fn text(language: &str, value: &'static str) -> &'static str {
    if language != "en" {
        return value;
    }

    match value {
        "Rekam" => "Record",
        "Rekaman" => "Recordings",
        "Pengaturan" => "Settings",
        "Sumber" => "Source",
        "Layar penuh" => "Full screen",
        "Monitor utama" => "Primary monitor",
        "Jendela" => "Window",
        "Jendela target" => "Target window",
        "Pilih jendela target" => "Select target window",
        "Area" => "Region",
        "Pilih di layar asli" => "Select on desktop",
        "Muat ulang daftar jendela" => "Refresh window list",
        "Monitor yang direkam" => "Captured monitor",
        "Seluruh area monitor utama akan direkam." => "The entire primary monitor will be recorded.",
        "Area yang direkam" => "Captured region",
        "Belum ada area dipilih" => "No region selected",
        "Menunggu pilihan desktop..." => "Waiting for desktop selection...",
        "Pilih ulang area di desktop" => "Select region again",
        "Pilih area di desktop" => "Select region on desktop",
        "Hapus pilihan area" => "Clear selected region",
        "Pemilih area sedang aktif di desktop asli." => "The region selector is active on the desktop.",
        "Tampilkan kursor" => "Show cursor",
        "Belum ada jendela target dipilih" => "No target window selected",
        "Pilih jendela yang terlihat dan tidak diminimalkan." => "Choose a visible, non-minimized window.",
        "Pratinjau jendela" => "Window preview",
        "Pratinjau desktop" => "Desktop preview",
        "Pratinjau" => "Preview",
        "Pratinjau belum aktif" => "Preview is not active",
        "Coba ulang pratinjau" => "Retry preview",
        "Pratinjau dan rekaman hanya menangkap jendela target ini." => "Preview and recording capture only this target window.",
        "Preview dan rekaman hanya menangkap jendela target yang dipilih." => "Preview and recording capture only the selected target window.",
        "Preview live desktop. Pemilihan area selalu dilakukan langsung pada desktop Windows." => "Live desktop preview. Region selection is performed directly on the Windows desktop.",
        "Pilih area pada desktop Windows; preview akan menampilkan crop yang sama dengan hasil rekaman." => "Select a region on the Windows desktop; preview will show the same crop as the recording.",
        "Ubah di pengaturan" => "Change in settings",
        "Belum ada rekaman" => "No recordings yet",
        "Video yang selesai direkam akan muncul di sini." => "Completed recordings will appear here.",
        "Durasi: membaca..." => "Duration: reading...",
        "Durasi: tidak tersedia" => "Duration: unavailable",
        "Tersimpan" => "Saved",
        "Siap merekam" => "Ready to record",
        "Menyiapkan" => "Preparing",
        "Menyimpan" => "Saving",
        "Merekam" => "Recording",
        "Dijeda" => "Paused",
        "Rekaman selesai" => "Recording saved",
        "Recorder berhenti karena error" => "Recorder stopped due to an error",
        "Mulai rekam" => "Start recording",
        "Menyiapkan..." => "Preparing...",
        "Berhenti" => "Stop",
        "Jeda" => "Pause",
        "Lanjutkan" => "Resume",
        "Tekan F9 untuk mulai" => "Press F9 to start",
        "F9 berhenti, F10 jeda" => "F9 stop, F10 pause",
        "F10 untuk melanjutkan" => "F10 to resume",
        "Menyiapkan sumber capture" => "Preparing capture source",
        "Menyimpan rekaman" => "Saving recording",
        "Sedang ditulis" => "Writing",
        "Ukuran berkas" => "File size",
        "Frame terlewat" => "Dropped frames",
        "FPS" => "FPS",
        "Audio" => "Audio",
        "Mikrofon" => "Microphone",
        "Suara sistem" => "System audio",
        "Hasil rekaman" => "Recording output",
        "Disimpan di" => "Saved to",
        "Tampilkan di folder" => "Show in folder",
        "Putar" => "Play",
        "Hapus" => "Delete",
        "Pengaturan dikunci selama merekam. Berhenti dulu untuk mengubahnya." => "Settings are locked while recording. Stop first to make changes.",
        "Video" => "Video",
        "Preset" => "Preset",
        "Kualitas Efisien" => "Efficient Quality",
        "Kualitas Seimbang" => "Balanced Quality",
        "Kualitas Tinggi" => "High Quality",
        "Ukuran Kecil" => "Small Size",
        "Kustom" => "Custom",
        "Pilih profil berdasarkan kebutuhan. Arahkan kursor ke pilihan untuk melihat detail." => "Choose a profile for your needs. Hover over an option for details.",
        "Encoder" => "Encoder",
        "Otomatis memilih encoder yang tersedia. H.264 lebih kompatibel; H.265 / HEVC biasanya menghasilkan berkas lebih kecil." => "Automatically selects an available encoder. H.264 is more compatible; H.265 / HEVC usually creates smaller files.",
        "Codec" => "Codec",
        "Format kompresi audio yang digunakan saat merekam." => "Audio compression format used for recording.",
        "Format kompresi video yang digunakan saat merekam." => "Video compression format used for recording.",
        "Resolusi" => "Resolution",
        "Sama dengan sumber" => "Match source",
        "Maks. 1920 × 1080" => "Max. 1920 × 1080",
        "Maks. 1280 × 720" => "Max. 1280 × 720",
        "Batas resolusi video hasil rekaman." => "Maximum output video resolution.",
        "Frame rate" => "Frame rate",
        "Jumlah frame yang direkam setiap detik." => "Number of frames captured per second.",
        "Mode" => "Mode",
        "VBR menghemat ukuran file dengan menyesuaikan bitrate; CBR memakai bitrate tetap sehingga kualitas lebih konsisten." => "VBR saves file size by adapting the bitrate; CBR uses a fixed bitrate for more consistent quality.",
        "Bitrate" => "Bitrate",
        "Bitrate lebih tinggi mempertahankan detail pada adegan bergerak, tetapi menghasilkan berkas lebih besar." => "Higher bitrates preserve more detail in motion-heavy scenes but create larger files.",
        "Target bitrate video dalam Mbps." => "Target video bitrate in Mbps.",
        "Mbps" => "Mbps",
        "Track" => "Track",
        "Mikrofon dan suara sistem digabung dalam satu track audio." => "Microphone and system audio are mixed into one audio track.",
        "Bitrate audio yang lebih tinggi mempertahankan detail suara, tetapi menambah ukuran file." => "Higher audio bitrates preserve more sound detail but increase file size.",
        "Keluaran" => "Output",
        "Format" => "Format",
        "Format video hasil rekaman." => "Recorded video format.",
        "Folder" => "Folder",
        "Lokasi penyimpanan rekaman. Klik jalur untuk membukanya." => "Recording destination. Click the path to open it.",
        "Ubah" => "Change",
        "Pilih folder penyimpanan" => "Choose recording folder",
        "Nama berkas" => "File name",
        "Gunakan {tanggal} dan {jam} sebagai placeholder. Ekstensi ditambahkan otomatis." => "Use {date} and {time} as placeholders. The file extension is added automatically.",
        "Contoh: Kaptur_{tanggal}_{jam}" => "Example: Kaptur_{date}_{time}",
        "Umum" => "General",
        "Bahasa" => "Language",
        "Pilih bahasa antarmuka aplikasi." => "Choose the application interface language.",
        "Pintasan keyboard" => "Keyboard shortcuts",
        "Mulai / berhenti" => "Start / stop",
        "Jeda / lanjutkan" => "Pause / resume",
        "Ruang disk" => "Disk space",
        "Kombinasi ini sudah digunakan pintasan lainnya." => "This key combination is already assigned to another shortcut.",
        "Maksimal tiga tombol, termasuk tombol modifier." => "A maximum of three keys, including modifier keys, is allowed.",
        "Layar utama" => "Primary display",
        "Posisi desktop" => "Desktop position",
        "Campuran · 1 track" => "Mixed · 1 track",
        "Mikrofon + suara sistem (AAC, campuran)" => "Microphone + system audio (AAC, mixed)",
        "Mikrofon (AAC)" => "Microphone (AAC)",
        "Suara sistem (AAC)" => "System audio (AAC)",
        "Nonaktif" => "Disabled",
        "Tekan kombinasi... (Esc batal)" => "Press a key combination... (Esc to cancel)",
        "Tekan kombinasi maksimal 3 tombol. Esc untuk membatalkan." => "Press a combination of up to 3 keys. Press Esc to cancel.",
        "Klik untuk mengganti pintasan keyboard." => "Click to change the keyboard shortcut.",
        "Edit" => "Edit",
        "Monitor mikrofon" => "Microphone monitor",
        "Monitor suara sistem" => "System audio monitor",
        "Perangkat tidak tersedia" => "Device unavailable",
        "Buka folder" => "Open folder",
        "Tidak tersedia" => "Unavailable",
        "Otomatis" => "Automatic",
        "H.264 · 1080p · 30 FPS · 5 Mbps. Untuk desktop dan browser." => "H.264 · 1080p · 30 FPS · 5 Mbps. For desktop and browser recording.",
        "H.264 · 1080p · 60 FPS · 12 Mbps. Untuk penggunaan umum dan gaming." => "H.264 · 1080p · 60 FPS · 12 Mbps. For general use and gaming.",
        "H.264 · 1080p · 60 FPS · 18 Mbps CBR. Untuk adegan dengan banyak gerakan." => "H.264 · 1080p · 60 FPS · 18 Mbps CBR. For scenes with lots of motion.",
        "H.265 / HEVC · 1080p · 30 FPS · 4 Mbps. Ukuran lebih kecil; kompatibilitas pemutar bergantung perangkat." => "H.265 / HEVC · 1080p · 30 FPS · 4 Mbps. Smaller files; player compatibility depends on the device.",
        "Kaptur disembunyikan sementara. Tarik kotak langsung di layar Windows, lalu lepaskan mouse untuk mengonfirmasi. Tekan Esc untuk batal." => "Kaptur is temporarily hidden. Drag a box directly on the Windows desktop, then release the mouse to confirm. Press Esc to cancel.",
        "Pemilih area desktop sedang aktif..." => "Desktop region selector is active...",
        "Pemilih area desktop berhenti tanpa mengirim hasil." => "The desktop region selector stopped without returning a selection.",
        "Pilih jendela target untuk memulai pratinjau." => "Select a target window to start the preview.",
        "Pilih area pada desktop untuk melihat pratinjaunya." => "Select a region on the desktop to preview it.",
        "Menyiapkan capture..." => "Preparing capture...",
        "Menyiapkan capture sumber" => "Preparing capture source",
        "Menyelesaikan file..." => "Finalizing file...",
        "Menjeda..." => "Pausing...",
        "Melanjutkan..." => "Resuming...",
        "Membuka Windows Graphics Capture..." => "Opening Windows Graphics Capture...",
        "Membuka capture desktop..." => "Opening desktop capture...",
        "Menunggu frame Windows Graphics Capture. Pastikan jendela target masih terbuka." => "Waiting for a Windows Graphics Capture frame. Make sure the target window is still open.",
        "Menunggu frame desktop dari Windows Graphics Capture. Pastikan Windows tidak terkunci." => "Waiting for a desktop frame from Windows Graphics Capture. Make sure Windows is not locked.",
        "PREVIEW TIDAK AKTIF" => "PREVIEW INACTIVE",
        "PILIH JENDELA TARGET" => "SELECT TARGET WINDOW",
        "PILIH AREA REKAMAN" => "SELECT RECORDING REGION",
        "DIJEDA" => "PAUSED",
        "Gagal menghapus rekaman" => "Failed to delete recording",
        "Daftar perangkat audio gagal dimuat" => "Failed to load audio devices",
        "Pilih jendela target sebelum mulai merekam." => "Select a target window before recording.",
        "Preview sumber belum menerima frame. Perekaman dikunci sampai sumber target terverifikasi." => "The source preview has not received a frame. Recording is locked until the target source is verified.",
        "Pilih area rekam terlebih dahulu menggunakan tombol Pilih area di desktop." => "Select a recording region first using the Select region on desktop button.",
        "Worker recorder tidak berjalan." => "The recorder worker is not running.",
        "Koneksi ke recorder terputus." => "The connection to the recorder was lost.",
        _ => value,
    }
}

/// Translates app-generated error messages while preserving native OS diagnostics.
/// Newline-separated errors are translated independently so recorder shutdown
/// failures cannot leave later lines in the wrong language.
pub fn message(language: &str, value: &str) -> String {
    if language != "en" {
        return value.to_owned();
    }

    value
        .split('\n')
        .map(translate_message_line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn translate_message_line(value: &str) -> String {
    const PREFIXES: &[(&str, &str)] = &[
        // Audio device discovery and WASAPI capture.
        ("Tidak dapat memulai enumerasi perangkat audio:", "Could not start audio device enumeration:"),
        ("Thread enumerasi perangkat audio berhenti saat inisialisasi:", "The audio device enumeration thread stopped during initialization:"),
        ("Thread enumerasi perangkat audio berhenti.", "The audio device enumeration thread stopped."),
        ("Enumerasi perangkat audio hanya tersedia di Windows.", "Audio device enumeration is only available on Windows."),
        ("Tidak dapat memulai thread capture audio:", "Could not start the audio capture thread:"),
        ("Thread capture audio berhenti saat inisialisasi:", "The audio capture thread stopped during initialization:"),
        ("Capture audio WASAPI hanya tersedia di Windows.", "WASAPI audio capture is only available on Windows."),
        ("Thread capture audio berhenti secara tidak terduga.", "The audio capture thread stopped unexpectedly."),
        ("Gagal menginisialisasi COM untuk audio:", "Failed to initialize COM for audio:"),
        ("Gagal membuat enumerator audio:", "Failed to create the audio enumerator:"),
        ("Gagal membaca daftar perangkat audio:", "Failed to read the audio device list:"),
        ("Gagal menghitung perangkat audio:", "Failed to count audio devices:"),
        ("Gagal membuka perangkat audio #", "Failed to open audio device #"),
        ("Gagal membaca ID perangkat audio #", "Failed to read the audio device ID #"),
        ("ID perangkat audio #", "Audio device ID #"),
        ("Gagal membaca nama perangkat audio #", "Failed to read the audio device name #"),
        ("Gagal mengonversi nama perangkat audio #", "Failed to convert the audio device name #"),
        ("Gagal membersihkan nama perangkat audio #", "Failed to clean up the audio device name #"),
        ("Gagal menyiapkan capture WASAPI:", "Failed to prepare WASAPI capture:"),
        ("Tidak dapat membuat file audio ", "Could not create audio file "),
        ("Tidak dapat menulis header WAV:", "Could not write the WAV header:"),
        ("Recorder tidak menerima capture audio:", "The recorder did not receive audio capture data:"),
        ("Gagal menghentikan stream audio:", "Failed to stop the audio stream:"),
        ("Gagal membaca packet size WASAPI:", "Failed to read the WASAPI packet size:"),
        ("Gagal membaca buffer WASAPI:", "Failed to read the WASAPI buffer:"),
        ("Ukuran packet audio melebihi batas.", "The audio packet size exceeds the limit."),
        ("Gagal menulis audio WAV:", "Failed to write WAV audio:"),
        ("WASAPI mengembalikan buffer audio kosong.", "WASAPI returned an empty audio buffer."),
        ("Gagal melepas buffer WASAPI:", "Failed to release the WASAPI buffer:"),
        ("Antrean audio recorder terputus:", "The recorder audio queue was disconnected:"),
        ("File WAV melebihi batas ukuran RIFF 4 GiB.", "The WAV file exceeds the 4 GiB RIFF size limit."),
        ("Gagal membaca ukuran WAV:", "Failed to read the WAV size:"),
        ("Ukuran file WAV tidak valid.", "The WAV file size is invalid."),
        ("Gagal menyelesaikan header WAV:", "Failed to finalize the WAV header:"),

        // Native Windows Graphics Capture and desktop region selection.
        ("Windows Graphics Capture tidak dapat memulai:", "Windows Graphics Capture could not start:"),
        ("Penerima frame jendela sudah digunakan.", "The window frame receiver is already in use."),
        ("Ukuran frame jendela terlalu besar.", "The window frame is too large."),
        ("Ukuran buffer frame monitor tidak cocok:", "Monitor frame buffer size mismatch:"),
        ("Ukuran buffer frame tidak cocok:", "Frame buffer size mismatch:"),
        ("Penerima frame jendela sudah ditutup.", "The window frame receiver has been closed."),
        ("Jendela target ditutup saat sedang direkam.", "The target window was closed during recording."),
        ("Windows gagal membaca daftar jendela.", "Windows could not read the window list."),
        ("Perekaman jendela hanya tersedia pada Windows.", "Window recording is only available on Windows."),
        ("Tidak dapat menemukan monitor utama:", "Could not find the primary monitor:"),
        ("Penerima frame monitor sudah digunakan.", "The monitor frame receiver is already in use."),
        ("Ukuran frame monitor terlalu besar.", "The monitor frame is too large."),
        ("Penerima frame monitor sudah ditutup.", "The monitor frame receiver has been closed."),
        ("Pemilihan area desktop native hanya tersedia di Windows.", "Native desktop region selection is only available on Windows."),
        ("Tidak dapat menjalankan pemilih area desktop:", "Could not start the desktop region selector:"),
        ("Resolusi monitor utama tidak valid untuk pemilihan area.", "The primary monitor resolution is invalid for region selection."),
        ("Area terlalu kecil. Pilih minimal 64 × 64 piksel di desktop.", "The selected region is too small. Select at least 64 × 64 pixels on the desktop."),
        ("Tidak dapat membaca ukuran overlay pemilihan area.", "Could not read the desktop region overlay dimensions."),
        ("Ukuran gambar overlay pemilihan area terlalu besar.", "The desktop region overlay image is too large."),
        ("Tidak dapat membuat surface overlay pemilihan area.", "Could not create the desktop region overlay surface."),
        ("Tidak dapat mengalokasikan gambar overlay pemilihan area.", "Could not allocate the desktop region overlay image."),
        ("Windows gagal memperbarui tampilan overlay pemilihan area.", "Windows could not update the desktop region overlay."),
        ("Windows gagal membuat overlay pemilihan area desktop.", "Windows could not create the desktop region overlay."),

        // Hotkeys and countdown overlay.
        ("Tidak dapat memulai hotkey global:", "Could not start global hotkeys:"),
        ("Tidak dapat memperbarui hotkey global:", "Could not update global hotkeys:"),
        ("Pintasan global ", "Global shortcut "),
        ("Tidak dapat memulai overlay hitung mundur:", "Could not start the countdown overlay:"),
        ("Overlay berhenti saat inisialisasi:", "The overlay stopped during initialization:"),
        ("Overlay hitung mundur gagal ", "The countdown overlay failed to "),

        // Preview and recorder pipeline.
        ("Area preview terlalu kecil. Pilih area minimal 64 × 64 piksel.", "The preview region is too small. Select a region of at least 64 × 64 pixels."),
        ("Area preview berada di luar batas monitor. Pilih ulang area.", "The preview region is outside the monitor bounds. Select the region again."),
        ("Ukuran sumber capture tidak valid:", "The capture source dimensions are invalid:"),
        ("Preview native Windows hanya tersedia pada Windows 10/11.", "Native Windows preview is only available on Windows 10/11."),
        ("Tidak dapat membuat thread preview jendela:", "Could not create the window preview thread:"),
        ("Tidak dapat membuat thread preview monitor:", "Could not create the monitor preview thread:"),
        ("Ukuran buffer preview terlalu besar.", "The preview buffer is too large."),
        ("Buffer frame preview tidak valid.", "The preview frame buffer is invalid."),
        ("Area preview berada di luar frame monitor.", "The preview region is outside the monitor frame."),
        ("Tidak dapat membaca frame preview native.", "Could not read the native preview frame:"),
        ("gagal membuat thread recorder", "failed to create the recorder thread"),
        ("Tidak dapat membuat thread audio mixer native:", "Could not create the native audio mixer thread:"),
        ("Thread audio mixer berhenti secara tidak terduga.", "The audio mixer thread stopped unexpectedly."),
        ("Encoder native sudah ditutup.", "The native encoder has already been closed."),
        ("Gagal mengirim audio PCM ke encoder:", "Failed to send PCM audio to the encoder:"),
        ("Encoder gagal membuat MP4:", "The encoder failed to create the MP4 file:"),
        ("Gagal mengirim frame Direct3D ke encoder:", "Failed to send the Direct3D frame to the encoder:"),
        ("Sumber capture ditutup sebelum perekaman selesai.", "The capture source closed before recording finished."),
        ("Buffer frame tidak valid:", "The frame buffer is invalid:"),
        ("Area rekam berada di luar frame monitor.", "The recording region is outside the monitor frame."),
        ("Tidak dapat membaca frame BGRA dari Direct3D.", "Could not read the BGRA frame from Direct3D."),
        ("Gagal mengirim frame hasil crop ke encoder:", "Failed to send the cropped frame to the encoder:"),
        ("Gagal finalisasi MP4 native:", "Failed to finalize the native MP4 file:"),
        ("Pilihan resolusi keluaran tidak dikenal.", "The selected output resolution is not recognized."),
        ("Resolusi sumber capture terlalu kecil.", "The capture source resolution is too small."),
        ("Area capture berada di luar batas monitor. Pilih area kembali.", "The capture region is outside the monitor bounds. Select the region again."),
        ("Tidak bisa membuat folder output:", "Could not create the output folder:"),
        ("Capture mikrofon gagal:", "Microphone capture failed:"),
        ("Capture suara sistem gagal:", "System audio capture failed:"),
        ("Tidak dapat membuka monitor utama:", "Could not open the primary monitor:"),
        ("Perekaman native gagal dimulai:", "Native recording could not be started:"),
        ("Sesi Windows Graphics Capture berhenti sebelum tombol Stop ditekan.", "The Windows Graphics Capture session stopped before Stop was pressed."),
        ("Thread capture mikrofon berhenti.", "The microphone capture thread stopped."),
        ("Thread capture suara sistem berhenti.", "The system audio capture thread stopped."),
        ("Status pause recorder rusak.", "The recorder pause state is corrupted."),
        ("Encoder tidak menghasilkan file MP4.", "The encoder did not produce an MP4 file."),
        ("Jendela target tidak valid. Pilih ulang jendela yang ingin direkam.", "The target window is invalid. Select the window to record again."),
        ("Pilihan encoder tidak dikenal.", "The selected encoder is not recognized."),
        ("Perekaman native Kaptur hanya tersedia pada Windows 10/11.", "Kaptur native recording is only available on Windows 10/11."),
        ("Perekaman Windows tidak tersedia.", "Windows recording is unavailable."),

        // Settings, files, thumbnails, and duration metadata.
        ("Tidak dapat memproses durasi rekaman:", "Could not process the recording duration:"),
        ("Folder pengaturan Kaptur tidak valid.", "The Kaptur settings folder is invalid."),
        ("Gagal membuat folder pengaturan:", "Failed to create the settings folder:"),
        ("Gagal menyusun pengaturan audio:", "Failed to serialize the audio settings:"),
        ("Gagal menyimpan pengaturan audio:", "Failed to save the audio settings:"),
        ("Pemilih folder hanya tersedia pada Windows.", "The folder picker is only available on Windows."),
        ("Gagal membuka Explorer:", "Failed to open File Explorer:"),
        ("Gagal membuka pengelola berkas:", "Failed to open the file manager:"),
        ("Inisialisasi COM untuk thumbnail gagal:", "COM initialization for the thumbnail failed:"),
        ("Windows Shell tidak dapat membuka video untuk thumbnail:", "Windows Shell could not open the video for its thumbnail:"),
        ("Windows tidak dapat mengekstrak frame video:", "Windows could not extract a video frame:"),
        ("Windows mengembalikan bitmap thumbnail dengan ukuran tidak valid.", "Windows returned a thumbnail bitmap with invalid dimensions."),
        ("Ukuran bitmap thumbnail terlalu besar.", "The thumbnail bitmap is too large."),
        ("Tidak dapat membuat device context untuk thumbnail.", "Could not create a device context for the thumbnail."),
        ("Windows gagal membaca seluruh pixel thumbnail.", "Windows could not read all thumbnail pixels."),
        ("Buffer pixel thumbnail tidak valid.", "The thumbnail pixel buffer is invalid."),
        ("Ekstraksi thumbnail video native hanya tersedia pada Windows.", "Native video thumbnail extraction is only available on Windows."),
        ("Tidak dapat membuka file video:", "Could not open the video file:"),
        ("Struktur MP4 tidak valid.", "The MP4 structure is invalid."),
        ("Atom MP4 internal tidak valid.", "An internal MP4 atom is invalid."),
        ("Timescale MP4 tidak valid.", "The MP4 timescale is invalid."),
        ("Metadata durasi mvhd tidak ditemukan di MP4.", "The MP4 mvhd duration metadata was not found."),
        ("Durasi native hanya tersedia untuk MP4. Rekaman MKV lama tidak dapat dibaca tanpa demuxer tambahan.", "Native duration parsing is only available for MP4. Older MKV recordings cannot be read without an additional demuxer."),
    ];

    let mut translated = value.to_owned();
    for (source, target) in PREFIXES {
        if value.starts_with(*source) {
            translated = format!("{}{}", *target, &value[source.len()..]);
            break;
        }
    }

    const FRAGMENTS: &[(&str, &str)] = &[
        (" bukan UTF-16 valid:", " is not valid UTF-16:"),
        (" byte, seharusnya ", " bytes; expected "),
        (" tidak dapat didaftarkan", " could not be registered"),
        (" berhenti sebelum waktunya", " stopped unexpectedly"),
        ("Periksa target dan sesi Windows.", "Check the target and Windows session."),
        ("Mulai/berhenti", "Start/stop"),
        ("Jeda/lanjutkan", "Pause/resume"),
    ];
    for (source, target) in FRAGMENTS {
        translated = translated.replace(*source, *target);
    }

    // Nested errors retain their diagnostic detail while each known app
    // message in the chain is translated recursively.
    if let Some((label, detail)) = translated.split_once(": ") {
        let translated_detail = translate_message_line(detail);
        if translated_detail != detail {
            return format!("{label}: {translated_detail}");
        }
    }

    translated
}

#[cfg(test)]
mod tests {
    use super::text;

    #[test]
    fn preserves_indonesian_and_translates_known_labels() {
        assert_eq!(text("id", "Rekam"), "Rekam");
        assert_eq!(text("en", "Rekam"), "Record");
        assert_eq!(text("en", "Belum ada rekaman"), "No recordings yet");
        assert_eq!(text("en", "Layar utama"), "Primary display");
        assert_eq!(text("en", "Campuran · 1 track"), "Mixed · 1 track");
        assert_eq!(text("en", "Mikrofon + suara sistem (AAC, campuran)"), "Microphone + system audio (AAC, mixed)");
        assert_eq!(text("en", "Ubah di pengaturan"), "Change in settings");
        assert_eq!(text("en", "Buka folder"), "Open folder");
        assert_eq!(text("en", "Monitor mikrofon"), "Microphone monitor");
        assert_eq!(text("en", "Perangkat tidak tersedia"), "Device unavailable");
        assert_eq!(
            text("en", "Gunakan {tanggal} dan {jam} sebagai placeholder. Ekstensi ditambahkan otomatis."),
            "Use {date} and {time} as placeholders. The file extension is added automatically."
        );
        assert_eq!(
            super::message("en", "Tidak dapat memulai enumerasi perangkat audio: test"),
            "Could not start audio device enumeration: test"
        );
        assert_eq!(
            super::message("id", "Tidak dapat memulai enumerasi perangkat audio: test"),
            "Tidak dapat memulai enumerasi perangkat audio: test"
        );
        assert_eq!(
            super::message(
                "en",
                "Capture mikrofon gagal: Gagal menyiapkan capture WASAPI: device error\nThread capture mikrofon berhenti."
            ),
            "Microphone capture failed: Failed to prepare WASAPI capture: device error\nThe microphone capture thread stopped."
        );
        assert_eq!(
            super::message("en", "Pintasan global Mulai/berhenti tidak dapat didaftarkan (Windows error 5)."),
            "Global shortcut Start/stop could not be registered (Windows error 5)."
        );
        assert_eq!(text("en", "Unmapped"), "Unmapped");
    }
}
