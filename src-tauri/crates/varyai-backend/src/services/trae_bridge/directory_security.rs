//! Protect bridge directories without invoking an external interpreter.

#[cfg(windows)]
pub(super) fn protect(path: &std::path::Path) -> Result<(), (&'static str, Option<i32>)> {
    use std::{
        fs::OpenOptions,
        io, mem,
        os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        },
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{
            AddAccessAllowedAceEx,
            Authorization::{SetSecurityInfo, SE_FILE_OBJECT},
            GetLengthSid, GetTokenInformation, InitializeAcl, TokenUser, ACL, ACL_REVISION,
            CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, OBJECT_INHERIT_ACE,
            PROTECTED_DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
        },
        Storage::FileSystem::{
            FILE_ALL_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, READ_CONTROL, WRITE_DAC,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let failed = |stage| (stage, io::Error::last_os_error().raw_os_error());
    std::fs::create_dir_all(path).map_err(|error| ("create", error.raw_os_error()))?;
    // Validate the same handle whose DACL is changed; never follow a junction.
    let file = OpenOptions::new()
        .access_mode(READ_CONTROL | WRITE_DAC)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| ("open", error.raw_os_error()))?;
    let metadata = file
        .metadata()
        .map_err(|error| ("metadata", error.raw_os_error()))?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(("directory_type", None));
    }
    struct Token(HANDLE);
    impl Drop for Token {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(failed("token"));
    }
    let token = Token(token);
    let mut size = 0;
    unsafe {
        GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut size);
    }
    if !(mem::size_of::<TOKEN_USER>() as u32..=65536).contains(&size) {
        return Err(failed("token_size"));
    }
    let mut user = vec![0usize; (size as usize).div_ceil(mem::size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            user.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        return Err(failed("token_user"));
    }
    // The token buffer owns the SID until after SetSecurityInfo returns.
    let sid = unsafe { (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let acl_size = mem::size_of::<ACL>() + 8 + unsafe { GetLengthSid(sid) } as usize;
    let mut storage = vec![0u32; acl_size.div_ceil(mem::size_of::<u32>())];
    let acl = storage.as_mut_ptr().cast::<ACL>();
    if unsafe { InitializeAcl(acl, acl_size as u32, ACL_REVISION) } == 0 {
        return Err(failed("initialize_acl"));
    }
    if unsafe {
        AddAccessAllowedAceEx(
            acl,
            ACL_REVISION,
            CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE,
            FILE_ALL_ACCESS,
            sid,
        )
    } == 0
    {
        return Err(failed("add_user_ace"));
    }
    // Only DACL flags are supplied, preserving directory owner and group.
    let status = unsafe {
        SetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            acl,
            ptr::null(),
        )
    };
    if status != 0 {
        return Err(("set_dacl", Some(status as i32)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn directory_security_never_invokes_a_shell_or_accepts_reparse_points() {
        let source = include_str!("directory_security.rs");
        let implementation = source.split("#[cfg(test)]").next().unwrap();
        assert!(implementation.contains("FILE_FLAG_OPEN_REPARSE_POINT"));
        assert!(implementation.contains("PROTECTED_DACL_SECURITY_INFORMATION"));
        assert!(!implementation.contains("Command::new"));
    }

    #[cfg(windows)]
    #[test]
    fn native_directory_protection_is_repeatable_and_refuses_files_and_junctions() {
        use std::os::windows::fs::symlink_dir;
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("private [bridge] fixture");
        super::protect(&directory).unwrap();
        std::fs::write(directory.join("synthetic"), b"fixture").unwrap();
        super::protect(&directory).unwrap();
        assert_eq!(
            std::fs::read(directory.join("synthetic")).unwrap(),
            b"fixture"
        );
        let file = root.path().join("not-a-directory");
        std::fs::write(&file, b"fixture").unwrap();
        assert!(super::protect(&file).is_err());
        let link = root.path().join("link");
        if symlink_dir(&directory, &link).is_ok() {
            assert_eq!(super::protect(&link).unwrap_err().0, "directory_type");
        }
    }
}
