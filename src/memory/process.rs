//! Low-level typed reads against an attached game process.
//!
//! Hot paths batch contiguous regions into a single `ReadProcessMemory` syscall instead of
//! issuing thousands of small reads per frame (the main bottleneck in the C# original).

use std::mem::{size_of, MaybeUninit};
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub module_path: String,
    pub base_address: u64,
    pub module_size: u32,
}

#[derive(Debug, Error)]
pub enum MemoryError {
    #[error("process not found: {0}")]
    NotFound(String),
    #[error("failed to open process {pid}: {message}")]
    OpenFailed { pid: u32, message: String },
    #[error("read failed at 0x{address:X} ({size} bytes)")]
    ReadFailed { address: u64, size: usize },
    #[error("platform support requires Windows")]
    UnsupportedPlatform,
    #[error("{0}")]
    Other(String),
}

/// Owns the OS handle for one attach session plus resolved main-module metadata.
pub struct ProcessHandle {
    info: ProcessInfo,
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    read_count: u64,
    read_bytes: u64,
    failed_reads: u64,
}

impl ProcessHandle {
    pub fn info(&self) -> &ProcessInfo {
        &self.info
    }

    pub fn pid(&self) -> u32 {
        self.info.pid
    }

    pub fn base_address(&self) -> u64 {
        self.info.base_address
    }

    pub fn stats(&self) -> (u64, u64, u64) {
        (self.read_count, self.read_bytes, self.failed_reads)
    }

    /// Find a running PoE2 client and attach with read access.
    pub fn attach_to_poe() -> Result<Self, MemoryError> {
        const CANDIDATES: &[&str] = &[
            "PathOfExile",
            "PathOfExileSteam",
            "PathOfExile_x64",
            "PathOfExile_KG",
            "PathOfExileEGS",
        ];
        for name in CANDIDATES {
            if let Ok(handle) = Self::attach_by_name(name) {
                return Ok(handle);
            }
        }
        Err(MemoryError::NotFound(
            "Path of Exile 2 process not running".into(),
        ))
    }

    pub fn attach_by_name(expected_name: &str) -> Result<Self, MemoryError> {
        #[cfg(windows)]
        {
            let pid = find_pid_by_name(expected_name)?;
            Self::attach_pid(pid, Some(expected_name))
        }
        #[cfg(not(windows))]
        {
            let _ = expected_name;
            Err(MemoryError::UnsupportedPlatform)
        }
    }

    pub fn attach_pid(pid: u32, expected_name: Option<&str>) -> Result<Self, MemoryError> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::Threading::{
                OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
            };

            let handle = unsafe {
                OpenProcess(
                    PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION,
                    0,
                    pid,
                )
            };
            if handle.is_null() {
                return Err(MemoryError::OpenFailed {
                    pid,
                    message: format!("OpenProcess failed (error {})", last_os_error()),
                });
            }

            let info = match resolve_main_module(handle, pid, expected_name) {
                Ok(info) => info,
                Err(err) => {
                    unsafe { CloseHandle(handle) };
                    return Err(err);
                }
            };

            Ok(Self {
                info,
                handle,
                read_count: 0,
                read_bytes: 0,
                failed_reads: 0,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (pid, expected_name);
            Err(MemoryError::UnsupportedPlatform)
        }
    }

    /// Read raw bytes into `dest`. Returns bytes read on success.
    pub fn read_bytes(&mut self, address: u64, dest: &mut [u8]) -> Result<usize, MemoryError> {
        if dest.is_empty() {
            return Ok(0);
        }
        if address == 0 {
            self.failed_reads += 1;
            return Err(MemoryError::ReadFailed {
                address,
                size: dest.len(),
            });
        }

        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;

            let mut bytes_read = 0usize;
            let ok = unsafe {
                ReadProcessMemory(
                    self.handle,
                    address as *const c_void,
                    dest.as_mut_ptr() as *mut c_void,
                    dest.len(),
                    &mut bytes_read,
                )
            };
            self.read_count += 1;
            if ok != 0 && bytes_read == dest.len() {
                self.read_bytes += bytes_read as u64;
                Ok(bytes_read)
            } else {
                self.failed_reads += 1;
                Err(MemoryError::ReadFailed {
                    address,
                    size: dest.len(),
                })
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (address, dest);
            Err(MemoryError::UnsupportedPlatform)
        }
    }

    /// Read a single POD value. Zero-copy via `MaybeUninit`.
    pub fn read_pod<T: Copy>(&mut self, address: u64) -> Result<T, MemoryError> {
        let mut value = MaybeUninit::<T>::uninit();
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(value.as_mut_ptr() as *mut u8, size_of::<T>())
        };
        self.read_bytes(address, bytes)?;
        Ok(unsafe { value.assume_init() })
    }

    pub fn read_u64(&mut self, address: u64) -> Result<u64, MemoryError> {
        self.read_pod(address)
    }

    /// Safe pointer read: returns 0 on implausible (non user-mode) values.
    pub fn read_ptr(&mut self, address: u64) -> Result<u64, MemoryError> {
        let p = self.read_u64(address)?;
        Ok(valid_user_ptr(p))
    }

    /// Walk a pointer chain: read ptr at base, add offset[0], read again, etc.
    pub fn read_pointer_chain(&mut self, base: u64, offsets: &[i64]) -> Result<u64, MemoryError> {
        let mut addr = base;
        for (i, off) in offsets.iter().enumerate() {
            if i > 0 || base != 0 {
                addr = self.read_ptr(addr)?;
                if addr == 0 {
                    return Ok(0);
                }
            }
            addr = addr.wrapping_add(*off as u64);
        }
        Ok(addr)
    }

    /// Read UTF-16 string up to `max_chars` code units, stopping at NUL.
    pub fn read_utf16(&mut self, address: u64, max_chars: usize) -> Result<String, MemoryError> {
        if address == 0 || max_chars == 0 {
            return Ok(String::new());
        }
        let byte_len = max_chars * 2;
        let mut buf = vec![0u8; byte_len];
        let read = self.read_bytes(address, &mut buf).unwrap_or(0);
        let units = read / 2;
        let mut chars = Vec::with_capacity(units);
        for i in 0..units {
            let lo = buf[i * 2] as u16;
            let hi = buf[i * 2 + 1] as u16;
            let c = lo | (hi << 8);
            if c == 0 {
                break;
            }
            chars.push(c);
        }
        Ok(String::from_utf16_lossy(&chars))
    }

    /// Read UTF-8 component name (up to `max_bytes`).
    pub fn read_utf8(&mut self, address: u64, max_bytes: usize) -> Result<String, MemoryError> {
        if address == 0 || max_bytes == 0 {
            return Ok(String::new());
        }
        let mut buf = vec![0u8; max_bytes];
        let read = self.read_bytes(address, &mut buf).unwrap_or(0);
        let end = buf[..read].iter().position(|&b| b == 0).unwrap_or(read);
        Ok(String::from_utf8_lossy(&buf[..end]).into_owned())
    }
}

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

pub fn valid_user_ptr(p: u64) -> u64 {
    if p < 0x10000 || p > 0x00007FFF_FFFF_FFFF {
        0
    } else {
        p
    }
}

#[cfg(windows)]
fn last_os_error() -> u32 {
    unsafe { windows_sys::Win32::Foundation::GetLastError() }
}

#[cfg(windows)]
fn find_pid_by_name(name: &str) -> Result<u32, MemoryError> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(MemoryError::Other("CreateToolhelp32Snapshot failed".into()));
    }

    let target = name.to_ascii_lowercase();
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;

    let mut result = Err(MemoryError::NotFound(format!("process '{name}' not found")));
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) };
    while ok != 0 {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let exe = OsString::from_wide(&entry.szExeFile[..len]);
        let exe_name = exe.to_string_lossy();
        let stem = exe_name
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&exe_name)
            .trim_end_matches(".exe");
        if stem.eq_ignore_ascii_case(&target) || stem.eq_ignore_ascii_case(name) {
            result = Ok(entry.th32ProcessID);
            break;
        }
        ok = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    unsafe { CloseHandle(snapshot) };
    result
}

#[cfg(windows)]
fn resolve_main_module(
    handle: windows_sys::Win32::Foundation::HANDLE,
    pid: u32,
    expected_name: Option<&str>,
) -> Result<ProcessInfo, MemoryError> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::Path;
    use windows_sys::Win32::System::ProcessStatus::{
        EnumProcessModulesEx, GetModuleFileNameExW, GetModuleInformation, LIST_MODULES_ALL,
        MODULEINFO,
    };

    let mut needed = 0u32;
    if unsafe { EnumProcessModulesEx(handle, std::ptr::null_mut(), 0, &mut needed, LIST_MODULES_ALL) }
        == 0
        && needed == 0
    {
        return Err(MemoryError::OpenFailed {
            pid,
            message: "EnumProcessModulesEx sizing failed".into(),
        });
    }

    let count = needed as usize / size_of::<usize>();
    let mut modules = vec![0usize; count.max(1)];
    if unsafe {
        EnumProcessModulesEx(
            handle,
            modules.as_mut_ptr(),
            (modules.len() * size_of::<usize>()) as u32,
            &mut needed,
            LIST_MODULES_ALL,
        )
    } == 0
    {
        return Err(MemoryError::OpenFailed {
            pid,
            message: "EnumProcessModulesEx failed".into(),
        });
    }

    let base_module = modules[0];
    let mut path_buf = [0u16; 1024];
    let len = unsafe {
        GetModuleFileNameExW(
            handle,
            base_module,
            path_buf.as_mut_ptr(),
            path_buf.len() as u32,
        )
    };
    if len == 0 {
        return Err(MemoryError::OpenFailed {
            pid,
            message: "GetModuleFileNameExW failed".into(),
        });
    }
    let module_path = OsString::from_wide(&path_buf[..len as usize])
        .to_string_lossy()
        .into_owned();
    let file_stem = Path::new(&module_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();

    if let Some(expected) = expected_name {
        if !file_stem.eq_ignore_ascii_case(expected) {
            return Err(MemoryError::Other(format!(
                "main module '{file_stem}' != expected '{expected}'"
            )));
        }
    }

    let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
    if unsafe {
        GetModuleInformation(
            handle,
            base_module,
            &mut info as *mut MODULEINFO,
            size_of::<MODULEINFO>() as u32,
        )
    } == 0
    {
        return Err(MemoryError::OpenFailed {
            pid,
            message: "GetModuleInformation failed".into(),
        });
    }

    Ok(ProcessInfo {
        pid,
        name: file_stem,
        module_path,
        base_address: info.lpBaseOfDll as u64,
        module_size: info.SizeOfImage,
    })
}
