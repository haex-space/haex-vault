//! Opening a file without following a link in its last part: what a path names can change after it was
//! checked, so the open file is what a check has to look at.

use std::fs::OpenOptions;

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
