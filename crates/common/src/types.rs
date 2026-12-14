use crate::time::Timestamp;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Monitor {
        index: usize,
    },
    Window {
        title: String,
    },
    Region {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Hevc,
    Av1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioCodec {
    Aac,
    Opus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Mkv,
    FragmentedMp4,
    Mp4,
}

impl Container {
    pub fn extension(self) -> &'static str {
        match self {
            Container::Mkv => "mkv",
            Container::FragmentedMp4 | Container::Mp4 => "mp4",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RateControl {
    Vbr,
    Cbr,
    Cqp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StreamId(pub u32);

#[derive(Clone, Debug, PartialEq)]
pub enum StreamInfo {
    Video {
        codec: VideoCodec,
        width: u32,
        height: u32,
        fps: u32,
    },
    Audio {
        codec: AudioCodec,
        sample_rate: u32,
        channels: u16,
    },
}

/// Hasil encode yang siap ditulis oleh muxer.
#[derive(Clone, Debug)]
pub struct Packet {
    pub stream: StreamId,
    pub data: Vec<u8>,
    pub pts: Timestamp,
    pub dts: Timestamp,
    pub keyframe: bool,
}

/// Frame mentah BGRA di memori CPU. Dipakai sampai jalur GPU (fase 3) siap;
/// setelah itu diganti handle texture D3D11 agar frame tidak keluar dari GPU.
#[derive(Clone, Debug)]
pub struct RawFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub ts: Timestamp,
}

/// Potongan audio PCM float32 interleaved.
#[derive(Clone, Debug)]
pub struct PcmChunk {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
    pub ts: Timestamp,
}
