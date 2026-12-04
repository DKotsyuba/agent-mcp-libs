//! Optional private test directories on tmpfs.

use crate::{Result, helper};
#[cfg(unix)]
use std::process::Stdio;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Product policy for test temporary storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScratchConfig {
    /// Attempt private scratch on `/dev/shm` when the host supports it.
    pub use_tmpfs: bool,
}

impl Default for ScratchConfig {
    /// Prefers tmpfs, subject to the environment opt-out and capability checks.
    fn default() -> Self {
        Self { use_tmpfs: true }
    }
}

/// Private directory for test temporaries on tmpfs (`/dev/shm`), so
/// filesystem-heavy tests avoid slow disk sync. Tests keep the inherited `TMPDIR`
/// when tmpfs is absent, cannot execute files, has less than 1 GiB free, or
/// `XTASK_TEST_TMPFS=0` is set. The directory is removed on drop; directories
/// left by exited runs of the same PID namespace are removed on the next start.
#[derive(Debug)]
pub struct TestScratch(Option<PathBuf>);

impl TestScratch {
    /// Creates a fresh `0700` directory, or none when tmpfs is unsuitable.
    pub fn create() -> Self {
        Self::with_config(ScratchConfig::default())
    }

    /// Creates optional scratch with the caller's tmpfs preference.
    pub fn with_config(config: ScratchConfig) -> Self {
        if !config.use_tmpfs
            || std::env::var_os("XTASK_TEST_TMPFS").is_some_and(|value| value == "0")
        {
            return Self(None);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let base = Path::new("/dev/shm");
            if base.is_dir() {
                let namespace = pid_namespace();
                remove_stale_in_namespace(base, &namespace);
                let dir = base.join(format!(
                    "xtask-{}-{namespace}-{}",
                    std::process::id(),
                    random_suffix()
                ));
                if fs::DirBuilder::new().mode(0o700).create(&dir).is_ok() {
                    if scratch_usable(&dir) {
                        return Self(Some(dir));
                    }
                    drop(fs::remove_dir_all(&dir));
                }
            }
        }
        Self(None)
    }

    /// Runs Cargo with optional overrides for `TMPDIR`, `TMP` and `TEMP`.
    pub fn cargo(&self, root: &Path, args: &[&str]) -> Result<()> {
        eprintln!("xtask: cargo {}", args.join(" "));
        let mut command = helper(root, "cargo");
        command.args(args);
        if let Some(dir) = &self.0 {
            for name in ["TMPDIR", "TMP", "TEMP"] {
                command.env(name, dir);
            }
        }
        if !command.status()?.success() {
            return Err("cargo failed".into());
        }
        Ok(())
    }
}

impl Drop for TestScratch {
    fn drop(&mut self) {
        if let Some(dir) = &self.0 {
            owner_writable(dir);
            // Best effort: a leftover is removed by the next run's stale cleanup.
            drop(fs::remove_dir_all(dir));
        }
    }
}

/// True when a script in `dir` can execute and at least 1 GiB is free there.
/// The caller must own the private directory and exclude concurrent writers.
#[cfg(unix)]
pub fn scratch_usable(dir: &Path) -> bool {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let Ok(dir) = dir.canonicalize() else {
        return false;
    };
    let probe = dir.join("probe");
    let Ok(mut script) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&probe)
    else {
        return false;
    };
    let written = script.write_all(b"#!/bin/sh\nexit 0\n").is_ok();
    drop(script);
    let executes = written
        && helper(&dir, &probe)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
    drop(fs::remove_file(&probe));
    // POSIX `df -Pk`: the second line's fourth column is the free space in KiB.
    let free_kib = helper(&dir, "df")
        .arg("-Pk")
        .arg(&dir)
        .output()
        .ok()
        .and_then(|output| {
            String::from_utf8(output.stdout)
                .ok()?
                .lines()
                .nth(1)?
                .split_whitespace()
                .nth(3)?
                .parse::<u64>()
                .ok()
        });
    executes && free_kib.is_some_and(|kib| kib >= 1024 * 1024)
}

/// The inode of this process's PID namespace (`/proc/self/ns/pid`), or `0`
/// when unavailable, so stale cleanup never judges another namespace's PIDs.
#[cfg(unix)]
fn pid_namespace() -> String {
    fs::read_link("/proc/self/ns/pid")
        .ok()
        .and_then(|link| {
            link.to_str()?
                .strip_prefix("pid:[")?
                .strip_suffix(']')
                .map(str::to_owned)
        })
        .filter(|inode| !inode.is_empty() && inode.bytes().all(|byte| byte.is_ascii_digit()))
        .unwrap_or_else(|| "0".to_owned())
}

/// Sixteen hex digits from `/dev/urandom`, falling back to the clock.
#[cfg(unix)]
fn random_suffix() -> String {
    use std::io::Read as _;
    let mut bytes = [0_u8; 8];
    let random = fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    if random.is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        bytes = (nanos as u64).to_le_bytes();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Removes this user's scratch directories from the same PID namespace whose
/// creating process has exited. Use only with a base reserved for xtask scratch.
#[cfg(unix)]
pub fn remove_stale_scratch(base: &Path) {
    remove_stale_in_namespace(base, &pid_namespace());
}

/// Sweeps matching directories using an already observed PID namespace.
#[cfg(unix)]
fn remove_stale_in_namespace(base: &Path, namespace: &str) {
    use std::os::unix::fs::MetadataExt;
    if namespace == "0" {
        return;
    }
    // A procfs mounted for an outer namespace can use different PID numbers.
    if !fs::read_link("/proc/self")
        .is_ok_and(|pid| pid == Path::new(&std::process::id().to_string()))
    {
        return;
    }
    let Ok(me) = fs::metadata("/proc/self") else {
        return;
    };
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let mut parts = name
            .to_str()
            .and_then(|name| name.strip_prefix("xtask-"))
            .unwrap_or_default()
            .split('-');
        let (Some(pid), Some(owner_namespace), Some(suffix), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        // Only a canonical decimal PID names a process; `0` means the namespace
        // is unknown, so nothing can be judged stale.
        if !pid
            .parse::<u32>()
            .is_ok_and(|value| value > 0 && value.to_string() == pid)
            || owner_namespace != namespace
            || suffix.len() != 16
            || !suffix
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            continue;
        }
        let owned = entry
            .metadata()
            .is_ok_and(|meta| meta.is_dir() && meta.uid() == me.uid());
        if owned && matches!(Path::new("/proc").join(pid).try_exists(), Ok(false)) {
            owner_writable(&entry.path());
            drop(fs::remove_dir_all(entry.path()));
        }
    }
}

/// Restores owner access on directories so read-only trees left by tests
/// do not block removal.
pub fn owner_writable(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if !fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.is_dir()) {
            return;
        }
        drop(fs::set_permissions(dir, fs::Permissions::from_mode(0o700)));
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    owner_writable(&entry.path());
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// Only dead PIDs in the current namespace and current name format are swept.
    #[test]
    fn stale_sweep_checks_identity_and_format() -> Result<()> {
        let base = tempfile::tempdir()?;
        let namespace = pid_namespace();
        assert_ne!(namespace, "0");
        let suffix = random_suffix();
        assert_eq!(suffix.len(), 16);
        assert!(suffix.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let stale = base
            .path()
            .join(format!("xtask-4294967295-{namespace}-{suffix}"));
        let live = base
            .path()
            .join(format!("xtask-{}-{namespace}-{suffix}", std::process::id()));
        let foreign = base.path().join(format!("xtask-4294967295-0-{suffix}"));
        let legacy = base.path().join("xtask-4294967295-123456789");
        let malformed = base
            .path()
            .join(format!("xtask-4294967295-{namespace}-oops"));
        for dir in [&stale, &live, &foreign, &legacy, &malformed] {
            fs::create_dir(dir)?;
        }
        remove_stale_in_namespace(base.path(), "0");
        assert!(stale.is_dir());
        remove_stale_scratch(base.path());
        assert!(!stale.exists());
        for dir in [&live, &foreign, &legacy, &malformed] {
            assert!(dir.is_dir());
        }
        Ok(())
    }

    /// The caller can keep scratch disabled regardless of host tmpfs capabilities.
    #[test]
    fn product_can_keep_inherited_temp() {
        assert!(
            TestScratch::with_config(ScratchConfig { use_tmpfs: false })
                .0
                .is_none()
        );
    }
}
