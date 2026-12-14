use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("capture video: {0}")]
    Capture(String),
    #[error("capture audio: {0}")]
    Audio(String),
    #[error("encoder: {0}")]
    Encoder(String),
    #[error("muxer: {0}")]
    Muxer(String),
    #[error("konfigurasi/state: {0}")]
    State(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
