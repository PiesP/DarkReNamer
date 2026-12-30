//! Windows ACL boundary for the production recovery-state directory.
//! All checks use retained handles; a rejected pre-existing object is never repaired.

use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::mem::{offset_of, size_of};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::Path;
use std::ptr::{self, NonNull};

use windows_sys::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_REPARSE_POINT,
    FILE_SYNCHRONOUS_IO_NONALERT,
};
use windows_sys::Win32::Foundation::{
    GENERIC_ALL, GENERIC_EXECUTE, GENERIC_READ, GENERIC_WRITE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid,
    GetAce, GetLengthSid, GetTokenInformation, INHERIT_ONLY_ACE, IsValidAcl, IsValidSid,
    OWNER_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER, TokenUser, WinBuiltinAdministratorsSid,
    WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_ALL_ACCESS, FILE_APPEND_DATA,
    FILE_DELETE_CHILD, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_READ_EA, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_TRAVERSE, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA, FILE_WRITE_EA, READ_CONTROL,
    SYNCHRONIZE, WRITE_DAC, WRITE_OWNER,
};
use windows_sys::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE, SECURITY_DESCRIPTOR_REVISION,
    SID_MAX_SUB_AUTHORITIES, SID_REVISION,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::windows_native;
use crate::i18n::runtime::{self as text, Text};

const SHARE_NO_DELETE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE;
const DIRECTORY_ACCESS: u32 = FILE_TRAVERSE | FILE_READ_ATTRIBUTES | READ_CONTROL | SYNCHRONIZE;
const FILE_ACCESS: u32 =
    DELETE | FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | READ_CONTROL | SYNCHRONIZE;
const FILE_OPTIONS: u32 =
    FILE_NON_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT;
const DIRECTORY_OPTIONS: u32 =
    FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT;
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

fn refused() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        Text::JournalSecurityInvalid.get(),
    )
}

struct LocalAllocation(NonNull<c_void>);
impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: this non-null allocation came from a documented LocalFree API.
        unsafe { LocalFree(self.0.as_ptr()) };
    }
}

/// Owns only a security descriptor returned by a successful descriptor API.
pub(super) struct SecurityDescriptor(LocalAllocation);
impl SecurityDescriptor {
    fn from_sddl(encoded: &[u16]) -> io::Result<Self> {
        if encoded.last() != Some(&0) {
            return Err(refused());
        }
        let mut descriptor = ptr::null_mut();
        // SAFETY: encoded SDDL is terminated and Windows allocates the descriptor.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                encoded.as_ptr(),
                SECURITY_DESCRIPTOR_REVISION,
                &mut descriptor,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(LocalAllocation(
            NonNull::new(descriptor).ok_or_else(refused)?,
        )))
    }

    fn from_file(file: &File) -> io::Result<(Self, *mut c_void, *mut ACL)> {
        let mut owner = ptr::null_mut();
        let mut dacl = ptr::null_mut();
        let mut descriptor = ptr::null_mut();
        // SAFETY: retained handle has READ_CONTROL; outputs are writable and tied to descriptor.
        let code = unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                ptr::null_mut(),
                &mut dacl,
                ptr::null_mut(),
                &mut descriptor,
            )
        };
        if code != 0 {
            return Err(io::Error::from_raw_os_error(
                i32::try_from(code).unwrap_or(i32::MAX),
            ));
        }
        let allocation = LocalAllocation(NonNull::new(descriptor).ok_or_else(refused)?);
        Ok((Self(allocation), owner, dacl))
    }

    pub(super) fn as_ptr(&self) -> *mut c_void {
        self.0.0.as_ptr()
    }
}

struct Sid(Vec<u32>);
impl Sid {
    fn ptr(&self) -> *mut c_void {
        self.0.as_ptr().cast_mut().cast()
    }
}

fn current_sid() -> io::Result<Sid> {
    let mut token = ptr::null_mut();
    // SAFETY: token is an output pointer and the current process handle is valid.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcessToken returned one owned handle.
    let token = unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(token) };
    token_sid(&token)
}

fn token_sid(token: &impl AsRawHandle) -> io::Result<Sid> {
    let mut size = 0;
    // SAFETY: the null buffer obtains the required size; token remains live.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            ptr::null_mut(),
            0,
            &mut size,
        )
    };
    let words = usize::try_from(size)
        .map_err(|_| refused())?
        .div_ceil(size_of::<u64>());
    let mut buffer = vec![0_u64; words];
    // SAFETY: aligned buffer is writable for the size returned by Windows.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let returned = usize::try_from(size).map_err(|_| refused())?;
    if returned < size_of::<TOKEN_USER>() || returned > buffer.len() * size_of::<u64>() {
        return Err(refused());
    }
    // SAFETY: successful TokenUser query initialized at least a TOKEN_USER in
    // this aligned, retained buffer; returned bytes were checked above.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let start = buffer.as_ptr() as usize;
    let offset = (user.User.Sid as usize)
        .checked_sub(start)
        .filter(|offset| *offset <= returned)
        .ok_or_else(refused)?;
    // SAFETY: the u64 allocation remains live and returned never exceeds it.
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), returned) };
    copy_sid(user.User.Sid, &bytes[offset..])
}

/// Validate the complete SID within a known accessible producer-owned extent.
fn bounded_sid_length(bytes: &[u8]) -> io::Result<usize> {
    let header = bytes.get(..8).ok_or_else(refused)?;
    if u32::from(header[0]) != SID_REVISION || u32::from(header[1]) > SID_MAX_SUB_AUTHORITIES {
        return Err(refused());
    }
    let length = 8 + usize::from(header[1]) * size_of::<u32>();
    bytes.get(..length).ok_or_else(refused)?;
    Ok(length)
}

fn copy_sid(sid: *mut c_void, bytes: &[u8]) -> io::Result<Sid> {
    let length = bounded_sid_length(bytes)?;
    // SAFETY: the complete SID is inside the live token output, as checked
    // above. IsValidSid validates its semantics before GetLengthSid/CopySid.
    if unsafe { IsValidSid(sid) } == 0 {
        return Err(refused());
    }
    // SAFETY: IsValidSid accepted the complete, accessible source SID.
    let len = unsafe { GetLengthSid(sid) };
    if usize::try_from(len).ok() != Some(length) {
        return Err(refused());
    }
    let mut words = vec![0_u32; (len as usize).div_ceil(4)];
    // SAFETY: destination is aligned and large enough for the source SID.
    if unsafe { windows_sys::Win32::Security::CopySid(len, words.as_mut_ptr().cast(), sid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Sid(words))
}

fn well_known(kind: i32) -> io::Result<Sid> {
    let mut words = vec![0_u32; 64];
    let capacity = words.len() * size_of::<u32>();
    let mut size = u32::try_from(capacity).map_err(|_| refused())?;
    // SAFETY: the bounded writable buffer is valid and size is initialized.
    if unsafe { CreateWellKnownSid(kind, ptr::null_mut(), words.as_mut_ptr().cast(), &mut size) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    let used = usize::try_from(size).map_err(|_| refused())?;
    if used > capacity {
        return Err(refused());
    }
    // SAFETY: the successful constructor filled a SID in this live allocation;
    // the reported byte count is bounded by its capacity above.
    let bytes = unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), used) };
    if bounded_sid_length(bytes)? != used {
        return Err(refused());
    }
    // SAFETY: the complete constructor-produced SID is within the live buffer.
    if unsafe { IsValidSid(words.as_mut_ptr().cast()) } == 0 {
        return Err(refused());
    }
    words.truncate((size as usize).div_ceil(4));
    Ok(Sid(words))
}

fn sid_string(sid: *mut c_void) -> io::Result<String> {
    let mut text = ptr::null_mut();
    // SAFETY: sid points into a live descriptor or owned SID; Windows allocates text.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let text_owner = LocalAllocation(NonNull::new(text.cast()).ok_or_else(refused)?);
    let mut len = 0;
    // SAFETY: the returned Windows string is null-terminated and remains allocated.
    while unsafe { *text.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: len was counted within the returned terminated string.
    let result =
        String::from_utf16(unsafe { std::slice::from_raw_parts(text, len) }).map_err(|_| refused());
    drop(text_owner);
    result
}

fn allowed_sid(
    sid: *mut c_void,
    user: &Sid,
    system: &Sid,
    admins: &Sid,
    ancestor: bool,
) -> io::Result<bool> {
    if sid.is_null() {
        return Err(refused());
    }
    // SAFETY: every SID is backed by a live descriptor or owned storage.
    if unsafe {
        EqualSid(sid, user.ptr()) != 0
            || EqualSid(sid, system.ptr()) != 0
            || EqualSid(sid, admins.ptr()) != 0
    } {
        return Ok(true);
    }
    Ok(ancestor && sid_string(sid)? == TRUSTED_INSTALLER)
}

fn expanded_mask(mut mask: u32) -> u32 {
    if mask & GENERIC_ALL != 0 {
        mask |= FILE_ALL_ACCESS;
    }
    if mask & GENERIC_READ != 0 {
        mask |= FILE_GENERIC_READ;
    }
    if mask & GENERIC_WRITE != 0 {
        mask |= FILE_GENERIC_WRITE;
    }
    if mask & GENERIC_EXECUTE != 0 {
        mask |= FILE_GENERIC_EXECUTE;
    }
    mask & !(GENERIC_ALL | GENERIC_READ | GENERIC_WRITE | GENERIC_EXECUTE)
}

fn validate(
    file: &File,
    user: &Sid,
    ancestor: bool,
    directory: bool,
    mut veto_only: Option<&mut bool>,
) -> io::Result<()> {
    let system = well_known(WinLocalSystemSid)?;
    let admins = well_known(WinBuiltinAdministratorsSid)?;
    let (_descriptor_owner, owner, dacl) = SecurityDescriptor::from_file(file)?;
    if owner.is_null() {
        return Err(refused());
    }
    // SAFETY: GetSecurityInfo returned this owner SID within its live descriptor.
    if unsafe { IsValidSid(owner) } == 0 {
        return Err(refused());
    }
    // Application-owned state must belong to this user, even when an
    // administrator could otherwise access it.
    let owner_ok = if ancestor {
        allowed_sid(owner, user, &system, &admins, true)?
    } else {
        // SAFETY: owner and user SID are backed by live descriptor/owned storage.
        unsafe { EqualSid(owner, user.ptr()) != 0 }
    };
    if !owner_ok {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            Text::JournalOwnerInvalid.get(),
        ));
    }
    let dacl = NonNull::new(dacl).ok_or_else(refused)?;
    // SAFETY: checked non-null DACL is inside the live descriptor; validity
    // checks that every indexed ACE fits its declared ACL allocation.
    if unsafe { IsValidAcl(dacl.as_ptr()) } == 0 {
        return Err(refused());
    }
    // SAFETY: checked non-null dacl is inside the owned live GetSecurityInfo descriptor.
    let count = unsafe { dacl.as_ref().AceCount };
    for index in 0..count {
        let mut ace = ptr::null_mut();
        // SAFETY: index is within the ACL's declared ACE count and output is writable.
        if unsafe { GetAce(dacl.as_ptr(), u32::from(index), &mut ace) } == 0 {
            return Err(refused());
        }
        let ace = NonNull::new(ace).ok_or_else(refused)?;
        // SAFETY: successful GetAce returned a checked non-null header in the live ACL.
        let header = unsafe { ace.cast::<ACE_HEADER>().as_ref() };
        if usize::from(header.AceSize) < size_of::<ACCESS_ALLOWED_ACE>() {
            return Err(refused());
        }
        if u32::from(header.AceType) != ACCESS_ALLOWED_ACE_TYPE
            && u32::from(header.AceType) != ACCESS_DENIED_ACE_TYPE
        {
            return Err(refused());
        }
        if header.AceFlags & INHERIT_ONLY_ACE as u8 != 0 {
            continue;
        }
        if u32::from(header.AceType) == ACCESS_DENIED_ACE_TYPE {
            continue;
        }
        // SAFETY: standard allow ACE has fixed mask and SID offset after its header.
        let allow = unsafe { ace.cast::<ACCESS_ALLOWED_ACE>().as_ref() };
        let sid_offset = offset_of!(ACCESS_ALLOWED_ACE, SidStart);
        // SAFETY: IsValidAcl established that this returned ACE, including its
        // declared AceSize, fits the live ACL allocation.
        let ace_bytes = unsafe {
            std::slice::from_raw_parts(ace.as_ptr().cast::<u8>(), usize::from(header.AceSize))
        };
        let sid_bytes = ace_bytes.get(sid_offset..).ok_or_else(refused)?;
        let sid_len = bounded_sid_length(sid_bytes)?;
        // SAFETY: bounded_sid_length established that the complete SID is in
        // this live ACE before IsValidSid can inspect its subauthorities.
        let sid = unsafe { ace.as_ptr().cast::<u8>().add(sid_offset).cast() };
        // SAFETY: the SID's complete readable extent was checked above.
        if unsafe { IsValidSid(sid) } == 0 {
            return Err(refused());
        }
        // SAFETY: IsValidSid accepted the complete accessible ACE SID.
        if unsafe { GetLengthSid(sid) } as usize != sid_len {
            return Err(refused());
        }
        if allowed_sid(sid, user, &system, &admins, ancestor)? {
            continue;
        }
        let dangerous = if ancestor {
            DELETE | WRITE_DAC | WRITE_OWNER | FILE_DELETE_CHILD
        } else if directory {
            DELETE
                | WRITE_DAC
                | WRITE_OWNER
                | FILE_DELETE_CHILD
                | FILE_ADD_FILE
                | FILE_ADD_SUBDIRECTORY
                | FILE_READ_DATA
                | FILE_WRITE_DATA
                | FILE_READ_EA
                | FILE_WRITE_EA
                | FILE_WRITE_ATTRIBUTES
        } else {
            DELETE
                | WRITE_DAC
                | WRITE_OWNER
                | FILE_READ_DATA
                | FILE_WRITE_DATA
                | FILE_APPEND_DATA
                | FILE_READ_EA
                | FILE_WRITE_EA
                | FILE_WRITE_ATTRIBUTES
        };
        let granted = expanded_mask(allow.Mask);
        if granted & !FILE_ALL_ACCESS != 0 || granted & dangerous != 0 {
            // Only the legacy exclusion guard may traverse a known over-grant.
            // Keep checking the rest of the ACL and never mint a journal root for it.
            if ancestor
                && granted & !FILE_ALL_ACCESS == 0
                && let Some(veto) = veto_only.as_deref_mut()
            {
                *veto = true;
                continue;
            }
            // Format the already validated SID while its descriptor is live.
            // A formatting failure must still reject the grant.
            let sid = sid_string(sid).map_err(|_| refused())?;
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                text::journal_unsafe_grant(&sid, granted),
            ));
        }
    }
    Ok(())
}

pub(super) struct PrivateState {
    user: Sid,
    descriptor: SecurityDescriptor,
}

impl PrivateState {
    pub(super) fn new() -> io::Result<Self> {
        let user = current_sid()?;
        let user_text = sid_string(user.ptr())?;
        let sddl =
            format!("O:{user_text}D:P(A;OICI;FA;;;{user_text})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)");
        let encoded = OsStr::new(&sddl)
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        let descriptor = SecurityDescriptor::from_sddl(&encoded)?;
        Ok(Self { user, descriptor })
    }

    pub(super) fn validate(&self, file: &File, ancestor: bool, directory: bool) -> io::Result<()> {
        validate(file, &self.user, ancestor, directory, None)
    }

    pub(super) fn create_file(&self, parent: &File, leaf: &str) -> io::Result<File> {
        let encoded = leaf.encode_utf16().collect::<Vec<_>>();
        windows_native::open_relative_with_security(
            parent,
            &encoded,
            FILE_ACCESS,
            0,
            FILE_CREATE,
            FILE_OPTIONS,
            Some(&self.descriptor),
        )
    }

    pub(super) fn open_file(&self, parent: &File, leaf: &str) -> io::Result<File> {
        let encoded = leaf.encode_utf16().collect::<Vec<_>>();
        windows_native::open_relative(parent, &encoded, FILE_ACCESS, 0, FILE_OPEN, FILE_OPTIONS)
    }

    pub(super) fn open_directory(
        &self,
        parent: &File,
        leaf: &OsStr,
        create: bool,
    ) -> io::Result<File> {
        let encoded = leaf.encode_wide().collect::<Vec<_>>();
        let opened = windows_native::open_relative(
            parent,
            &encoded,
            DIRECTORY_ACCESS,
            SHARE_NO_DELETE,
            FILE_OPEN,
            DIRECTORY_OPTIONS,
        );
        let file = match opened {
            Err(error) if create && matches!(error.raw_os_error(), Some(2 | 3)) => {
                windows_native::open_relative_with_security(
                    parent,
                    &encoded,
                    DIRECTORY_ACCESS,
                    SHARE_NO_DELETE,
                    FILE_CREATE,
                    DIRECTORY_OPTIONS,
                    Some(&self.descriptor),
                )?
            }
            result => result?,
        };
        windows_native::validate_directory_handle(&file)?;
        windows_native::reject_case_sensitive_directory(&file)?;
        windows_native::reject_remote_protocol_if_reported(&file)?;
        Ok(file)
    }

    fn validate_directory(
        &self,
        file: &File,
        name: &OsStr,
        ancestor: bool,
        veto: Option<&mut bool>,
    ) -> io::Result<()> {
        validate(file, &self.user, ancestor, true, veto).map_err(|error| {
            if error.raw_os_error().is_some() {
                return error;
            }
            io::Error::new(
                error.kind(),
                text::journal_folder_error(&name.to_string_lossy(), &error),
            )
        })
    }

    pub(super) fn open_root(&self, local_app_data: &Path) -> io::Result<Vec<File>> {
        self.open_chain(local_app_data, "DarkReNamer", None, true)
    }

    pub(super) fn open_ancestors(
        &self,
        local_app_data: &Path,
        mut veto: Option<&mut bool>,
    ) -> io::Result<Vec<File>> {
        windows_native::validate_safe_local_root(local_app_data)?;
        let (drive, components) = windows_native::traversal_parts(local_app_data)?;
        let mut chain = Vec::with_capacity(components.len() + 3);
        let drive_file =
            windows_native::open_private_root_directory(&drive).inspect_err(|_error| {
                #[cfg(test)]
                eprintln!("private state drive open: {_error}");
            })?;
        windows_native::validate_directory_handle(&drive_file)?;
        windows_native::reject_case_sensitive_directory(&drive_file)?;
        windows_native::reject_remote_protocol_if_reported(&drive_file)?;
        self.validate_directory(&drive_file, drive.as_os_str(), true, None)
            .inspect_err(|_error| {
                #[cfg(test)]
                eprintln!("private state drive ACL: {_error}");
            })?;
        chain.push(drive_file);
        for component in &components {
            let parent = chain.last().ok_or_else(refused)?;
            let file = self
                .open_directory(parent, component, false)
                .inspect_err(|_error| {
                    #[cfg(test)]
                    eprintln!("private state ancestor open: {_error}");
                })?;
            self.validate_directory(&file, component, true, veto.as_deref_mut())
                .inspect_err(|_error| {
                    #[cfg(test)]
                    eprintln!("private state ancestor ACL: {_error}");
                })?;
            chain.push(file);
        }
        windows_native::reject_unsupported_filesystem(chain.last().ok_or_else(refused)?)?;
        Ok(chain)
    }

    pub(super) fn open_chain(
        &self,
        base: &Path,
        app: &str,
        mut veto: Option<&mut bool>,
        create: bool,
    ) -> io::Result<Vec<File>> {
        let mut chain = self.open_ancestors(base, veto.as_deref_mut())?;
        let create = create && !veto.as_deref().copied().unwrap_or(false);
        for leaf in [OsStr::new(app), OsStr::new("journal")] {
            let parent = chain.last().ok_or_else(refused)?;
            let file = self
                .open_directory(parent, leaf, create)
                .inspect_err(|_error| {
                    #[cfg(test)]
                    eprintln!("private state owned directory open/create: {_error}");
                })?;
            self.validate_directory(&file, leaf, false, None)
                .inspect_err(|_error| {
                    #[cfg(test)]
                    eprintln!("private state owned directory ACL: {_error}");
                })?;
            chain.push(file);
        }
        windows_native::reject_unsupported_filesystem(chain.last().ok_or_else(refused)?)?;
        Ok(chain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rename::{FileJournal, JournalRoot};
    use std::fs::{self, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;
    use windows_sys::Win32::Security::Authorization::SetSecurityInfo;
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, ImpersonateAnonymousToken, RevertToSelf, WinAnonymousSid,
    };
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

    #[test]
    fn bounded_sid_rejects_invalid_revision_count_and_truncation() {
        let mut sid = [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
        assert_eq!(bounded_sid_length(&sid).ok(), Some(sid.len()));
        assert!(bounded_sid_length(&sid[..7]).is_err());
        assert!(bounded_sid_length(&sid[..11]).is_err());
        sid[0] = 2;
        assert!(bounded_sid_length(&sid).is_err());
        sid[0] = 1;
        sid[1] = 16;
        assert!(bounded_sid_length(&sid).is_err());
    }

    fn set_dacl(path: &Path, anonymous: bool) -> io::Result<()> {
        let extra = if anonymous {
            "(A;OICI;FA;;;AN)"
        } else {
            "(A;;FA;;;WD)"
        };
        set_dacl_with_extra(path, extra)
    }

    fn set_dacl_with_extra(path: &Path, extra: &str) -> io::Result<()> {
        let current = current_sid()?;
        let current = sid_string(current.ptr())?;
        let sddl = format!("D:P(A;;FA;;;{current})(A;;FA;;;SY)(A;;FA;;;BA){extra}");
        let encoded = OsStr::new(&sddl)
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        let descriptor = SecurityDescriptor::from_sddl(&encoded)?;
        let mut present = 0;
        let mut dacl: *mut ACL = ptr::null_mut();
        let mut defaulted = 0;
        // SAFETY: the descriptor remains live and all outputs are writable.
        if unsafe {
            GetSecurityDescriptorDacl(descriptor.as_ptr(), &mut present, &mut dacl, &mut defaulted)
        } == 0
            || present == 0
            || dacl.is_null()
        {
            return Err(refused());
        }
        let file = OpenOptions::new()
            .access_mode(WRITE_DAC | READ_CONTROL)
            .share_mode(SHARE_NO_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        // SAFETY: the handle has WRITE_DAC and the ACL stays live through this synchronous call.
        let code = unsafe {
            SetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                dacl,
                ptr::null(),
            )
        };
        if code != 0 {
            return Err(io::Error::from_raw_os_error(
                i32::try_from(code).unwrap_or(i32::MAX),
            ));
        }
        Ok(())
    }

    #[test]
    fn unsafe_ancestor_can_only_veto_profile_storage() -> io::Result<()> {
        use super::super::storage::{profile_path, select};
        let local = tempfile::tempdir()?;
        let home = tempfile::tempdir()?;
        let profile = Some(home.path());
        let (old, lock) = select(local.path(), None, false)?;
        drop(lock);
        set_dacl(local.path(), false)?;
        assert!(select(local.path(), None, false).is_err());
        let (new, lock) = select(local.path(), profile, true)?;
        assert_eq!(new.path(), profile_path(home.path()));
        assert!(old.acquire_runtime_lock("runtime.lock").is_err());
        drop(lock);
        for leaf in ["active.drj", "candidate.drj"] {
            fs::write(old.path().join(leaf), b"retain")?;
            assert!(select(local.path(), profile, false).is_err());
            assert_eq!(fs::read(old.path().join(leaf))?, b"retain");
            fs::remove_file(old.path().join(leaf))?;
        }
        set_dacl(old.path(), false)?;
        assert!(select(local.path(), profile, false).is_err());
        Ok(())
    }

    #[test]
    fn private_root_and_unsafe_directory_or_ancestor_preserve_bytes()
    -> Result<(), Box<dyn std::error::Error>> {
        for alter_ancestor in [false, true] {
            let fixture = tempfile::tempdir()?;
            let root = JournalRoot::open_private(fixture.path())?;
            let active_path = root.path().join("active.drj");
            drop(FileJournal::create_new(&root, "active.drj")?);
            fs::write(&active_path, b"retained evidence")?;
            drop(root);
            let altered = if alter_ancestor {
                fixture.path()
            } else {
                active_path.parent().ok_or_else(refused)?
            };
            set_dacl(altered, false)?;
            let failure = JournalRoot::open_private_io(fixture.path())
                .err()
                .ok_or_else(refused)?;
            assert_eq!(failure.kind(), io::ErrorKind::PermissionDenied);
            let message = failure.to_string();
            assert!(message.contains("S-1-1-0") && message.contains("0x001F01FF"));
            assert!(message.contains(&*altered.file_name().ok_or_else(refused)?.to_string_lossy()));
            let compact = JournalRoot::open_private(fixture.path())
                .err()
                .ok_or_else(refused)?;
            assert_eq!(compact.kind, crate::rename::FileJournalErrorKind::Io);
            assert_eq!(compact.os_code, None);
            assert_eq!(fs::read(&active_path)?, b"retained evidence");
            assert!(
                !fixture
                    .path()
                    .join("DarkReNamer/journal/runtime.lock")
                    .exists()
            );
        }
        Ok(())
    }

    #[test]
    fn ancestor_grant_reports_the_actual_component_before_creating_state()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = tempfile::tempdir()?;
        let ancestor = fixture.path().join("ProfileParent");
        let local = ancestor.join("Local");
        fs::create_dir_all(&local)?;
        let sid = "S-1-15-3-10-11-12-13-14-15-16";
        set_dacl_with_extra(&ancestor, &format!("(A;;FA;;;{sid})"))?;
        let error = JournalRoot::open_private_io(&local)
            .err()
            .ok_or_else(refused)?;
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(error.raw_os_error(), None);
        let message = error.to_string();
        assert!(
            message.contains("ProfileParent")
                && message.contains(sid)
                && message.contains("0x001F01FF")
        );
        assert!(!local.join("DarkReNamer").exists());
        // The same principal with read-only access cannot replace a child.
        set_dacl_with_extra(&ancestor, &format!("(A;;FR;;;{sid})"))?;
        drop(JournalRoot::open_private(&local)?);
        Ok(())
    }

    #[test]
    fn unsafe_lock_and_journals_are_rejected_without_modification()
    -> Result<(), Box<dyn std::error::Error>> {
        for leaf in ["runtime.lock", "active.drj", "candidate.drj"] {
            let fixture = tempfile::tempdir()?;
            let root = JournalRoot::open_private(fixture.path())?;
            let path = root.path().join(leaf);
            if leaf == "runtime.lock" {
                drop(root.acquire_runtime_lock(leaf)?);
            } else {
                drop(FileJournal::create_new(&root, leaf)?);
            }
            fs::write(&path, b"retained evidence")?;
            set_dacl(&path, false)?;
            if leaf == "runtime.lock" {
                assert!(root.acquire_runtime_lock(leaf).is_err());
            } else {
                let error = FileJournal::open_existing_retained(&root, leaf)
                    .err()
                    .ok_or_else(refused)?;
                assert!(error.into_evidence().is_some());
            }
            assert_eq!(fs::read(&path)?, b"retained evidence");
        }
        Ok(())
    }

    #[test]
    fn append_only_anonymous_journal_permission_is_rejected_before_decode()
    -> Result<(), Box<dyn std::error::Error>> {
        for leaf in ["active.drj", "candidate.drj"] {
            let fixture = tempfile::tempdir()?;
            let root = JournalRoot::open_private(fixture.path())?;
            drop(FileJournal::create_new(&root, leaf)?);
            // Deliberately share this isolated parent to test the leaf ACL alone.
            // Production roots never acquire this permissive fixture policy.
            set_dacl(root.path(), true)?;
            let path = root.path().join(leaf);
            fs::write(&path, b"original evidence")?;
            set_dacl_with_extra(&path, "(A;;0x00100004;;;AN)")?;
            // This verifies the policy mask, not a successful anonymous write.
            // The prepared medium-token fixture cannot authorize lowering its
            // integrity label; retain that runtime limit instead of changing
            // host protection or provisioning a different account.
            let expected = fs::read(&path)?;
            assert_eq!(expected, b"original evidence");
            let error = FileJournal::open_existing_retained(&root, leaf)
                .err()
                .ok_or_else(refused)?;
            assert_eq!(
                error.failure().stage,
                super::super::JournalOpenStage::Validate
            );
            assert!(error.into_evidence().is_some());
            assert_eq!(fs::read(&path)?, expected);
        }
        Ok(())
    }

    struct AnonymousImpersonation {
        active: bool,
    }
    impl AnonymousImpersonation {
        fn revert(mut self) -> io::Result<()> {
            // SAFETY: this guard owns the current test thread's impersonation.
            if unsafe { RevertToSelf() } == 0 {
                return Err(io::Error::last_os_error());
            }
            self.active = false;
            Ok(())
        }
    }
    impl Drop for AnonymousImpersonation {
        fn drop(&mut self) {
            if self.active {
                // SAFETY: a failed early test path still relinquishes impersonation.
                unsafe { RevertToSelf() };
            }
        }
    }

    #[test]
    fn anonymous_principal_cannot_open_private_journal_but_can_open_explicit_fixture()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = tempfile::tempdir()?;
        let root = JournalRoot::open_private(fixture.path())?;
        drop(FileJournal::create_new(&root, "active.drj")?);
        drop(FileJournal::create_new(&root, "anonymous.drj")?);
        // A shared fixture parent isolates the distinct leaf ACLs from directory
        // traversal checks. The production private-parent policy is unchanged.
        set_dacl(root.path(), true)?;
        set_dacl(&root.path().join("anonymous.drj"), true)?;
        let process_sid = current_sid()?;

        // SAFETY: GetCurrentThread returns this test thread's pseudo-handle.
        let thread = unsafe { GetCurrentThread() };
        let mut preexisting = ptr::null_mut();
        // SAFETY: this read-only token query checks the test's initial identity.
        let had_token = unsafe { OpenThreadToken(thread, TOKEN_QUERY, 1, &mut preexisting) };
        assert_eq!(had_token, 0);
        assert_eq!(io::Error::last_os_error().raw_os_error(), Some(1008));
        // SAFETY: impersonation is reverted by the guard on every exit path.
        if unsafe { ImpersonateAnonymousToken(thread) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let impersonation = AnonymousImpersonation { active: true };
        // GetCurrentThreadEffectiveToken is an SDK inline returning -6; this
        // Windows 8+ pseudo-handle grants query rights without reopening the
        // anonymous token's separately protected object DACL.
        // SAFETY: the documented pseudo-handle is valid on this thread and is
        // borrowed, so it will never be passed to CloseHandle.
        let token =
            unsafe { std::os::windows::io::BorrowedHandle::borrow_raw((-6_isize) as *mut c_void) };
        let actual = token_sid(&token)?;
        let expected = well_known(WinAnonymousSid)?;
        // SAFETY: both SIDs are owned and live.
        assert_eq!(unsafe { EqualSid(actual.ptr(), process_sid.ptr()) }, 0);
        // SAFETY: both SIDs are owned and live.
        assert_eq!(unsafe { EqualSid(actual.ptr(), expected.ptr()) }, 1);
        let parent = root.retained_file_for_test();
        let access = FILE_READ_DATA | READ_CONTROL | SYNCHRONIZE;
        assert!(
            windows_native::open_relative(
                parent,
                &"active.drj".encode_utf16().collect::<Vec<_>>(),
                access,
                SHARE_NO_DELETE,
                FILE_OPEN,
                FILE_OPTIONS
            )
            .is_err()
        );
        let public = windows_native::open_relative(
            parent,
            &"anonymous.drj".encode_utf16().collect::<Vec<_>>(),
            access,
            SHARE_NO_DELETE,
            FILE_OPEN,
            FILE_OPTIONS,
        )
        .map_err(|error| io::Error::other(format!("anonymous positive open: {error}")))?;
        drop(public);
        impersonation.revert()?;
        let mut restored = ptr::null_mut();
        // SAFETY: after successful RevertToSelf this thread has no token.
        let has_token = unsafe { OpenThreadToken(thread, TOKEN_QUERY, 1, &mut restored) };
        assert_eq!(has_token, 0);
        assert_eq!(io::Error::last_os_error().raw_os_error(), Some(1008));
        let after = current_sid()?;
        // SAFETY: process-token SIDs are owned and live.
        assert_eq!(unsafe { EqualSid(after.ptr(), process_sid.ptr()) }, 1);
        Ok(())
    }

    #[test]
    fn shared_new_export_denies_anonymous_stage_access_until_publication()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = tempfile::tempdir()?;
        set_dacl(fixture.path(), true)?;
        let parent = OpenOptions::new()
            .access_mode(DIRECTORY_ACCESS)
            .share_mode(SHARE_NO_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(fixture.path())?;
        let destination = fixture.path().join("shared.txt");
        let target = windows_native::prepare_text_export_target(&destination)?;
        let bytes = b"intentionally shared final export";
        windows_native::write_text_export_target_with_before_commit(target, bytes, || {
            let entries = fs::read_dir(fixture.path())?.collect::<io::Result<Vec<_>>>()?;
            assert_eq!(entries.len(), 1);
            let stage = entries[0].file_name().encode_wide().collect::<Vec<_>>();
            // SAFETY: the test owns this thread; the guard restores impersonation.
            if unsafe { ImpersonateAnonymousToken(GetCurrentThread()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let impersonation = AnonymousImpersonation { active: true };
            for access in [FILE_READ_DATA, FILE_WRITE_DATA, DELETE] {
                assert!(
                    windows_native::open_relative(
                        &parent,
                        &stage,
                        access | SYNCHRONIZE,
                        SHARE_NO_DELETE
                            | windows_sys::Win32::Storage::FileSystem::FILE_SHARE_DELETE,
                        FILE_OPEN,
                        FILE_OPTIONS,
                    )
                    .is_err()
                );
            }
            impersonation.revert()
        })?;
        // A positive control checks the deliberately inherited final permissions
        // through the same retained directory and genuinely different principal.
        // SAFETY: the test owns this thread; the guard restores impersonation.
        if unsafe { ImpersonateAnonymousToken(GetCurrentThread()) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let impersonation = AnonymousImpersonation { active: true };
        let mut published = windows_native::open_relative(
            &parent,
            &"shared.txt".encode_utf16().collect::<Vec<_>>(),
            FILE_READ_DATA | SYNCHRONIZE,
            SHARE_NO_DELETE | windows_sys::Win32::Storage::FileSystem::FILE_SHARE_DELETE,
            FILE_OPEN,
            FILE_OPTIONS,
        )?;
        let mut actual = Vec::new();
        std::io::Read::read_to_end(&mut published, &mut actual)?;
        assert_eq!(actual, bytes);
        drop(published);
        impersonation.revert()?;
        Ok(())
    }
}
