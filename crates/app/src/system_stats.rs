use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct SystemStats {
    gpu_percent: Option<u8>,
    cpu_percent: Option<u8>,
    free_disk_bytes: Option<u64>,
    previous_cpu: Option<CpuTicks>,
    last_cpu_sample: Option<Instant>,
    last_gpu_sample: Option<Instant>,
    last_disk_sample: Instant,
    #[cfg(windows)]
    gpu_counter: Option<GpuCounter>,
}

#[derive(Clone, Copy)]
struct CpuTicks {
    idle: u64,
    total: u64,
}

impl SystemStats {
    pub fn new(output_dir: &str) -> Self {
        let now = Instant::now();
        Self {
            gpu_percent: None,
            cpu_percent: None,
            free_disk_bytes: free_space_for_path(Path::new(output_dir)),
            previous_cpu: read_cpu_ticks(),
            last_cpu_sample: Some(now),
            last_gpu_sample: Some(now),
            last_disk_sample: now,
            #[cfg(windows)]
            gpu_counter: GpuCounter::new(),
        }
    }

    pub fn refresh(&mut self, output_dir: &str) {
        let now = Instant::now();
        if self
            .last_cpu_sample
            .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(1))
        {
            self.last_cpu_sample = Some(now);
            self.cpu_percent = read_cpu_ticks().and_then(|current| {
                self.previous_cpu
                    .replace(current)
                    .and_then(|previous| cpu_percent(previous, current))
            });
        }

        if self
            .last_gpu_sample
            .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(1))
        {
            self.last_gpu_sample = Some(now);
            #[cfg(windows)]
            {
                self.gpu_percent = self.gpu_counter.as_mut().and_then(GpuCounter::sample);
            }
        }

        if now.duration_since(self.last_disk_sample) >= Duration::from_secs(5) {
            self.last_disk_sample = now;
            self.free_disk_bytes = free_space_for_path(Path::new(output_dir));
        }
    }

    pub fn gpu_label(&self) -> String {
        if let Some(percent) = self.gpu_percent {
            return format!("{percent}%");
        }
        #[cfg(windows)]
        if self.gpu_counter.is_some() {
            return "Mengukur…".into();
        }
        "N/A".into()
    }

    pub fn cpu_label(&self) -> String {
        self.cpu_percent
            .map(|percent| format!("{percent}%"))
            .unwrap_or_else(|| "Mengukur…".into())
    }

    pub fn disk_label(&self) -> String {
        self.free_disk_bytes
            .map(format_bytes)
            .unwrap_or_else(|| "N/A".into())
    }
}

fn cpu_percent(previous: CpuTicks, current: CpuTicks) -> Option<u8> {
    let total = current.total.saturating_sub(previous.total);
    if total == 0 {
        return None;
    }
    let idle = current.idle.saturating_sub(previous.idle).min(total);
    Some((((total - idle) as f64 / total as f64) * 100.0).round() as u8)
}

fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * 1024;
    const GIB: u64 = MIB * 1024;
    const TIB: u64 = GIB * 1024;

    if bytes >= TIB {
        format!("{:.1} TiB", bytes as f64 / TIB as f64)
    } else if bytes >= GIB {
        format!("{:.1} GiB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.0} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.0} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

fn existing_directory(path: &Path) -> Option<PathBuf> {
    let mut candidate = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    loop {
        if candidate.is_dir() {
            return Some(candidate.to_path_buf());
        }
        candidate = candidate.parent()?;
    }
}

#[cfg(windows)]
struct GpuCounter {
    query: *mut std::ffi::c_void,
    counter: *mut std::ffi::c_void,
}

#[cfg(windows)]
impl GpuCounter {
    fn new() -> Option<Self> {
        use std::ptr::{null, null_mut};

        type PdhStatus = u32;

        #[link(name = "pdh")]
        extern "system" {
            fn PdhOpenQueryW(
                data_source: *const u16,
                user_data: usize,
                query: *mut *mut std::ffi::c_void,
            ) -> PdhStatus;
            fn PdhAddEnglishCounterW(
                query: *mut std::ffi::c_void,
                counter_path: *const u16,
                user_data: usize,
                counter: *mut *mut std::ffi::c_void,
            ) -> PdhStatus;
            fn PdhCollectQueryData(query: *mut std::ffi::c_void) -> PdhStatus;
            fn PdhCloseQuery(query: *mut std::ffi::c_void) -> PdhStatus;
        }

        let path: Vec<u16> = r"\GPU Engine(*)\Utilization Percentage"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        unsafe {
            let mut query = null_mut();
            if PdhOpenQueryW(null(), 0, &mut query) != 0 {
                return None;
            }
            let mut counter = null_mut();
            if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0
                || PdhCollectQueryData(query) != 0
            {
                PdhCloseQuery(query);
                return None;
            }
            Some(Self { query, counter })
        }
    }

    fn sample(&mut self) -> Option<u8> {
        use std::collections::HashMap;
        use std::mem::{size_of, MaybeUninit};
        use std::ptr::null_mut;

        const PDH_MORE_DATA: u32 = 0x8000_07D2;
        const PDH_FMT_DOUBLE: u32 = 0x0000_0200;

        #[repr(C)]
        union CounterValue {
            double_value: f64,
        }

        #[repr(C)]
        struct FormattedCounterValue {
            status: u32,
            value: CounterValue,
        }

        #[repr(C)]
        struct FormattedCounterItemW {
            name: *mut u16,
            value: FormattedCounterValue,
        }

        #[link(name = "pdh")]
        extern "system" {
            fn PdhCollectQueryData(query: *mut std::ffi::c_void) -> u32;
            fn PdhGetFormattedCounterArrayW(
                counter: *mut std::ffi::c_void,
                format: u32,
                buffer_size: *mut u32,
                item_count: *mut u32,
                items: *mut FormattedCounterItemW,
            ) -> u32;
        }

        unsafe fn item_name(name: *const u16) -> Option<String> {
            if name.is_null() {
                return None;
            }
            let mut length = 0usize;
            while length < 512 && *name.add(length) != 0 {
                length += 1;
            }
            if length == 512 {
                return None;
            }
            Some(String::from_utf16_lossy(std::slice::from_raw_parts(
                name, length,
            )))
        }

        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let mut buffer_size = 0_u32;
            let mut item_count = 0_u32;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buffer_size,
                &mut item_count,
                null_mut(),
            );
            if status != PDH_MORE_DATA || item_count == 0 {
                return None;
            }

            // PDH stores both the item array and its counter-name strings in
            // this buffer, so allocate the full byte count with proper alignment.
            let word_count = (buffer_size as usize).div_ceil(size_of::<u64>());
            let mut buffer = Vec::<MaybeUninit<u64>>::with_capacity(word_count);
            let items = buffer
                .as_mut_ptr()
                .cast::<u8>()
                .cast::<FormattedCounterItemW>();
            let mut actual_size = buffer_size;
            let mut actual_count = item_count;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut actual_size,
                &mut actual_count,
                items,
            );
            if status != 0 || actual_count > item_count {
                return None;
            }

            let mut engine_usage = HashMap::<String, f64>::new();
            for index in 0..actual_count as usize {
                let item = &*items.add(index);
                if item.value.status > 1 {
                    continue;
                }
                let usage = item.value.value.double_value;
                if !usage.is_finite() {
                    continue;
                }
                let Some(name) = item_name(item.name) else {
                    continue;
                };
                let Some((_, adapter)) = name.split_once("_luid_") else {
                    continue;
                };
                if !adapter.contains("_eng_") {
                    continue;
                }
                *engine_usage.entry(format!("luid_{adapter}")).or_default() += usage;
            }

            engine_usage
                .values()
                .copied()
                .reduce(f64::max)
                .map(|usage| usage.clamp(0.0, 100.0).round() as u8)
        }
    }
}

#[cfg(windows)]
impl Drop for GpuCounter {
    fn drop(&mut self) {
        #[link(name = "pdh")]
        extern "system" {
            fn PdhCloseQuery(query: *mut std::ffi::c_void) -> u32;
        }
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

#[cfg(windows)]
fn read_cpu_ticks() -> Option<CpuTicks> {
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    }

    fn ticks(value: &FileTime) -> u64 {
        (u64::from(value.high) << 32) | u64::from(value.low)
    }

    unsafe {
        let mut idle: FileTime = std::mem::zeroed();
        let mut kernel: FileTime = std::mem::zeroed();
        let mut user: FileTime = std::mem::zeroed();
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
            return None;
        }
        Some(CpuTicks {
            idle: ticks(&idle),
            total: ticks(&kernel).saturating_add(ticks(&user)),
        })
    }
}

#[cfg(not(windows))]
fn read_cpu_ticks() -> Option<CpuTicks> {
    None
}

#[cfg(windows)]
fn free_space_for_path(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            available_bytes: *mut u64,
            total_bytes: *mut u64,
            free_bytes: *mut u64,
        ) -> i32;
    }

    let directory = existing_directory(path)?;
    let wide: Vec<u16> = directory.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available = 0_u64;
    unsafe {
        if GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, null_mut(), null_mut()) == 0 {
            None
        } else {
            Some(available)
        }
    }
}

#[cfg(not(windows))]
fn free_space_for_path(_path: &Path) -> Option<u64> {
    None
}
