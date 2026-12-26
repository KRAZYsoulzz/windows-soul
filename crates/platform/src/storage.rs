//! Recycle Bin inspection/emptying and safe removable USB drive ejection.
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecycleBin {
    pub items: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovableDrive {
    pub letter: char,
    pub label: String,
    pub total: u64,
    pub free: u64,
}

pub fn recycle_bin() -> RecycleBin {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe {
        if SHQueryRecycleBinW(PCWSTR::null(), &mut info).is_ok() {
            return RecycleBin { items: info.i64NumItems.max(0) as u64, bytes: info.i64Size.max(0) as u64 };
        }
    }
    RecycleBin::default()
}

pub fn empty_recycle_bin(hwnd: isize) -> bool {
    unsafe { SHEmptyRecycleBinW(Some(HWND(hwnd as _)), PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND).is_ok() }
}

pub fn removable_drives() -> Vec<RemovableDrive> {
    let mut out = vec![];
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain([0]).collect();
        // DRIVE_REMOVABLE = 2
        if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != 2 {
            continue;
        }
        let mut label_buf = [0u16; 64];
        let _ = unsafe { GetVolumeInformationW(PCWSTR(root.as_ptr()), Some(&mut label_buf), None, None, None, None) };
        let label = crate::util::text(&label_buf);
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        let _ = unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut avail), Some(&mut total), Some(&mut free)) };
        out.push(RemovableDrive { letter, label, total, free });
    }
    out
}

/// Safely lock, dismount, and eject a removable USB/media volume.
pub fn eject_drive(letter: char) -> bool {
    let path: Vec<u16> = format!(r"\\.\{letter}:").encode_utf16().chain([0]).collect();
    unsafe {
        let Ok(h) = CreateFileW(
            PCWSTR(path.as_ptr()),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        ) else {
            return false;
        };
        let mut returned = 0u32;
        let _ = DeviceIoControl(h, FSCTL_LOCK_VOLUME, None, 0, None, 0, Some(&mut returned), None);
        let _ = DeviceIoControl(h, FSCTL_DISMOUNT_VOLUME, None, 0, None, 0, Some(&mut returned), None);
        let prevent = [0u8; 1];
        let _ = DeviceIoControl(h, IOCTL_STORAGE_MEDIA_REMOVAL, Some(prevent.as_ptr() as _), 1, None, 0, Some(&mut returned), None);
        let ejected = DeviceIoControl(h, IOCTL_STORAGE_EJECT_MEDIA, None, 0, None, 0, Some(&mut returned), None).is_ok();
        let _ = CloseHandle(h);
        ejected
    }
}
