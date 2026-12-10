//! Descriptor-based directory traversal and mode checks.

use std::ffi::OsStr;
use std::fs::{File, Permissions};
use std::io::{self, ErrorKind};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path};

use rustix::fs::{CWD, Mode, OFlags, mkdirat, openat};
use rustix::io::Errno;

use crate::effective_uid;

pub(super) const OPEN_DIR: OFlags = OFlags::CLOEXEC
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW);
#[cfg(target_os = "linux")]
const WALK_DIR: OFlags = OPEN_DIR.union(OFlags::PATH);
#[cfg(not(target_os = "linux"))]
const WALK_DIR: OFlags = OPEN_DIR;
const PRIVATE_MODE: u32 = 0o700;

/// Mode required for an existing directory owned by the effective user.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirectoryPolicy {
    /// Require exactly 0700, including clear special mode bits.
    RefuseUnlessExact,
    /// Require no group or other permission bits.
    OwnerOnly,
    /// Require no group or other write bits. Reading and traversal may be shared.
    RejectGroupOtherWrite,
    /// Change the target mode to exactly 0700 if it differs.
    CreateOrRepair,
}

/// Controls which missing directories may be created.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirectoryAction {
    /// Require the target and parents to exist.
    Existing,
    /// Allow creation of the target directory only.
    Create,
    /// Allow creation of the target and missing parents.
    CreateParents,
}

/// Opens a real directory owned by the effective user under the selected policy.
///
/// Returns an open directory handle for metadata or relative I/O. Each path
/// component is opened without following symlinks. The path must name a child
/// directory and contain no `..` components. Existing ancestors are assumed
/// trusted and their ownership and modes are left alone.
///
/// New directories are created with at most 0700 and normalized through their
/// descriptors to exactly 0700. Existing directories are chmodded only when
/// the caller explicitly selects repair for the target. An unreadable directory
/// can fail to open before validation or repair. Creation does not sync parents.
pub fn private_dir(
    path: &Path,
    policy: DirectoryPolicy,
    action: DirectoryAction,
) -> io::Result<File> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "expected a directory name"))?;
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "directory path contains NUL",
        ));
    }
    let parent = walk_dirs(parent, action == DirectoryAction::CreateParents)?;
    let (fd, created) = open_dir(&parent, name, OPEN_DIR, action != DirectoryAction::Existing)?;
    let directory = File::from(fd);
    check_mode(&directory, policy, created)?;
    Ok(directory)
}

/// Opens each component relative to the preceding live descriptor.
pub(super) fn walk_dirs(path: &Path, create: bool) -> io::Result<OwnedFd> {
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "parent components are not allowed",
        ));
    }
    let start = if path.is_absolute() { "/" } else { "." };
    let mut directory = openat(CWD, start, WALK_DIR, Mode::empty())?;
    for part in path.components() {
        if let Component::Normal(name) = part {
            let (child, created) = open_dir(&directory, name, WALK_DIR, create)?;
            if created {
                let child = File::from(child);
                check_mode(&child, DirectoryPolicy::RefuseUnlessExact, true)?;
                directory = child.into();
            } else {
                directory = child;
            }
        }
    }
    Ok(directory)
}

/// Opens a child and reports whether this call created it.
fn open_dir(
    parent: &impl AsFd,
    name: &OsStr,
    flags: OFlags,
    create: bool,
) -> io::Result<(OwnedFd, bool)> {
    match openat(parent, name, flags, Mode::empty()) {
        Ok(fd) => return Ok((fd, false)),
        Err(Errno::NOENT) if create => {}
        Err(error) => return Err(error.into()),
    }
    let created = match mkdirat(
        parent,
        name,
        Mode::from_bits_retain(crate::raw_mode(PRIVATE_MODE)),
    ) {
        Ok(()) => true,
        Err(Errno::EXIST) => false,
        Err(error) => return Err(error.into()),
    };
    // A new directory needs a descriptor that supports chmod.
    let flags = if created { OPEN_DIR } else { flags };
    Ok((openat(parent, name, flags, Mode::empty())?, created))
}

/// Checks ownership before consulting policy or changing the pinned inode.
fn check_mode(directory: &File, policy: DirectoryPolicy, created: bool) -> io::Result<()> {
    let metadata = directory.metadata()?;
    if metadata.uid() != effective_uid() {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "directory belongs to another user",
        ));
    }
    let mut mode = metadata.mode() & 0o7777;
    if mode != PRIVATE_MODE && (created || policy == DirectoryPolicy::CreateOrRepair) {
        directory.set_permissions(Permissions::from_mode(PRIVATE_MODE))?;
        mode = directory.metadata()?.mode() & 0o7777;
    }
    let policy = if created {
        DirectoryPolicy::RefuseUnlessExact
    } else {
        policy
    };
    let valid = match policy {
        DirectoryPolicy::RefuseUnlessExact | DirectoryPolicy::CreateOrRepair => {
            mode == PRIVATE_MODE
        }
        DirectoryPolicy::OwnerOnly => mode & 0o077 == 0,
        DirectoryPolicy::RejectGroupOtherWrite => mode & 0o022 == 0,
    };
    if valid {
        Ok(())
    } else {
        Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "directory mode violates policy",
        ))
    }
}
