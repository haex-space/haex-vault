//! The store file and its folder, readable by the owner only, on each platform.

use super::StoreError;
use std::fs::{self, OpenOptions};
use std::path::Path;

pub(super) fn prepare_private_store_path(path: &Path) -> Result<(), StoreError> {
    if let Some(folder) = path.parent() {
        set_private_directory(folder)?;
    }
    let file = private_store_file(path)?;
    drop(file);
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        secure_existing_file(Path::new(&sidecar))?;
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn set_private_directory(path: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    // Applying mode at creation avoids a window where newly created transcript directories are
    // readable by other local users. Re-apply it to tighten an existing directory as well.
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

#[cfg(unix)]
pub(super) fn private_store_file(path: &Path) -> Result<std::fs::File, StoreError> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut options = OpenOptions::new();
    options
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW);
    let file = options.open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

#[cfg(unix)]
pub(super) fn secure_existing_file(path: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(metadata) if !metadata.file_type().is_file() => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "SQLite sidecar is not a regular file",
        )
        .into()),
        Ok(_) => {
            let file = OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)?;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
            Ok(())
        }
    }
}

#[cfg(windows)]
pub(super) fn set_private_directory(path: &Path) -> Result<(), StoreError> {
    fs::create_dir_all(path)?;
    set_owner_only_acl(path, "D:P(A;OICI;FA;;;OW)")
}

#[cfg(windows)]
pub(super) fn private_store_file(path: &Path) -> Result<std::fs::File, StoreError> {
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    set_owner_only_acl(path, "D:P(A;;FA;;;OW)")?;
    Ok(file)
}

#[cfg(windows)]
pub(super) fn secure_existing_file(path: &Path) -> Result<(), StoreError> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(metadata) if !metadata.file_type().is_file() => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "SQLite sidecar is not a regular file",
        )
        .into()),
        Ok(_) => set_owner_only_acl(path, "D:P(A;;FA;;;OW)"),
    }
}

#[cfg(windows)]
pub(super) fn set_owner_only_acl(path: &Path, sddl: &str) -> Result<(), StoreError> {
    use std::iter;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SetNamedSecurityInfoW,
        SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR,
    };

    let sddl: Vec<u16> = std::ffi::OsStr::new(sddl)
        .encode_wide()
        .chain(iter::once(0))
        .collect();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: the SDDL string is NUL terminated and descriptor is a valid out pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }

    let mut dacl_present = 0;
    let mut dacl = std::ptr::null_mut();
    let mut dacl_defaulted = 0;
    // SAFETY: descriptor was created above; output pointers remain valid for the call.
    let got_dacl = unsafe {
        GetSecurityDescriptorDacl(
            descriptor,
            &mut dacl_present,
            &mut dacl,
            &mut dacl_defaulted,
        )
    };
    if got_dacl == 0 || dacl_present == 0 {
        // SAFETY: LocalFree owns the descriptor returned by the conversion API.
        unsafe { LocalFree(descriptor as HLOCAL) };
        return Err(std::io::Error::last_os_error().into());
    }

    let path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(iter::once(0))
        .collect();
    // SAFETY: path and descriptor-derived DACL are valid for this call.
    let status = unsafe {
        SetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null_mut(),
        )
    };
    // SAFETY: LocalFree owns the descriptor returned by the conversion API.
    unsafe { LocalFree(descriptor as HLOCAL) };
    if status != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(status as i32).into());
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
pub(super) fn set_private_directory(path: &Path) -> Result<(), StoreError> {
    fs::create_dir_all(path)?;
    Ok(())
}

#[cfg(not(any(unix, windows)))]
pub(super) fn private_store_file(path: &Path) -> Result<std::fs::File, StoreError> {
    Ok(OpenOptions::new().create(true).write(true).open(path)?)
}

#[cfg(not(any(unix, windows)))]
pub(super) fn secure_existing_file(_path: &Path) -> Result<(), StoreError> {
    Ok(())
}
