//! Atomic publication via pinned directory descriptors.

use std::ffi::OsStr;
use std::fs::{File, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use rustix::fs::{AtFlags, Mode, OFlags, fsync, openat, renameat, unlinkat};
use rustix::io::Errno;

use crate::directory::{OPEN_DIR, walk_dirs};

const STAGING_MODE: u32 = 0o600;

/// Selects how an atomic write handles an existing destination entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PublishMode {
    /// Replace the destination entry. A destination symlink itself is replaced.
    Replace,
    /// Refuse every existing destination entry, including dangling symlinks.
    NoReplace,
}

/// Renames an entry into an absent destination within the same filesystem.
///
/// Names must be single components relative to their directory descriptors.
/// The kernel returns `AlreadyExists` if the destination is occupied.
/// Linux uses `renameat2(RENAME_NOREPLACE)` and macOS uses
/// `renameatx_np(RENAME_EXCL)`, the descriptor-relative form of `renamex_np`.
/// Unavailable operations fail closed. The rename moves the source entry
/// itself, including if it is a symlink, and leaves synchronization to the caller.
pub fn rename_noreplace_at(
    source_dir: impl AsFd,
    source: &OsStr,
    destination_dir: impl AsFd,
    destination: &OsStr,
) -> io::Result<()> {
    validate_name(source)?;
    validate_name(destination)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::fs::{RenameFlags, renameat_with};

        // rustix owns the platform syscall boundary and borrows both live descriptors.
        renameat_with(
            source_dir,
            source,
            destination_dir,
            destination,
            RenameFlags::NOREPLACE,
        )
        .map_err(|error| match error {
            Errno::NOSYS | Errno::OPNOTSUPP => {
                io::Error::new(ErrorKind::Unsupported, io::Error::from(error))
            }
            // EEXIST converts to AlreadyExists and keeps the original errno.
            _ => error.into(),
        })
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (source_dir, destination_dir);
        Err(io::Error::new(
            ErrorKind::Unsupported,
            "exclusive rename is unavailable",
        ))
    }
}

/// Path wrapper for [rename_noreplace_at]. Opens both parents without
/// following symlinks or accepting parent components.
pub fn rename_noreplace(source: &Path, destination: &Path) -> io::Result<()> {
    let (source_dir, source) = open_parent(source)?;
    let (destination_dir, destination) = open_parent(destination)?;
    rename_noreplace_at(&source_dir, source, &destination_dir, destination)
}

/// Writes and syncs a same-directory temporary file, publishes it and syncs its directory.
///
/// `name` must be a single filename in the open directory. `mode` is the exact
/// final Unix permission mask (0000–0777, typically 0600). The temporary is
/// created exclusively at mode 0600 or stricter and opened without following links.
/// The caller must trust users with write access to the directory.
///
/// A failed write or rename leaves the destination unchanged and attempts to
/// remove the temporary entry. If directory sync fails after a successful
/// rename, the destination is already visible and crash durability is unknown.
pub fn atomic_write_at(
    directory: &File,
    name: &OsStr,
    bytes: &[u8],
    mode: u32,
    publish: PublishMode,
) -> io::Result<()> {
    validate_name(name)?;
    if mode & !0o777 != 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "expected a Unix permission mask",
        ));
    }
    let (mut file, mut temporary) = create_temporary(directory, name)?;
    if file.metadata()?.permissions().mode() & (0o7777 & !STAGING_MODE) != 0 {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "temporary file mode exceeds 0600",
        ));
    }
    file.write_all(bytes)?;
    file.set_permissions(Permissions::from_mode(mode))?;
    if file.metadata()?.permissions().mode() & 0o7777 != mode {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "filesystem did not apply file mode",
        ));
    }
    fsync(&file)?;
    match publish {
        PublishMode::Replace => renameat(directory, &temporary.name, directory, name)?,
        PublishMode::NoReplace => {
            rename_noreplace_at(directory, OsStr::new(&temporary.name), directory, name)?;
        }
    }
    temporary.published = true;
    Ok(fsync(directory)?)
}

/// Path wrapper for [atomic_write_at]. Opens the existing parent without
/// following symlinks or accepting parent components.
pub fn atomic_write(path: &Path, bytes: &[u8], mode: u32, publish: PublishMode) -> io::Result<()> {
    let (directory, name) = open_parent(path)?;
    let directory = File::from(openat(directory, ".", OPEN_DIR, Mode::empty())?);
    atomic_write_at(&directory, name, bytes, mode, publish)
}

/// Opens the existing parent and preserves the exact final name spelling.
fn open_parent(path: &Path) -> io::Result<(OwnedFd, &OsStr)> {
    let name = path
        .as_os_str()
        .as_bytes()
        .rsplit(|&byte| byte == b'/')
        .next()
        .unwrap_or_default();
    let name = OsStr::from_bytes(name);
    validate_name(name)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "expected a file path"))?;
    Ok((walk_dirs(parent, false)?, name))
}

/// Requires an exact basename so an absolute or nested path cannot bypass the descriptor.
fn validate_name(name: &OsStr) -> io::Result<()> {
    let bytes = name.as_bytes();
    if matches!(bytes, b"" | b"." | b"..") || bytes.contains(&b'/') || bytes.contains(&0) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "expected a single filename",
        ));
    }
    Ok(())
}

/// Owns cleanup of a staged name until a rename succeeds.
struct Temporary<'a> {
    directory: &'a File,
    name: String,
    published: bool,
}

impl Drop for Temporary<'_> {
    /// Best-effort cleanup preserves the original operation error.
    fn drop(&mut self) {
        if !self.published {
            let _ = unlinkat(self.directory, &self.name, AtFlags::empty());
        }
    }
}

/// Creates a random sibling without adopting or cleaning up competing entries.
fn create_temporary<'a>(
    directory: &'a File,
    destination: &OsStr,
) -> io::Result<(File, Temporary<'a>)> {
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    for _ in 0..16 {
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(io::Error::other)?;
        let name = format!(".agent-mcp-{:032x}", u128::from_ne_bytes(random));
        if destination.as_bytes().eq_ignore_ascii_case(name.as_bytes()) {
            continue;
        }
        match openat(
            directory,
            &name,
            flags,
            Mode::from_bits_retain(crate::raw_mode(STAGING_MODE)),
        ) {
            Ok(fd) => {
                return Ok((
                    File::from(fd),
                    Temporary {
                        directory,
                        name,
                        published: false,
                    },
                ));
            }
            Err(Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(io::Error::other(
        "could not allocate a unique temporary file",
    ))
}
