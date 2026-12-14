//! Sumber video. Target utama: Windows Graphics Capture (WGC),
//! cadangan: DXGI Desktop Duplication.
//!
//! Implementasi aktif berada pada crate aplikasi Windows.

use std::sync::mpsc::SyncSender;

use kaptur_common::{Error, MasterClock, RawFrame, Result, SourceKind};

pub trait VideoSource: Send {
    /// Mulai menangkap. Tiap frame diberi timestamp dari `clock` dan
    /// dikirim ke `sink` (queue bounded; jika penuh, buang frame lama).
    fn start(&mut self, clock: MasterClock, sink: SyncSender<RawFrame>) -> Result<()>;
    fn stop(&mut self) -> Result<()>;
}

#[allow(dead_code)]
pub struct WgcSource {
    source: SourceKind,
    capture_cursor: bool,
}

impl WgcSource {
    pub fn new(source: SourceKind, capture_cursor: bool) -> Self {
        Self {
            source,
            capture_cursor,
        }
    }
}

impl VideoSource for WgcSource {
    fn start(&mut self, _clock: MasterClock, _sink: SyncSender<RawFrame>) -> Result<()> {
        Err(Error::Capture(format!(
            "WGC untuk {:?} belum diimplementasi pada crate abstraksi ini",
            self.source
        )))
    }

    fn stop(&mut self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;

    #[test]
    fn stub_reports_not_implemented() {
        let (tx, _rx) = sync_channel(1);
        let mut s = WgcSource::new(SourceKind::Monitor { index: 0 }, true);
        assert!(s.start(MasterClock::start_now(), tx).is_err());
    }
}
