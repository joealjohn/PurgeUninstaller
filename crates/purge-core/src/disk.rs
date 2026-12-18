//! Free space on the system drive.

use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::core::PCWSTR;

use crate::wide;

/// (free, total) bytes of the drive Windows is on.
pub fn system_drive() -> Option<(u64, u64)> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + "\\";
    let w = wide(&drive);
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None) }.ok()?;
    Some((free, total))
}

pub fn system_drive_letter() -> String {
    std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
}
