//! MP4 writer on top of the Media Foundation sink writer.
//!
//! The WinRT transcoder used by `windows-capture` cannot select a rate-control
//! mode, so the hardware/software H.264 encoder falls back to constant bitrate.
//! That spends the full bitrate on a static page, skips frames while scrolling
//! and writes a Baseline-class stream. The sink writer accepts codec
//! properties, which lets us ask for peak-constrained VBR around the user's
//! bitrate, the High profile and BT.709 colour. (Pure "quality" rate control
//! is not used by default: most hardware encoders ignore its bitrate cap and
//! write 60+ Mbps for game footage.)

use std::path::Path;

use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::Media::MediaFoundation::*;

#[derive(Clone, Copy, Debug)]
pub struct SinkVideo {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Upper bound for the video bitrate, in bits per second.
    pub max_bitrate_bps: u32,
    pub hevc: bool,
    /// Constant bitrate instead of peak-constrained VBR.
    pub cbr: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RateMode {
    /// Peak-constrained VBR: average = the user's bitrate, peaks up to 1.5x.
    /// File size stays predictable (bitrate x duration) on every encoder.
    PeakVbr,
    /// Constant bitrate; last resort for encoders without VBR support.
    Cbr,
    /// Constant quality. Many hardware MFTs (NVENC/AMF/QSV) IGNORE the max
    /// bitrate in this mode, which produced ~500 MB per minute. Only used
    /// when the environment variable KAPTUR_QUALITY_MODE is set.
    Quality,
}

pub struct SinkEncoder {
    writer: IMFSinkWriter,
    video_stream: u32,
    audio_stream: Option<u32>,
    frame_duration: i64,
    first_timestamp: Option<i64>,
    last_video_timestamp: i64,
    audio_samples_sent: u64,
    /// Encoder control interface, used to force an IDR keyframe periodically.
    codec: Option<ICodecAPI>,
    frames_written: u64,
    /// Force a keyframe every this many frames (2 s of video).
    gop_frames: u64,
    finished: bool,
}

// The sink writer is a free-threaded COM object. Access is serialised by the
// `Mutex` that wraps every encoder in the recorder.
unsafe impl Send for SinkEncoder {}

/// Quality level (0-100) derived from the bitrate the user picked. The user's
/// bitrate stays a ceiling, so a higher preset means both a higher quality
/// target and more headroom for busy scenes.
pub fn quality_for(video: &SinkVideo) -> u32 {
    let pixels_per_second = video.width as f64 * video.height as f64 * video.fps.max(1) as f64;
    let bits_per_pixel = video.max_bitrate_bps as f64 / pixels_per_second.max(1.0);
    if bits_per_pixel >= 0.14 {
        78
    } else if bits_per_pixel >= 0.09 {
        70
    } else if bits_per_pixel >= 0.06 {
        62
    } else {
        55
    }
}

/// The Microsoft AAC encoder only accepts 96, 128, 160 or 192 kbps (stereo).
fn aac_bytes_per_second(bitrate_bps: u32) -> u32 {
    let kbps = bitrate_bps / 1000;
    let supported = [96u32, 128, 160, 192];
    let nearest = supported
        .iter()
        .copied()
        .min_by_key(|candidate| candidate.abs_diff(kbps))
        .unwrap_or(192);
    nearest * 1000 / 8
}

impl SinkEncoder {
    pub fn new(path: &Path, video: SinkVideo, audio_bitrate_bps: Option<u32>) -> Result<Self, String> {
        let mut last_error = String::new();
        let modes: &[RateMode] = if std::env::var_os("KAPTUR_QUALITY_MODE").is_some() {
            &[RateMode::Quality, RateMode::PeakVbr, RateMode::Cbr]
        } else if video.cbr || std::env::var_os("KAPTUR_CBR").is_some() {
            // Constant bitrate: the file always uses the chosen bitrate, even
            // on encoders whose VBR undershoots it.
            &[RateMode::Cbr, RateMode::PeakVbr]
        } else {
            &[RateMode::PeakVbr, RateMode::Cbr]
        };
        for &mode in modes {
            match Self::try_new(path, video, audio_bitrate_bps, mode) {
                Ok(encoder) => return Ok(encoder),
                Err(error) => {
                    last_error = format!("{mode:?}: {error}");
                    let _ = std::fs::remove_file(path);
                    unsafe {
                        let _ = MFShutdown();
                    }
                }
            }
        }
        Err(last_error)
    }

    fn try_new(path: &Path, video: SinkVideo, audio_bitrate_bps: Option<u32>, mode: RateMode) -> Result<Self, String> {
        let fail = |what: &str| {
            let what = what.to_owned();
            move |error: windows::core::Error| format!("{what}: {error}")
        };
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(fail("MFStartup"))?;

            let mut writer_attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut writer_attributes, 4).map_err(fail("MFCreateAttributes"))?;
            let writer_attributes = writer_attributes.ok_or("MFCreateAttributes tidak mengembalikan atribut")?;
            writer_attributes
                .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
                .map_err(fail("hardware transforms"))?;
            writer_attributes
                .SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)
                .map_err(fail("disable throttling"))?;
            // Do not let the encoder hold frames back for look-ahead.
            let _ = writer_attributes.SetUINT32(&MF_LOW_LATENCY, 1);

            let url = HSTRING::from(path.as_os_str());
            let writer = MFCreateSinkWriterFromURL(&url, None::<&IMFByteStream>, &writer_attributes)
                .map_err(fail("MFCreateSinkWriterFromURL"))?;

            // ---- Video: encoded output type -------------------------------
            let output = MFCreateMediaType().map_err(fail("MFCreateMediaType"))?;
            output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(fail("major"))?;
            output
                .SetGUID(&MF_MT_SUBTYPE, if video.hevc { &MFVideoFormat_HEVC } else { &MFVideoFormat_H264 })
                .map_err(fail("subtype"))?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, video.max_bitrate_bps).map_err(fail("bitrate"))?;
            output
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(fail("interlace"))?;
            set_pair(&output, &MF_MT_FRAME_SIZE, video.width, video.height).map_err(fail("frame size"))?;
            set_pair(&output, &MF_MT_FRAME_RATE, video.fps.max(1), 1).map_err(fail("frame rate"))?;
            set_pair(&output, &MF_MT_PIXEL_ASPECT_RATIO, 1, 1).map_err(fail("pixel aspect"))?;
            // High profile (CABAC, 8x8 transform) for H.264, Main for HEVC.
            output
                .SetUINT32(&MF_MT_MPEG2_PROFILE, if video.hevc { 1 } else { 100 })
                .map_err(fail("profile"))?;
            // Keyframe at least every 2 s so the file stays seekable and cheap to decode.
            let _ = output.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, video.fps.max(1) * 2);
            set_bt709(&output)?;
            let video_stream = writer.AddStream(&output).map_err(fail("AddStream video"))?;

            // ---- Video: raw input type (BGRA, bottom-up by MF convention) --
            let input = MFCreateMediaType().map_err(fail("MFCreateMediaType input"))?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(fail("input major"))?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(fail("input subtype"))?;
            input
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(fail("input interlace"))?;
            set_pair(&input, &MF_MT_FRAME_SIZE, video.width, video.height).map_err(fail("input size"))?;
            set_pair(&input, &MF_MT_FRAME_RATE, video.fps.max(1), 1).map_err(fail("input rate"))?;
            set_pair(&input, &MF_MT_PIXEL_ASPECT_RATIO, 1, 1).map_err(fail("input aspect"))?;
            set_bt709(&input)?;

            let mut codec_attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut codec_attributes, 8).map_err(fail("codec attributes"))?;
            let codec_attributes = codec_attributes.ok_or("MFCreateAttributes tidak mengembalikan atribut")?;
            match mode {
                RateMode::Quality => {
                    codec_attributes
                        .SetUINT32(&CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_Quality.0 as u32)
                        .map_err(fail("rate control"))?;
                    codec_attributes
                        .SetUINT32(&CODECAPI_AVEncCommonQuality, quality_for(&video))
                        .map_err(fail("quality"))?;
                    codec_attributes
                        .SetUINT32(&CODECAPI_AVEncCommonMaxBitRate, video.max_bitrate_bps)
                        .map_err(fail("max bitrate"))?;
                }
                RateMode::PeakVbr => {
                    codec_attributes
                        .SetUINT32(
                            &CODECAPI_AVEncCommonRateControlMode,
                            eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32,
                        )
                        .map_err(fail("rate control"))?;
                    codec_attributes
                        .SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, video.max_bitrate_bps)
                        .map_err(fail("mean bitrate"))?;
                    codec_attributes
                        .SetUINT32(
                            &CODECAPI_AVEncCommonMaxBitRate,
                            (video.max_bitrate_bps as f64 * 1.5) as u32,
                        )
                        .map_err(fail("max bitrate"))?;
                }
                RateMode::Cbr => {
                    codec_attributes
                        .SetUINT32(
                            &CODECAPI_AVEncCommonRateControlMode,
                            eAVEncCommonRateControlMode_CBR.0 as u32,
                        )
                        .map_err(fail("rate control"))?;
                    codec_attributes
                        .SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, video.max_bitrate_bps)
                        .map_err(fail("mean bitrate"))?;
                }
            }
            // Optional tuning: keyframe every 2 s, no look-ahead delay. Not all
            // encoders accept every property, so failures here are ignored.
            let _ = codec_attributes.SetUINT32(&CODECAPI_AVEncMPVGOPSize, video.fps.max(1) * 2);
            let _ = codec_attributes.SetUINT32(&CODECAPI_AVLowLatencyMode, 1);
            writer
                .SetInputMediaType(video_stream, &input, &codec_attributes)
                .map_err(fail("SetInputMediaType video"))?;

            // ---- Audio: AAC from 48 kHz 16-bit stereo PCM ------------------
            let audio_stream = if let Some(bitrate) = audio_bitrate_bps {
                let aac = MFCreateMediaType().map_err(fail("audio type"))?;
                aac.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(fail("audio major"))?;
                aac.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC).map_err(fail("audio subtype"))?;
                aac.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(fail("audio bits"))?;
                aac.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000).map_err(fail("audio rate"))?;
                aac.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(fail("audio channels"))?;
                aac.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, aac_bytes_per_second(bitrate))
                    .map_err(fail("audio bytes/s"))?;
                aac.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 1).map_err(fail("audio align"))?;
                aac.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29).map_err(fail("aac level"))?;
                let index = writer.AddStream(&aac).map_err(fail("AddStream audio"))?;

                let pcm = MFCreateMediaType().map_err(fail("pcm type"))?;
                pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(fail("pcm major"))?;
                pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).map_err(fail("pcm subtype"))?;
                pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(fail("pcm bits"))?;
                pcm.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000).map_err(fail("pcm rate"))?;
                pcm.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(fail("pcm channels"))?;
                pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4).map_err(fail("pcm align"))?;
                pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 48_000 * 4).map_err(fail("pcm bytes/s"))?;
                writer
                    .SetInputMediaType(index, &pcm, None::<&IMFAttributes>)
                    .map_err(fail("SetInputMediaType audio"))?;
                Some(index)
            } else {
                None
            };

            writer.BeginWriting().map_err(fail("BeginWriting"))?;
            let codec = codec_api(&writer, video_stream);

            Ok(Self {
                writer,
                video_stream,
                audio_stream,
                frame_duration: 10_000_000 / video.fps.max(1) as i64,
                first_timestamp: None,
                last_video_timestamp: -1,
                audio_samples_sent: 0,
                codec,
                frames_written: 0,
                gop_frames: video.fps.max(1) as u64 * 2,
                finished: false,
            })
        }
    }

    /// `bgra_bottom_up` is a full frame, bottom row first. `timestamp` is the
    /// capture clock in 100 ns units; the first frame defines time zero.
    pub fn send_frame_buffer(&mut self, bgra_bottom_up: &[u8], timestamp: i64) -> Result<(), String> {
        let first = *self.first_timestamp.get_or_insert(timestamp);
        let relative = (timestamp - first).max(0);
        // Encoders reject out-of-order samples; drop duplicates and stragglers.
        if relative <= self.last_video_timestamp {
            return Ok(());
        }
        self.last_video_timestamp = relative;
        unsafe {
            // The encoder ignores the GOP-size property on some systems and
            // then writes a single keyframe for the whole file (no seeking,
            // GPU at 100% on playback). Force an IDR frame every 2 s ourselves.
            if self.codec.is_none() && self.frames_written == 0 {
                self.codec = codec_api(&self.writer, self.video_stream);
            }
            if self.frames_written % self.gop_frames == 0 {
                if let Some(codec) = self.codec.as_ref() {
                    let force = VARIANT::from(1u32);
                    let _ = codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &force);
                }
            }
            self.frames_written += 1;
            let sample = sample_from_bytes(bgra_bottom_up)?;
            sample.SetSampleTime(relative).map_err(|error| format!("SetSampleTime: {error}"))?;
            sample
                .SetSampleDuration(self.frame_duration)
                .map_err(|error| format!("SetSampleDuration: {error}"))?;
            self.writer
                .WriteSample(self.video_stream, &sample)
                .map_err(|error| format!("WriteSample video: {error}"))
        }
    }

    /// 48 kHz, 16-bit, stereo PCM. The audio clock is derived from the number
    /// of samples written so far, which keeps it monotonic.
    pub fn send_audio_buffer(&mut self, pcm: &[u8]) -> Result<(), String> {
        let Some(stream) = self.audio_stream else { return Ok(()) };
        let frames = (pcm.len() / 4) as u64;
        if frames == 0 {
            return Ok(());
        }
        let timestamp = (self.audio_samples_sent as i128 * 10_000_000 / 48_000) as i64;
        let duration = (frames as i128 * 10_000_000 / 48_000) as i64;
        self.audio_samples_sent += frames;
        unsafe {
            let sample = sample_from_bytes(&pcm[..(frames as usize) * 4])?;
            sample.SetSampleTime(timestamp).map_err(|error| format!("SetSampleTime: {error}"))?;
            sample.SetSampleDuration(duration).map_err(|error| format!("SetSampleDuration: {error}"))?;
            self.writer
                .WriteSample(stream, &sample)
                .map_err(|error| format!("WriteSample audio: {error}"))
        }
    }

    pub fn finish(mut self) -> Result<(), String> {
        self.finished = true;
        let result = unsafe { self.writer.Finalize() }.map_err(|error| format!("Finalize MP4: {error}"));
        self.codec = None;
        unsafe {
            let _ = MFShutdown();
        }
        result
    }
}

impl Drop for SinkEncoder {
    fn drop(&mut self) {
        if !self.finished {
            unsafe {
                let _ = self.writer.Finalize();
                let _ = MFShutdown();
            }
        }
    }
}

/// Asks the sink writer for the video encoder's `ICodecAPI` (None when the
/// encoder does not expose it).
unsafe fn codec_api(writer: &IMFSinkWriter, stream: u32) -> Option<ICodecAPI> {
    let mut raw: *mut core::ffi::c_void = std::ptr::null_mut();
    writer
        .GetServiceForStream(stream, &GUID::zeroed(), &ICodecAPI::IID, &mut raw)
        .ok()?;
    if raw.is_null() {
        None
    } else {
        Some(ICodecAPI::from_raw(raw))
    }
}

/// Packs two 32-bit values into one attribute, as `MFSetAttributeSize` and
/// `MFSetAttributeRatio` do (the windows crate does not expose those macros).
unsafe fn set_pair(media_type: &IMFMediaType, key: &GUID, high: u32, low: u32) -> windows::core::Result<()> {
    media_type.SetUINT64(key, ((high as u64) << 32) | low as u64)
}

unsafe fn sample_from_bytes(bytes: &[u8]) -> Result<IMFSample, String> {
    let length = u32::try_from(bytes.len()).map_err(|_| "Frame terlalu besar".to_string())?;
    let buffer = MFCreateMemoryBuffer(length).map_err(|error| format!("MFCreateMemoryBuffer: {error}"))?;
    let mut destination = std::ptr::null_mut();
    buffer
        .Lock(&mut destination, None, None)
        .map_err(|error| format!("Lock buffer: {error}"))?;
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), destination, bytes.len());
    buffer.Unlock().map_err(|error| format!("Unlock buffer: {error}"))?;
    buffer
        .SetCurrentLength(length)
        .map_err(|error| format!("SetCurrentLength: {error}"))?;
    let sample = MFCreateSample().map_err(|error| format!("MFCreateSample: {error}"))?;
    sample.AddBuffer(&buffer).map_err(|error| format!("AddBuffer: {error}"))?;
    Ok(sample)
}

/// HD content is BT.709; without this the converter assumes BT.601 and colours
/// (especially saturated UI colours and text fringes) shift slightly.
unsafe fn set_bt709(media_type: &IMFMediaType) -> Result<(), String> {
    let describe = |error: windows::core::Error| format!("colour info: {error}");
    media_type
        .SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)
        .map_err(describe)?;
    media_type
        .SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)
        .map_err(describe)?;
    media_type
        .SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)
        .map_err(describe)?;
    media_type
        .SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)
        .map_err(describe)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(bitrate: u32) -> SinkVideo {
        SinkVideo { width: 1920, height: 1080, fps: 60, max_bitrate_bps: bitrate, hevc: false, cbr: false }
    }

    #[test]
    fn quality_follows_bitrate_preset() {
        assert_eq!(quality_for(&video(18_000_000)), 78);
        assert_eq!(quality_for(&video(12_000_000)), 70);
        assert_eq!(quality_for(&video(8_000_000)), 62);
        assert_eq!(quality_for(&video(3_000_000)), 55);
    }

    #[test]
    fn aac_bitrate_snaps_to_supported_values() {
        assert_eq!(aac_bytes_per_second(96_000), 12_000);
        assert_eq!(aac_bytes_per_second(128_000), 16_000);
        assert_eq!(aac_bytes_per_second(320_000), 24_000);
    }
}
