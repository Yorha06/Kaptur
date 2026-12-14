use std::path::PathBuf;

use crate::types::*;

#[derive(Clone, Debug, PartialEq)]
pub struct VideoConfig {
    pub source: SourceKind,
    pub codec: VideoCodec,
    pub fps: u32,
    pub bitrate_mbps: u32,
    pub rate_control: RateControl,
    pub capture_cursor: bool,
    /// `None` berarti ukuran sama dengan sumber.
    pub output_size: Option<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioConfig {
    pub codec: AudioCodec,
    pub bitrate_kbps: u32,
    pub capture_mic: bool,
    pub capture_system: bool,
    /// true: mikrofon dan suara sistem jadi track terpisah.
    pub separate_tracks: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordConfig {
    pub video: VideoConfig,
    pub audio: AudioConfig,
    pub container: Container,
    pub output_dir: PathBuf,
    pub file_pattern: String,
}

impl Default for RecordConfig {
    fn default() -> Self {
        Self {
            video: VideoConfig {
                source: SourceKind::Monitor { index: 0 },
                codec: VideoCodec::H264,
                fps: 30,
                bitrate_mbps: 5,
                rate_control: RateControl::Vbr,
                capture_cursor: true,
                output_size: None,
            },
            audio: AudioConfig {
                codec: AudioCodec::Aac,
                bitrate_kbps: 96,
                capture_mic: true,
                capture_system: true,
                separate_tracks: true,
            },
            container: Container::Mp4,
            output_dir: PathBuf::from("Rekaman"),
            file_pattern: "Kaptur_{tanggal}_{jam}".to_string(),
        }
    }
}
