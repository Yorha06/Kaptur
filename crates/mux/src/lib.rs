//! Abstraksi muxer untuk backend native Kaptur.

use kaptur_common::{Packet, Result, StreamId, StreamInfo};

pub trait Muxer: Send {
    fn add_stream(&mut self, info: StreamInfo) -> Result<StreamId>;
    fn write(&mut self, stream: StreamId, packet: Packet) -> Result<()>;
    /// Flush dan tulis trailer. Wajib dipanggil agar berkas valid.
    fn finalize(self: Box<Self>) -> Result<()>;
}
