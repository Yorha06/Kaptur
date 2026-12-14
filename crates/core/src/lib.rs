//! Orchestrator: state machine rekaman, jam bersama, dan (nanti) perakitan pipeline.
//!
//! Alur state:
//! Idle -> Starting -> Recording <-> Paused -> Stopping -> Idle

use std::path::PathBuf;
use std::time::Duration;

pub use kaptur_common::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Starting,
    Recording,
    Paused,
    Stopping,
}

#[derive(Clone, Debug)]
pub enum Command {
    Start(RecordConfig),
    Pause,
    Resume,
    Stop,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub elapsed: Duration,
    pub dropped_frames: u64,
    pub bytes_written: u64,
}

#[derive(Clone, Debug)]
pub enum Event {
    Started,
    Paused,
    Resumed,
    Stats(Stats),
    Warning(String),
    Stopped(PathBuf),
}

pub struct Recorder {
    state: State,
    clock: Option<MasterClock>,
    output: Option<PathBuf>,
    paused_at: Option<Timestamp>,
    paused_total: Timestamp,
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder {
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            clock: None,
            output: None,
            paused_at: None,
            paused_total: Timestamp::ZERO,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Waktu media: jam bersama dikurangi total waktu jeda. Beku saat Paused.
    /// Dipakai untuk PTS supaya timeline tidak bolong setelah pause.
    pub fn media_time(&self) -> Timestamp {
        let Some(clock) = self.clock else {
            return Timestamp::ZERO;
        };
        let reference = self.paused_at.unwrap_or_else(|| clock.now());
        Timestamp(reference.0 - self.paused_total.0)
    }

    /// Jam bersama untuk dibagikan ke thread capture. `None` saat Idle.
    pub fn clock(&self) -> Option<MasterClock> {
        self.clock
    }

    pub fn handle(&mut self, cmd: Command) -> Result<Vec<Event>> {
        match (self.state, cmd) {
            (State::Idle, Command::Start(cfg)) => {
                self.state = State::Starting;
                // TODO fase 1+: rakit pipeline (capture -> encode -> mux) dan jalankan thread.
                self.clock = Some(MasterClock::start_now());
                self.paused_at = None;
                self.paused_total = Timestamp::ZERO;
                // TODO: pola nama berkas ({tanggal}, {jam}) belum diterapkan.
                self.output = Some(
                    cfg.output_dir
                        .join(format!("Kaptur_rekaman.{}", cfg.container.extension())),
                );
                self.state = State::Recording;
                Ok(vec![Event::Started])
            }
            (State::Recording, Command::Pause) => {
                self.paused_at = self.clock.map(|c| c.now());
                self.state = State::Paused;
                Ok(vec![Event::Paused])
            }
            (State::Paused, Command::Resume) => {
                if let (Some(clock), Some(at)) = (self.clock, self.paused_at.take()) {
                    self.paused_total = Timestamp(self.paused_total.0 + (clock.now().0 - at.0));
                }
                self.state = State::Recording;
                Ok(vec![Event::Resumed])
            }
            (State::Recording | State::Paused, Command::Stop) => {
                self.state = State::Stopping;
                // TODO: hentikan capture, drain queue, flush encoder, finalize muxer.
                self.clock = None;
                self.paused_at = None;
                let path = self.output.take().unwrap_or_default();
                self.state = State::Idle;
                Ok(vec![Event::Stopped(path)])
            }
            (state, cmd) => Err(Error::State(format!(
                "perintah {cmd:?} tidak valid saat state {state:?}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;

    fn started() -> Recorder {
        let mut r = Recorder::new();
        r.handle(Command::Start(RecordConfig::default())).unwrap();
        r
    }

    #[test]
    fn full_cycle() {
        let mut r = started();
        assert_eq!(r.state(), State::Recording);
        r.handle(Command::Pause).unwrap();
        assert_eq!(r.state(), State::Paused);
        r.handle(Command::Resume).unwrap();
        assert_eq!(r.state(), State::Recording);
        let ev = r.handle(Command::Stop).unwrap();
        assert!(matches!(ev.as_slice(), [Event::Stopped(p)] if p.extension().unwrap() == "mp4"));
        assert_eq!(r.state(), State::Idle);
    }

    #[test]
    fn stop_while_paused_is_allowed() {
        let mut r = started();
        r.handle(Command::Pause).unwrap();
        assert!(r.handle(Command::Stop).is_ok());
    }

    #[test]
    fn invalid_transitions_are_errors() {
        let mut r = Recorder::new();
        assert!(r.handle(Command::Stop).is_err());
        assert!(r.handle(Command::Pause).is_err());
        let mut r = started();
        assert!(r.handle(Command::Start(RecordConfig::default())).is_err());
        assert!(r.handle(Command::Resume).is_err());
    }

    #[test]
    fn media_time_freezes_while_paused() {
        let mut r = started();
        sleep(Duration::from_millis(10));
        r.handle(Command::Pause).unwrap();
        let t1 = r.media_time();
        sleep(Duration::from_millis(30));
        assert_eq!(r.media_time(), t1);
        r.handle(Command::Resume).unwrap();
        let t2 = r.media_time();
        // setelah resume, waktu lanjut dari titik jeda (bukan loncat 30 ms)
        assert!(t2.as_duration() - t1.as_duration() < Duration::from_millis(25));
    }

    #[test]
    fn idle_has_zero_media_time() {
        assert_eq!(Recorder::new().media_time(), Timestamp::ZERO);
    }
}
