//! Tipe bersama yang dipakai semua crate: error, waktu, konfigurasi, packet.

pub mod config;
pub mod error;
pub mod time;
pub mod types;

pub use config::{AudioConfig, RecordConfig, VideoConfig};
pub use error::{Error, Result};
pub use time::{MasterClock, Timestamp};
pub use types::*;
