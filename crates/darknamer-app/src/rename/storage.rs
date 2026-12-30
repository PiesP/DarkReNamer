//! Select the recovery capability before opening (or cleaning) either journal.
//! A legacy chain with an over-broad ancestor can veto startup, never authorize replay.
use super::{
    JournalRoot, file_journal::validate_file_type, private_state::PrivateState, windows_native,
};
use crate::i18n::runtime::{self as text, Text};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use windows_sys::Wdk::Storage::FileSystem::{FILE_OPEN, FILE_OPEN_REPARSE_POINT};
use windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;

pub(crate) const ACTIVE: &str = "active.drj";
pub(crate) const CANDIDATE: &str = "candidate.drj";
const LOCK: &str = "runtime.lock";
const PEER: &str = "peer.id";
const PROFILE: &str = ".DarkReNamer";

fn mismatch() -> io::Error {
    io::Error::other(Text::StorageMismatch.get())
}

#[cfg(test)]
pub(crate) fn profile_path(profile: &Path) -> PathBuf {
    profile.join(PROFILE).join("journal")
}

// Only a missing final component counts as absence, including for zero-byte
// candidates. Do not request write access or follow a reparse point to probe.
fn present(parent: &File, leaf: &str) -> io::Result<bool> {
    match windows_native::open_relative(
        parent,
        &leaf.encode_utf16().collect::<Vec<_>>(),
        FILE_READ_ATTRIBUTES,
        0,
        FILE_OPEN,
        FILE_OPEN_REPARSE_POINT,
    ) {
        Ok(_) => Ok(true),
        Err(e) if e.raw_os_error() == Some(2) => Ok(false),
        Err(e) => Err(e),
    }
}

pub(crate) fn profile_in_use(base: &Path) -> io::Result<bool> {
    let policy = PrivateState::new()?;
    let mut chain = policy.open_ancestors(base, None)?;
    for name in [PROFILE, "journal"] {
        let parent = chain.last().ok_or_else(mismatch)?;
        let dir = match policy.open_directory(parent, name.as_ref(), false) {
            Err(e) if e.raw_os_error() == Some(2) => return Ok(false),
            result => result?,
        };
        policy.validate(&dir, false, true)?;
        chain.push(dir);
    }
    let parent = chain.last().ok_or_else(mismatch)?;
    Ok(present(parent, PEER)? || present(parent, ACTIVE)? || present(parent, CANDIDATE)?)
}

struct Location {
    path: PathBuf,
    chain: Vec<File>,
    veto_only: bool,
    lock: File,
}

impl Location {
    fn open(
        policy: &PrivateState,
        base: &Path,
        app: &str,
        allow_veto: bool,
        create: bool,
    ) -> io::Result<Self> {
        let mut veto_only = false;
        let chain = policy.open_chain(base, app, allow_veto.then_some(&mut veto_only), create)?;
        let parent = chain.last().ok_or_else(mismatch)?;
        let lock = (|| match policy.open_file(parent, LOCK) {
            Err(e)
                if e.raw_os_error() == Some(2)
                    && create
                    && !veto_only
                    && !present(parent, PEER)? =>
            {
                policy.create_file(parent, LOCK)
            }
            result => result,
        })()
        .map_err(|e| io::Error::other(text::runtime_lock_failed(&e)))?;
        checked_file(policy, &lock)?;
        Ok(Self {
            path: base.join(app).join("journal"),
            chain,
            veto_only,
            lock,
        })
    }

    fn parent(&self) -> io::Result<&File> {
        self.chain.last().ok_or_else(mismatch)
    }

    fn occupied(&self) -> io::Result<bool> {
        Ok(present(self.parent()?, ACTIVE)? || present(self.parent()?, CANDIDATE)?)
    }

    fn identity(&self) -> io::Result<[u8; 24]> {
        let id = windows_native::file_identity(&self.lock)?;
        let mut bytes = [0; 24];
        bytes[..8].copy_from_slice(&id.volume.to_le_bytes());
        bytes[8..].copy_from_slice(&id.file_id.to_le_bytes());
        Ok(bytes)
    }

    fn bind(&self, policy: &PrivateState, peer: &Self, create: bool) -> io::Result<File> {
        let expected = peer.identity()?;
        let parent = self.parent()?;
        match policy.open_file(parent, PEER) {
            Err(e) if e.raw_os_error() == Some(2) && create => {
                let mut file = policy.create_file(parent, PEER)?;
                checked_file(policy, &file)?;
                file.write_all(&expected)?;
                file.sync_all()?;
                Ok(file)
            }
            Ok(mut file) => {
                checked_file(policy, &file)?;
                let mut found = [0; 24];
                if file.metadata()?.len() != 24
                    || file.read_exact(&mut found).is_err()
                    || found != expected
                {
                    return Err(mismatch());
                }
                Ok(file)
            }
            Err(e) if e.raw_os_error() == Some(2) => Err(mismatch()),
            Err(e) => Err(e),
        }
    }

    fn journal_root(&self) -> io::Result<JournalRoot> {
        if self.veto_only {
            return Err(mismatch());
        }
        JournalRoot::from_private_chain(
            self.path.clone(),
            self.chain
                .iter()
                .map(File::try_clone)
                .collect::<io::Result<_>>()?,
        )
    }
}

fn checked_file(policy: &PrivateState, file: &File) -> io::Result<()> {
    validate_file_type(file).map_err(io::Error::other)?;
    if !windows_native::file_is_single_linked(file)? {
        return Err(mismatch());
    }
    policy.validate(file, false, false)
}

pub(crate) struct RuntimeLocks {
    // Apply must not rename either binding, including as a user-selected input.
    _bindings: Option<[File; 2]>,
    profile: Option<Location>,
    legacy: Location,
}

pub(crate) fn select(
    local: &Path,
    profile: Option<&Path>,
    enroll: bool,
) -> io::Result<(JournalRoot, RuntimeLocks)> {
    let policy = PrivateState::new()?;
    let create = match profile {
        None => true,
        Some(base) => enroll && !profile_in_use(base)?,
    };
    let legacy = Location::open(&policy, local, "DarkReNamer", profile.is_some(), create)?;
    let paired = present(legacy.parent()?, PEER)?;
    let Some(profile) = profile else {
        if paired || enroll {
            return Err(mismatch());
        }
        return Ok((
            legacy.journal_root()?,
            RuntimeLocks {
                _bindings: None,
                profile: None,
                legacy,
            },
        ));
    };
    let previous = legacy.occupied()?;
    if previous && (legacy.veto_only || !paired) {
        return Err(io::Error::other(Text::StorageOccupied.get()));
    }
    if !paired && !enroll {
        return Err(mismatch());
    }
    let new = Location::open(&policy, profile, PROFILE, false, !paired)?;
    if new.occupied()? && (previous || !paired) {
        return Err(io::Error::other(Text::StorageOccupied.get()));
    }
    // Publish the profile side first. Interrupted enrollment must be retried
    // explicitly, never silently redirected or allowed to replace a binding.
    let bindings = [
        new.bind(&policy, &legacy, !paired)?,
        legacy.bind(&policy, &new, !paired)?,
    ];
    let recovery = if previous { &legacy } else { &new };
    Ok((
        recovery.journal_root()?,
        RuntimeLocks {
            _bindings: Some(bindings),
            profile: Some(new),
            legacy,
        },
    ))
}

impl RuntimeLocks {
    pub(crate) fn preferences_root(&self) -> &Path {
        &self.profile.as_ref().unwrap_or(&self.legacy).path
    }

    // A trusted legacy recovery can finish within this session. Keep both
    // chains pinned and direct the next transaction to the enrolled location.
    pub(crate) fn prepare_apply(&self, root: &mut JournalRoot) -> io::Result<()> {
        if let Some(profile) = &self.profile {
            if self.legacy.occupied()? || profile.occupied()? {
                return Err(io::Error::other(Text::StorageOccupied.get()));
            }
            if root.path() != profile.path {
                *root = profile.journal_root()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn empty_profile_is_inert_and_missing_paired_directories_are_not_recreated() -> io::Result<()> {
        let local = tempfile::tempdir()?;
        let home = tempfile::tempdir()?;
        let profile = Some(home.path());
        assert!(!profile_in_use(home.path())?);
        let path = profile_path(home.path());
        drop(PrivateState::new()?.open_chain(home.path(), PROFILE, None, true)?);
        assert!(!profile_in_use(home.path())?);
        let (root, locks) = select(local.path(), profile, true)?;
        drop((root, locks));
        assert!(profile_in_use(home.path())?);
        for dir in [path, local.path().join("DarkReNamer/journal")] {
            let moved = dir.with_file_name("moved");
            fs::rename(&dir, &moved)?;
            assert!(select(local.path(), profile, false).is_err());
            assert!(!dir.exists());
            fs::rename(&moved, dir)?;
        }
        Ok(())
    }

    #[test]
    fn enrollment_and_restart_hold_both_locks_and_pin_both_identities() -> io::Result<()> {
        let local = tempfile::tempdir()?;
        let home = tempfile::tempdir()?;
        let local = local.path();
        let profile = Some(home.path());
        let old = JournalRoot::open_private_io(local)?;
        let lock = old.acquire_runtime_lock(LOCK).map_err(io::Error::other)?;
        assert!(select(local, profile, true).is_err());
        assert!(!profile_path(home.path()).exists());
        drop(lock);
        let (root, locks) = select(local, profile, true)?;
        assert_eq!(root.path(), profile_path(home.path()));
        assert!(old.acquire_runtime_lock(LOCK).is_err());
        assert!(root.acquire_runtime_lock(LOCK).is_err());
        for dir in [old.path(), root.path()] {
            assert!(fs::rename(dir.join(PEER), dir.join("moved")).is_err());
        }
        assert!(select(local, None, false).is_err());
        drop(locks);
        assert!(select(local, None, false).is_err());
        let held = root.acquire_runtime_lock(LOCK).map_err(io::Error::other)?;
        assert!(select(local, profile, false).is_err());
        drop(held);
        assert_eq!(select(local, profile, false)?.0.path(), root.path());
        for path in [root.path(), old.path()] {
            fs::rename(path.join(LOCK), path.join("original"))?;
            assert!(select(local, profile, true).is_err());
            assert!(!path.join(LOCK).exists());
            fs::write(path.join(LOCK), b"replacement")?;
            assert!(select(local, profile, false).is_err());
            fs::remove_file(path.join(LOCK))?;
            fs::rename(path.join("original"), path.join(LOCK))?;
        }
        fs::write(root.path().join(PEER), b"partial")?;
        assert!(select(local, profile, true).is_err());
        assert_eq!(fs::read(root.path().join(PEER))?, b"partial");
        Ok(())
    }

    #[test]
    fn existing_records_precede_switch_and_conflicts_precede_cleanup() -> io::Result<()> {
        let local = tempfile::tempdir()?;
        let home = tempfile::tempdir()?;
        let local = local.path();
        let profile = Some(home.path());
        let (old, lock) = select(local, None, false)?;
        drop(lock);
        for leaf in [ACTIVE, CANDIDATE] {
            fs::write(old.path().join(leaf), b"preserve")?;
            assert!(select(local, profile, true).is_err());
            assert!(!profile_path(home.path()).exists());
            assert_eq!(fs::read(old.path().join(leaf))?, b"preserve");
            fs::remove_file(old.path().join(leaf))?;
        }
        let (new, lock) = select(local, profile, true)?;
        drop(lock);
        fs::write(old.path().join(ACTIVE), b"prior")?;
        let (mut selected, locks) = select(local, profile, false)?;
        assert_eq!(selected.path(), old.path());
        assert_eq!(locks.preferences_root(), new.path());
        assert!(locks.prepare_apply(&mut selected).is_err());
        fs::remove_file(old.path().join(ACTIVE))?;
        locks.prepare_apply(&mut selected)?;
        assert_eq!(selected.path(), new.path());
        drop(locks);
        fs::write(old.path().join(ACTIVE), b"prior")?;
        fs::write(new.path().join(CANDIDATE), [])?;
        assert!(select(local, profile, false).is_err());
        assert_eq!(fs::read(old.path().join(ACTIVE))?, b"prior");
        assert_eq!(fs::metadata(new.path().join(CANDIDATE))?.len(), 0);
        Ok(())
    }
}
