use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
#[cfg(windows)]
use std::thread;
use std::thread::JoinHandle;
#[cfg(windows)]
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioDevice {
    Microphone { endpoint_id: Option<String> },
    SystemLoopback { endpoint_id: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioEndpoint {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct AudioDeviceLists {
    pub microphones: Vec<AudioEndpoint>,
    pub outputs: Vec<AudioEndpoint>,
}

pub fn enumerate_devices() -> Result<AudioDeviceLists, String> {
    #[cfg(windows)]
    {
        thread::Builder::new()
            .name("kaptur-audio-devices".into())
            .spawn(enumerate_devices_worker)
            .map_err(|error| format!("Tidak dapat memulai enumerasi perangkat audio: {error}"))?
            .join()
            .map_err(|_| "Thread enumerasi perangkat audio berhenti.".to_string())?
    }
    #[cfg(not(windows))]
    {
        Err("Enumerasi perangkat audio hanya tersedia di Windows.".into())
    }
}

pub struct AudioCapture {
    stop: Arc<AtomicBool>,
    peak: Arc<AtomicU32>,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl AudioCapture {
    pub fn start_wav(
        device: AudioDevice,
        path: PathBuf,
        gain_db: f32,
        muted: bool,
    ) -> Result<Self, String> {
        Self::start(device, Some(path), gain_db, muted)
    }

    pub fn start_monitor(device: AudioDevice) -> Result<Self, String> {
        Self::start_with_output(device, None, 0.0, false, None, None)
    }

    /// Starts WASAPI capture and streams signed 16-bit, 48 kHz stereo PCM
    /// packets to the native Media Foundation recorder. The bounded channel
    /// absorbs short scheduling delays without allowing unbounded latency.
    pub fn start_pcm(
        device: AudioDevice,
        gain_db: f32,
    ) -> Result<(Self, mpsc::Receiver<Vec<u8>>), String> {
        // Buffer short scheduler/encoder stalls instead of silently dropping
        // audio packets (which is heard as clicks or crackles in the recording).
        let (sender, receiver) = mpsc::sync_channel(256);
        let capture = Self::start_with_output(device, None, gain_db, false, Some(sender), None)?;
        Ok((capture, receiver))
    }

    /// Same as `start_pcm`, but drops audio packets while the recorder is paused.
    pub fn start_pcm_with_pause_flag(
        device: AudioDevice,
        gain_db: f32,
        paused: Arc<AtomicBool>,
    ) -> Result<(Self, mpsc::Receiver<Vec<u8>>), String> {
        // Buffer short scheduler/encoder stalls instead of silently dropping
        // audio packets (which is heard as clicks or crackles in the recording).
        let (sender, receiver) = mpsc::sync_channel(256);
        let capture = Self::start_with_output(device, None, gain_db, false, Some(sender), Some(paused))?;
        Ok((capture, receiver))
    }

    fn start(
        device: AudioDevice,
        path: Option<PathBuf>,
        gain_db: f32,
        muted: bool,
    ) -> Result<Self, String> {
        Self::start_with_output(device, path, gain_db, muted, None, None)
    }

    fn start_with_output(
        device: AudioDevice,
        path: Option<PathBuf>,
        gain_db: f32,
        muted: bool,
        pcm_sender: Option<mpsc::SyncSender<Vec<u8>>>,
        pcm_pause_flag: Option<Arc<AtomicBool>>,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        {
            let stop = Arc::new(AtomicBool::new(false));
            let peak = Arc::new(AtomicU32::new(0));
            let worker_stop = Arc::clone(&stop);
            let worker_peak = Arc::clone(&peak);
            let (ready_tx, ready_rx) = mpsc::sync_channel(0);
            let worker = thread::Builder::new()
                .name("kaptur-wasapi-audio".into())
                .spawn(move || {
                    capture_worker(
                        device,
                        path,
                        gain_db,
                        muted,
                        worker_stop,
                        worker_peak,
                        ready_tx,
                        pcm_sender,
                        pcm_pause_flag,
                    )
                })
                .map_err(|error| format!("Tidak dapat memulai thread capture audio: {error}"))?;

            match ready_rx.recv() {
                Ok(Ok(())) => Ok(Self {
                    stop,
                    peak,
                    worker: Some(worker),
                }),
                Ok(Err(error)) => {
                    let _ = worker.join();
                    Err(error)
                }
                Err(error) => {
                    let _ = worker.join();
                    Err(format!(
                        "Thread capture audio berhenti saat inisialisasi: {error}"
                    ))
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (device, path, gain_db, muted, pcm_sender, pcm_pause_flag);
            Err("Capture audio WASAPI hanya tersedia di Windows.".into())
        }
    }

    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Ordering::Relaxed))
    }

    pub fn is_finished(&self) -> bool {
        self.worker
            .as_ref()
            .map(JoinHandle::is_finished)
            .unwrap_or(true)
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| "Thread capture audio berhenti secara tidak terduga.".to_string())??;
        }
        Ok(())
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(windows)]
struct ComApartment;

#[cfg(windows)]
impl Drop for ComApartment {
    fn drop(&mut self) {
        use windows::Win32::System::Com::CoUninitialize;

        unsafe { CoUninitialize() };
    }
}

#[cfg(windows)]
fn enumerate_devices_worker() -> Result<AudioDeviceLists, String> {
    use windows::Win32::Media::Audio::{
        eCapture, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(|error| format!("Gagal menginisialisasi COM untuk audio: {error}"))?;
    let _com = ComApartment;
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|error| format!("Gagal membuat enumerator audio: {error}"))?;
    Ok(AudioDeviceLists {
        microphones: enumerate_flow(&enumerator, eCapture)?,
        outputs: enumerate_flow(&enumerator, eRender)?,
    })
}

#[cfg(windows)]
fn enumerate_flow(
    enumerator: &windows::Win32::Media::Audio::IMMDeviceEnumerator,
    flow: windows::Win32::Media::Audio::EDataFlow,
) -> Result<Vec<AudioEndpoint>, String> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::DEVICE_STATE_ACTIVE;
    use windows::Win32::System::Com::{
        CoTaskMemFree,
        StructuredStorage::{PropVariantClear, PropVariantToString},
        STGM_READ,
    };

    let collection = unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }
        .map_err(|error| format!("Gagal membaca daftar perangkat audio: {error}"))?;
    let count = unsafe { collection.GetCount() }
        .map_err(|error| format!("Gagal menghitung perangkat audio: {error}"))?;
    let mut endpoints: Vec<AudioEndpoint> = Vec::with_capacity(count as usize);
    for index in 0..count {
        let endpoint = unsafe { collection.Item(index) }
            .map_err(|error| format!("Gagal membuka perangkat audio #{index}: {error}"))?;
        let wide_id = unsafe { endpoint.GetId() }
            .map_err(|error| format!("Gagal membaca ID perangkat audio #{index}: {error}"))?;
        let id_result = unsafe { wide_id.to_string() }
            .map_err(|error| format!("ID perangkat audio #{index} bukan UTF-16 valid: {error}"));
        unsafe { CoTaskMemFree(Some(wide_id.as_ptr().cast())) };
        let id = id_result?;

        let store = unsafe { endpoint.OpenPropertyStore(STGM_READ) }
            .map_err(|error| format!("Gagal membaca nama perangkat audio #{index}: {error}"))?;
        let mut property = unsafe { store.GetValue(&PKEY_Device_FriendlyName) }
            .map_err(|error| format!("Gagal membaca nama perangkat audio #{index}: {error}"))?;
        let mut name_buffer = [0_u16; 512];
        let name_result = unsafe { PropVariantToString(&property, &mut name_buffer) }
            .map_err(|error| format!("Gagal mengonversi nama perangkat audio #{index}: {error}"));
        let clear_result = unsafe { PropVariantClear(&mut property) };
        clear_result.map_err(|error| {
            format!("Gagal membersihkan nama perangkat audio #{index}: {error}")
        })?;
        name_result?;
        let name_length = name_buffer
            .iter()
            .position(|character| *character == 0)
            .unwrap_or(name_buffer.len());
        endpoints.push(AudioEndpoint {
            id,
            name: String::from_utf16_lossy(&name_buffer[..name_length]),
        });
    }
    Ok(endpoints)
}

#[cfg(windows)]
fn capture_worker(
    device: AudioDevice,
    path: Option<PathBuf>,
    gain_db: f32,
    muted: bool,
    stop: Arc<AtomicBool>,
    peak: Arc<AtomicU32>,
    ready: mpsc::SyncSender<Result<(), String>>,
    pcm_sender: Option<mpsc::SyncSender<Vec<u8>>>,
    pcm_pause_flag: Option<Arc<AtomicBool>>,
) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
        AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    fn setup_error(error: impl std::fmt::Display) -> String {
        format!("Gagal menyiapkan capture WASAPI: {error}")
    }

    if let Err(error) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
        let error = setup_error(error);
        let _ = ready.send(Err(error.clone()));
        return Err(error);
    }
    let com = ComApartment;
    // Give the closure's success type explicitly. Without this, the Windows
    // bindings can leave the tuple's COM interface types ambiguous during
    // inference on some Rust/toolchain combinations.
    let setup: Result<(IAudioClient, IAudioCaptureClient), String> = (|| {

        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(setup_error)?;
            let (loopback, endpoint_id) = match device {
                AudioDevice::Microphone { endpoint_id } => (false, endpoint_id),
                AudioDevice::SystemLoopback { endpoint_id } => (true, endpoint_id),
            };
            let flow = if loopback { eRender } else { eCapture };
            let endpoint = if let Some(endpoint_id) = endpoint_id {
                let wide_id = endpoint_id
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect::<Vec<_>>();
                enumerator
                    .GetDevice(PCWSTR(wide_id.as_ptr()))
                    .map_err(setup_error)?
            } else {
                enumerator
                    .GetDefaultAudioEndpoint(flow, eConsole)
                    .map_err(setup_error)?
            };
            let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None).map_err(setup_error)?;
            let format = WAVEFORMATEX {
                wFormatTag: 3,
                nChannels: 2,
                nSamplesPerSec: 48_000,
                nAvgBytesPerSec: 48_000 * 2 * 4,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            let mut flags =
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            if loopback {
                flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
            }
            client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 5_000_000, 0, &format, None)
                .map_err(setup_error)?;
            let capture: IAudioCaptureClient = client.GetService().map_err(setup_error)?;
            client.Start().map_err(setup_error)?;
            Ok((client, capture))
        }
    })();
    let (client, capture) = match setup {
        Ok(stream) => stream,
        Err(error) => {
            let _ = ready.send(Err(error.clone()));
            drop(com);
            return Err(error);
        }
    };

    let mut file: Option<File> = match path {
        Some(path) => {
            let mut file = match File::create(&path) {
                Ok(file) => file,
                Err(error) => {
                    let _ = unsafe { client.Stop() };
                    let error =
                        format!("Tidak dapat membuat file audio {}: {error}", path.display());
                    let _ = ready.send(Err(error.clone()));
                    drop((capture, client, com));
                    return Err(error);
                }
            };
            if let Err(error) = write_wav_header(&mut file, 0) {
                let _ = unsafe { client.Stop() };
                let error = format!("Tidak dapat menulis header WAV: {error}");
                let _ = ready.send(Err(error.clone()));
                drop((file, capture, client, com));
                return Err(error);
            }
            Some(file)
        }
        None => None,
    };
    if let Err(error) = ready.send(Ok(())) {
        let _ = unsafe { client.Stop() };
        drop((file, capture, client, com));
        return Err(format!("Recorder tidak menerima capture audio: {error}"));
    }

    let gain = 10.0_f32.powf(gain_db.clamp(-30.0, 12.0) / 20.0);
    let capture_result = capture_loop(
        &capture,
        &mut file,
        pcm_sender.as_ref(),
        pcm_pause_flag.as_deref(),
        &stop,
        &peak,
        gain,
        muted,
    );
    let stop_result = unsafe { client.Stop() }
        .map_err(|error| format!("Gagal menghentikan stream audio: {error}"));
    let finalize_result = file.as_mut().map(finalize_wav).unwrap_or(Ok(()));
    drop((capture, client, com));
    capture_result.and(stop_result).and(finalize_result)
}

#[cfg(any(windows, test))]
#[inline]
fn soft_limit_audio_sample(sample: f32) -> f32 {
    // Smoothly compress peaks above -0.9 dBFS instead of hard-clipping them.
    // This prevents distortion when input gain is raised or two sources peak.
    const KNEE: f32 = 0.90;
    const CEILING: f32 = 0.985;
    if !sample.is_finite() {
        return 0.0;
    }
    let magnitude = sample.abs();
    if magnitude <= KNEE {
        return sample;
    }
    let range = CEILING - KNEE;
    let limited = KNEE + range * (1.0 - (-((magnitude - KNEE) / range)).exp());
    sample.signum() * limited.min(CEILING)
}

fn capture_loop(
    capture: &windows::Win32::Media::Audio::IAudioCaptureClient,
    file: &mut Option<File>,
    pcm_sender: Option<&mpsc::SyncSender<Vec<u8>>>,
    pcm_pause_flag: Option<&AtomicBool>,
    stop: &AtomicBool,
    peak: &AtomicU32,
    gain: f32,
    muted: bool,
) -> Result<(), String> {
    const BYTES_PER_FRAME: usize = 8;
    const SILENT: u32 = 2;
    let mut data_bytes = 0_u64;
    let mut silence: Vec<u8> = Vec::new();

    while !stop.load(Ordering::Acquire) {
        let packet_frames = unsafe {
            capture
                .GetNextPacketSize()
                .map_err(|error| format!("Gagal membaca packet size WASAPI: {error}"))?
        };
        if packet_frames == 0 {
            thread::sleep(Duration::from_millis(4));
            continue;
        }

        let mut data: *mut u8 = std::ptr::null_mut();
        let mut frames = 0_u32;
        let mut flags = 0_u32;
        unsafe {
            capture
                .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                .map_err(|error| format!("Gagal membaca buffer WASAPI: {error}"))?;
        }
        let packet_bytes = (frames as usize)
            .checked_mul(BYTES_PER_FRAME)
            .ok_or_else(|| "Ukuran packet audio melebihi batas.".to_string())?;
        let pause_pcm = pcm_pause_flag
            .map(|paused| paused.load(Ordering::Acquire))
            .unwrap_or(false);
        // Prepare output while the WASAPI buffer is borrowed, but enqueue it
        // only after ReleaseBuffer. A bounded queue absorbs short stalls and
        // send() preserves packet order instead of silently dropping audio.
        let write_result: Result<Option<Vec<u8>>, String> = (|| {
            if muted || flags & SILENT != 0 {
                if let Some(file) = file.as_mut() {
                    silence.resize(packet_bytes, 0);
                    file.write_all(&silence)
                        .map_err(|error| format!("Gagal menulis audio WAV: {error}"))?;
                }
                let pcm_silence = if !pause_pcm && pcm_sender.is_some() {
                    Some(vec![0_u8; frames as usize * 2 * 2])
                } else {
                    None
                };
                Ok(pcm_silence)
            } else if data.is_null() {
                Err("WASAPI mengembalikan buffer audio kosong.".into())
            } else {
                let samples =
                    unsafe { std::slice::from_raw_parts(data.cast::<f32>(), packet_bytes / 4) };
                let mut packet_peak = 0.0_f32;
                let mut wav_output: Option<Vec<u8>> =
                    file.as_ref().map(|_| Vec::with_capacity(packet_bytes));
                let mut pcm_output: Option<Vec<u8>> =
                    pcm_sender.map(|_| Vec::with_capacity(frames as usize * 4));
                for sample in samples {
                    let adjusted = soft_limit_audio_sample(*sample * gain);
                    packet_peak = packet_peak.max(adjusted.abs());
                    if let Some(output) = wav_output.as_mut() {
                        output.extend_from_slice(&adjusted.to_le_bytes());
                    }
                    if let Some(output) = pcm_output.as_mut() {
                        let pcm = (adjusted * i16::MAX as f32).round() as i16;
                        output.extend_from_slice(&pcm.to_le_bytes());
                    }
                }
                peak.fetch_max(packet_peak.to_bits(), Ordering::Relaxed);
                if let (Some(file), Some(output)) = (file.as_mut(), wav_output) {
                    file.write_all(&output)
                        .map_err(|error| format!("Gagal menulis audio WAV: {error}"))?;
                }
                Ok(if pause_pcm { None } else { pcm_output })
            }
        })();
        let release_result = unsafe { capture.ReleaseBuffer(frames) }
            .map_err(|error| format!("Gagal melepas buffer WASAPI: {error}"));
        let pcm_output = write_result?;
        release_result?;
        if let (Some(sender), Some(output)) = (pcm_sender, pcm_output) {
            sender.send(output).map_err(|error| {
                format!("Antrean audio recorder terputus: {error}")
            })?;
        }
        if file.is_some() {
            data_bytes = data_bytes.saturating_add(packet_bytes as u64);
            if data_bytes > u64::from(u32::MAX - 36) {
                return Err("File WAV melebihi batas ukuran RIFF 4 GiB.".into());
            }
        }
    }
    Ok(())
}

fn write_wav_header(file: &mut File, data_size: u32) -> std::io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    file.write_all(b"RIFF")?;
    file.write_all(&(36_u32.saturating_add(data_size)).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16_u32.to_le_bytes())?;
    file.write_all(&3_u16.to_le_bytes())?;
    file.write_all(&2_u16.to_le_bytes())?;
    file.write_all(&48_000_u32.to_le_bytes())?;
    file.write_all(&384_000_u32.to_le_bytes())?;
    file.write_all(&8_u16.to_le_bytes())?;
    file.write_all(&32_u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data_size.to_le_bytes())
}

fn finalize_wav(file: &mut File) -> Result<(), String> {
    let file_size = file
        .metadata()
        .map_err(|error| format!("Gagal membaca ukuran WAV: {error}"))?
        .len();
    let data_size = file_size
        .checked_sub(44)
        .and_then(|size| u32::try_from(size).ok())
        .ok_or_else(|| "Ukuran file WAV tidak valid.".to_string())?;
    write_wav_header(file, data_size)
        .map_err(|error| format!("Gagal menyelesaikan header WAV: {error}"))
}


#[cfg(test)]
mod audio_limiter_tests {
    use super::soft_limit_audio_sample;

    #[test]
    fn limiter_leaves_normal_levels_unchanged() {
        for sample in [-0.8_f32, -0.5, 0.0, 0.5, 0.8] {
            assert!((soft_limit_audio_sample(sample) - sample).abs() < 1e-6);
        }
    }

    #[test]
    fn limiter_bounds_hot_inputs_without_hard_clipping() {
        let values = [0.90_f32, 0.95, 1.0, 1.5, 2.0, 4.0];
        let limited: Vec<f32> = values.iter().copied().map(soft_limit_audio_sample).collect();
        assert!(limited.iter().all(|value| value.is_finite() && *value <= 1.0));
        assert!(limited.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(limited[2] < 1.0);
        assert!(soft_limit_audio_sample(-2.0) >= -1.0);
        assert_eq!(soft_limit_audio_sample(f32::NAN), 0.0);
    }
}
