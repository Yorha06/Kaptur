use eframe::egui;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub virtual_key: u32,
    pub modifiers: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    StartStop,
    PauseResume,
}

#[derive(Debug)]
pub enum Event {
    Pressed(Action),
    RegistrationFailed(String),
}

enum Command {
    Update(Option<Binding>, Option<Binding>),
    Stop,
}

pub struct GlobalHotkeys {
    command_tx: Sender<Command>,
    event_rx: Receiver<Event>,
    worker: Option<JoinHandle<()>>,
    bindings: Option<(Option<Binding>, Option<Binding>)>,
}

impl GlobalHotkeys {
    pub fn start(ctx: egui::Context) -> Result<Self, String> {
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("kaptur-global-hotkeys".into())
            .spawn(move || {
                #[cfg(windows)]
                run_listener(command_rx, event_tx, ctx);
                #[cfg(not(windows))]
                {
                    let _ = (event_tx, ctx);
                    loop {
                        match command_rx.recv() {
                            Ok(Command::Stop) | Err(_) => break,
                            Ok(Command::Update(_, _)) => {}
                        }
                    }
                }
            })
            .map_err(|error| format!("Tidak dapat memulai hotkey global: {error}"))?;

        Ok(Self {
            command_tx,
            event_rx,
            worker: Some(worker),
            bindings: None,
        })
    }

    pub fn set_bindings(
        &mut self,
        start_stop: Option<Binding>,
        pause_resume: Option<Binding>,
    ) -> Result<(), String> {
        let bindings = (start_stop, pause_resume);
        if self.bindings == Some(bindings) {
            return Ok(());
        }
        self.command_tx
            .send(Command::Update(start_stop, pause_resume))
            .map_err(|error| format!("Tidak dapat memperbarui hotkey global: {error}"))?;
        self.bindings = Some(bindings);
        Ok(())
    }

    pub fn try_recv(&self) -> Result<Event, mpsc::TryRecvError> {
        self.event_rx.try_recv()
    }
}

impl Drop for GlobalHotkeys {
    fn drop(&mut self) {
        let _ = self.command_tx.send(Command::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::GlobalHotkeys;

    #[test]
    fn listener_starts_and_stops_without_hotkeys() {
        let mut hotkeys = GlobalHotkeys::start(eframe::egui::Context::default()).unwrap();
        hotkeys.set_bindings(None, None).unwrap();
    }
}

#[cfg(windows)]
type Hwnd = *mut std::ffi::c_void;
#[cfg(windows)]
type Bool = i32;

#[cfg(windows)]
#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[cfg(windows)]
#[repr(C)]
struct Message {
    hwnd: Hwnd,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    point: Point,
    private: u32,
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn RegisterHotKey(hwnd: Hwnd, id: i32, modifiers: u32, virtual_key: u32) -> Bool;
    fn UnregisterHotKey(hwnd: Hwnd, id: i32) -> Bool;
    fn PeekMessageW(
        message: *mut Message,
        hwnd: Hwnd,
        minimum: u32,
        maximum: u32,
        remove: u32,
    ) -> Bool;
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetLastError() -> u32;
}

#[cfg(windows)]
fn run_listener(commands: Receiver<Command>, events: Sender<Event>, ctx: egui::Context) {
    const WM_HOTKEY: u32 = 0x0312;
    const PM_REMOVE: u32 = 0x0001;
    const START_STOP_ID: i32 = 1;
    const PAUSE_RESUME_ID: i32 = 2;
    let mut message: Message = unsafe { std::mem::zeroed() };

    unsafe {
        PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE);
    }
    let mut stopping = false;
    while !stopping {
        loop {
            match commands.try_recv() {
                Ok(Command::Update(start_stop, pause_resume)) => {
                    apply_bindings(start_stop, pause_resume, &events);
                }
                Ok(Command::Stop) => {
                    stopping = true;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    stopping = true;
                    break;
                }
            }
        }
        if stopping {
            break;
        }

        while unsafe { PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if message.message != WM_HOTKEY {
                continue;
            }
            let action = match message.w_param as i32 {
                START_STOP_ID => Some(Action::StartStop),
                PAUSE_RESUME_ID => Some(Action::PauseResume),
                _ => None,
            };
            if let Some(action) = action {
                if events.send(Event::Pressed(action)).is_ok() {
                    ctx.request_repaint();
                }
            }
        }

        match commands.recv_timeout(Duration::from_millis(8)) {
            Ok(command) => match command {
                Command::Update(start_stop, pause_resume) => {
                    apply_bindings(start_stop, pause_resume, &events);
                }
                Command::Stop => {
                    stopping = true;
                }
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => stopping = true,
        }
    }

    unsafe {
        UnregisterHotKey(std::ptr::null_mut(), START_STOP_ID);
        UnregisterHotKey(std::ptr::null_mut(), PAUSE_RESUME_ID);
    }
}

#[cfg(windows)]
fn apply_bindings(
    start_stop: Option<Binding>,
    pause_resume: Option<Binding>,
    events: &Sender<Event>,
) {
    const MOD_NOREPEAT: u32 = 0x4000;
    const START_STOP_ID: i32 = 1;
    const PAUSE_RESUME_ID: i32 = 2;
    unsafe {
        UnregisterHotKey(std::ptr::null_mut(), START_STOP_ID);
        UnregisterHotKey(std::ptr::null_mut(), PAUSE_RESUME_ID);
    }

    for (id, binding, label) in [
        (START_STOP_ID, start_stop, "Mulai/berhenti"),
        (PAUSE_RESUME_ID, pause_resume, "Jeda/lanjutkan"),
    ] {
        if let Some(binding) = binding {
            let registered = unsafe {
                RegisterHotKey(
                    std::ptr::null_mut(),
                    id,
                    binding.modifiers | MOD_NOREPEAT,
                    binding.virtual_key,
                )
            };
            if registered == 0 {
                let error = unsafe { GetLastError() };
                let _ = events.send(Event::RegistrationFailed(format!(
                    "Pintasan global {label} tidak dapat didaftarkan (Windows error {error})."
                )));
            }
        }
    }
}
