//! Abstraksi codec yang tidak bergantung pada executable eksternal.
//!
//! Jalur aplikasi Windows saat ini menggunakan Media Foundation melalui
//! `windows-capture`; trait ini dipertahankan untuk backend codec tambahan.

use kaptur_common::{Packet, PcmChunk, RawFrame, Result, StreamInfo};

pub trait VideoEncoder: Send {
    fn stream_info(&self) -> StreamInfo;
    fn encode(&mut self, frame: &RawFrame) -> Result<Vec<Packet>>;
    fn flush(&mut self) -> Result<Vec<Packet>>;
}

pub trait AudioEncoder: Send {
    fn stream_info(&self) -> StreamInfo;
    fn encode(&mut self, pcm: &PcmChunk) -> Result<Vec<Packet>>;
    fn flush(&mut self) -> Result<Vec<Packet>>;
}
