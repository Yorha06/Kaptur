use std::ffi::c_void;
use std::iter;
use std::ptr::null_mut;

const ERROR_ALREADY_EXISTS: u32 = 183;
const INSTANCE_MUTEX: &str = "Local\\Kaptur-Single-Instance";

#[derive(Debug)]
pub enum AcquireError {
    AlreadyRunning,
    Windows(u32),
}

pub struct InstanceGuard {
    handle: *mut c_void,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

pub fn acquire() -> Result<InstanceGuard, AcquireError> {
    acquire_named(INSTANCE_MUTEX)
}

fn acquire_named(name: &str) -> Result<InstanceGuard, AcquireError> {
    let name: Vec<u16> = name.encode_utf16().chain(iter::once(0)).collect();
    unsafe {
        SetLastError(0);
        let handle = CreateMutexW(null_mut(), 0, name.as_ptr());
        if handle.is_null() {
            return Err(AcquireError::Windows(GetLastError()));
        }

        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            return Err(AcquireError::AlreadyRunning);
        }

        Ok(InstanceGuard { handle })
    }
}

pub fn show_message(message: &str, is_error: bool) {
    let message: Vec<u16> = message.encode_utf16().chain(iter::once(0)).collect();
    let title: Vec<u16> = "Kaptur".encode_utf16().chain(iter::once(0)).collect();
    let icon = if is_error { 0x10 } else { 0x40 };
    unsafe {
        MessageBoxW(null_mut(), message.as_ptr(), title.as_ptr(), icon);
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(
        mutex_attributes: *mut c_void,
        initial_owner: i32,
        name: *const u16,
    ) -> *mut c_void;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CloseHandle(handle: *mut c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(window: *mut c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

#[cfg(test)]
mod tests {
    use super::{acquire_named, AcquireError};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn only_allows_one_guard_for_the_same_instance_name() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let name = format!("Local\\Kaptur-Test-{}-{unique}", std::process::id());

        let first = acquire_named(&name).unwrap();
        assert!(matches!(
            acquire_named(&name),
            Err(AcquireError::AlreadyRunning)
        ));

        drop(first);
        assert!(acquire_named(&name).is_ok());
    }
}
