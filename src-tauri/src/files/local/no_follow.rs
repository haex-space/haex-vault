//! Opening a file without following a link in its last part: what a path names can change after it was
//! checked, so the open file is what a check has to look at ([`of_file`]).

use std::fs::{File, OpenOptions};

/// `options`, so that a link is refused (Unix) or opened as the link itself (Windows), which is not a
/// regular file either.
#[cfg(unix)]
pub(crate) fn without_following(options: &mut OpenOptions) -> &mut OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    // A path can also become a FIFO. O_NONBLOCK keeps the open from waiting for its other end; it has
    // no effect on regular files.
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
}

#[cfg(windows)]
pub(crate) fn without_following(options: &mut OpenOptions) -> &mut OpenOptions {
    use std::os::windows::fs::OpenOptionsExt;
    options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
}

/// What the system tells of an open file.
pub(crate) struct OfFile {
    /// Which file it is: the device and the file on it.
    pub(crate) id: (u64, u64),
    /// How many names it has.
    pub(crate) links: u64,
}

#[cfg(unix)]
pub(crate) fn of_file(file: &File) -> std::io::Result<OfFile> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    Ok(OfFile {
        id: (metadata.dev(), metadata.ino()),
        links: metadata.nlink(),
    })
}

#[cfg(windows)]
pub(crate) fn of_file(file: &File) -> std::io::Result<OfFile> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    // SAFETY: the structure is plain data, for which all zeroes is a valid value.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle belongs to `file`, which stays open for the whole call, and `info` is a
    // valid, writable structure the call only fills.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(OfFile {
        id: (
            u64::from(info.dwVolumeSerialNumber),
            (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        ),
        links: u64::from(info.nNumberOfLinks),
    })
}
