//! Exercises the public I/O contracts on real directories and file descriptors.

use std::io::{self, Cursor, ErrorKind, Read};

use agent_mcp_fs::read_bounded;

/// Checks both sides of the limit and the overflow boundary.
#[test]
fn bounded_read_checks_eof_and_reads_only_one_extra_byte() -> io::Result<()> {
    assert_eq!(read_bounded(&b""[..], 0)?, b"");
    assert_eq!(read_bounded(&b"abc"[..], 3)?, b"abc");
    assert_eq!(read_bounded(&b"abc"[..], u64::MAX)?, b"abc");
    assert_eq!(
        read_bounded(&b"a"[..], 0).err().map(|e| e.kind()),
        Some(ErrorKind::InvalidData)
    );

    let mut input = Cursor::new(b"abcde");
    assert_eq!(
        read_bounded(&mut input, 2).err().map(|e| e.kind()),
        Some(ErrorKind::InvalidData)
    );
    assert_eq!(input.position(), 3);
    Ok(())
}

/// Preserves a reader's error instead of reporting overflow or returning partial bytes.
#[test]
fn bounded_read_propagates_io_error() {
    struct Broken;

    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::from(ErrorKind::BrokenPipe))
        }
    }

    assert_eq!(
        read_bounded(Broken, 2).err().map(|e| e.kind()),
        Some(ErrorKind::BrokenPipe)
    );
}

#[cfg(unix)]
mod unix {
    use std::ffi::OsStr;
    use std::fs::{self, File, Permissions};
    use std::io::{self, ErrorKind};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use agent_mcp_fs::{
        DirectoryAction::{Create, CreateParents, Existing},
        DirectoryPolicy::{CreateOrRepair, OwnerOnly, RefuseUnlessExact, RejectGroupOtherWrite},
        PublishMode, atomic_write, atomic_write_at, effective_uid, private_dir, rename_noreplace,
        rename_noreplace_at,
    };

    /// Canonicalizes the trusted test fixture base for macOS temp aliases.
    fn fixture() -> io::Result<(tempfile::TempDir, PathBuf)> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().canonicalize()?;
        Ok((directory, path))
    }

    /// Returns only the mode bits, including special permission bits.
    fn mode(path: &Path) -> io::Result<u32> {
        Ok(fs::metadata(path)?.mode() & 0o7777)
    }

    /// Covers missing targets, single-level creation, recursive creation and mode policies.
    #[test]
    fn directory_creation_and_existing_modes() -> io::Result<()> {
        let (_fixture, root) = fixture()?;
        let parent = root.join("parent");
        let target = parent.join("state");
        for action in [Existing, Create] {
            assert_eq!(
                private_dir(&target, RefuseUnlessExact, action)
                    .err()
                    .map(|e| e.kind()),
                Some(ErrorKind::NotFound)
            );
            assert!(!parent.exists());
        }
        let directory = private_dir(&target, RefuseUnlessExact, CreateParents)?;
        assert_eq!(directory.metadata()?.uid(), effective_uid());
        assert_eq!(mode(&target)?, 0o700);
        assert_eq!(mode(&parent)?, 0o700);
        private_dir(&parent.join("one-level"), RefuseUnlessExact, Create)?;

        for (permissions, exact, owner_only, no_shared_write) in [
            (0o700, true, true, true),
            (0o500, false, true, true),
            (0o750, false, false, true),
            (0o720, false, false, false),
            (0o702, false, false, false),
            (0o2700, false, true, true),
        ] {
            fs::set_permissions(&target, Permissions::from_mode(permissions))?;
            assert_eq!(
                private_dir(&target, RefuseUnlessExact, Create).is_ok(),
                exact
            );
            assert_eq!(
                private_dir(&target, OwnerOnly, Existing).is_ok(),
                owner_only
            );
            assert_eq!(
                private_dir(&target, RejectGroupOtherWrite, Existing).is_ok(),
                no_shared_write
            );
            assert_eq!(mode(&target)?, permissions);
        }
        fs::set_permissions(&parent, Permissions::from_mode(0o750))?;
        private_dir(&target, CreateOrRepair, CreateParents)?;
        assert_eq!(mode(&target)?, 0o700);
        assert_eq!(mode(&parent)?, 0o750);
        Ok(())
    }

    /// Verifies symlinks, including dangling links and linked ancestors, are refused.
    #[test]
    fn directory_never_follows_links() -> io::Result<()> {
        let (_fixture, root) = fixture()?;
        let target = root.join("target");
        private_dir(&target, RefuseUnlessExact, Create)?;
        fs::set_permissions(&target, Permissions::from_mode(0o750))?;
        let alias = root.join("alias");
        symlink(&target, &alias)?;
        symlink(root.join("absent"), root.join("dangling"))?;
        for path in [&alias, &root.join("dangling"), &alias.join("uncreated")] {
            assert!(private_dir(path, CreateOrRepair, CreateParents).is_err());
        }
        assert!(!target.join("uncreated").exists());
        assert!(!root.join("absent").exists());
        assert_eq!(mode(&target)?, 0o750);
        Ok(())
    }

    /// Validates effective UID using POSIX id and rejects a readable foreign-owned directory.
    #[test]
    fn effective_uid_and_foreign_owner() -> io::Result<()> {
        let id = Command::new("id").arg("-u").output()?;
        assert!(id.status.success());
        assert_eq!(
            String::from_utf8_lossy(&id.stdout).trim(),
            effective_uid().to_string()
        );

        let (_fixture, root) = fixture()?;
        let owned_fixture = root.join("foreign");
        fs::create_dir(&owned_fixture)?;
        fs::set_permissions(&owned_fixture, Permissions::from_mode(0o755))?;
        let directory = File::open(&owned_fixture)?;
        let foreign = if effective_uid() == 0 { 65534 } else { 0 };
        if rustix::fs::fchown(
            &directory,
            Some(rustix::process::Uid::from_raw(foreign)),
            None,
        )
        .is_ok()
        {
            assert_eq!(
                private_dir(&owned_fixture, CreateOrRepair, Create)
                    .err()
                    .map(|e| e.kind()),
                Some(ErrorKind::PermissionDenied)
            );
            assert_eq!(mode(&owned_fixture)?, 0o755);
        } else if let Some(path) =
            ["/dev", "/usr", "/etc"]
                .into_iter()
                .map(Path::new)
                .find(|path| {
                    fs::metadata(path)
                        .is_ok_and(|m| m.uid() != effective_uid() && m.mode() & 0o022 == 0)
                        && File::open(path).is_ok()
                })
        {
            assert_eq!(
                private_dir(path, RejectGroupOtherWrite, Existing)
                    .err()
                    .map(|e| e.kind()),
                Some(ErrorKind::PermissionDenied)
            );
        } else {
            eprintln!("no accessible foreign-owned test directory");
        }
        Ok(())
    }

    /// Runs file and directory mode checks in children with independent umasks.
    #[test]
    fn exact_modes_under_two_umasks() -> io::Result<()> {
        if std::env::var_os("AGENT_MCP_FS_UMASK_CHILD").is_some() {
            let dir = private_dir(Path::new("state/subdir"), RefuseUnlessExact, CreateParents)?;
            assert_eq!(mode(Path::new("state"))?, 0o700);
            assert_eq!(dir.metadata()?.mode() & 0o7777, 0o700);
            atomic_write(
                Path::new("state/subdir/private"),
                b"secret",
                0o600,
                PublishMode::Replace,
            )?;
            atomic_write_at(
                &dir,
                OsStr::new("readable"),
                b"public",
                0o644,
                PublishMode::Replace,
            )?;
            assert_eq!(mode(Path::new("state/subdir/private"))?, 0o600);
            assert_eq!(mode(Path::new("state/subdir/readable"))?, 0o644);
            return Ok(());
        }
        for mask in ["000", "077"] {
            let (_fixture, root) = fixture()?;
            let output = Command::new("sh")
                .args([
                    "-c",
                    "umask \"$1\" && exec \"$2\" --exact unix::exact_modes_under_two_umasks",
                    "fs-test",
                    mask,
                ])
                .arg(std::env::current_exe()?)
                .env("AGENT_MCP_FS_UMASK_CHILD", "1")
                .current_dir(root)
                .output()?;
            assert!(
                output.status.success(),
                "umask {mask}: {}",
                String::from_utf8_lossy(&output.stdout)
            );
            // An empty child test selection must not pass.
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        }
        Ok(())
    }

    /// Ensures published content replaces a link entry without writing through it.
    #[test]
    fn atomic_replace_preserves_symlink_target_and_cleans_failed_staging() -> io::Result<()> {
        let (_fixture, root) = fixture()?;
        let old = root.join("old");
        let entry = root.join("entry");
        fs::write(&old, b"old")?;
        symlink(&old, &entry)?;
        atomic_write(&entry, b"replacement", 0o600, PublishMode::Replace)?;
        assert!(entry.symlink_metadata()?.is_file());
        assert_eq!(fs::read(&entry)?, b"replacement");
        assert_eq!(fs::read(&old)?, b"old");

        let directory = root.join("directory");
        fs::create_dir(&directory)?;
        assert!(atomic_write(&directory, b"bad", 0o600, PublishMode::Replace).is_err());
        assert!(directory.is_dir());
        assert_eq!(fs::read_dir(&root)?.count(), 3);
        Ok(())
    }

    /// Writes through the checked descriptor even if the directory name changes.
    #[test]
    fn atomic_write_at_keeps_the_open_directory() -> io::Result<()> {
        let (_fixture, root) = fixture()?;
        let state = root.join("state");
        let moved = root.join("moved");
        let directory = private_dir(&state, RefuseUnlessExact, Create)?;
        fs::rename(&state, &moved)?;
        private_dir(&state, RefuseUnlessExact, Create)?;
        atomic_write_at(
            &directory,
            OsStr::new("record"),
            b"data",
            0o600,
            PublishMode::Replace,
        )?;
        assert_eq!(fs::read(moved.join("record"))?, b"data");
        assert!(!state.join("record").exists());
        Ok(())
    }

    /// Ensures path wrappers reject symlinked parents and dirfd methods require basenames.
    #[test]
    fn publication_rejects_symlinked_parents_and_non_basenames() -> io::Result<()> {
        let (_fixture, root) = fixture()?;
        let directory = File::open(&root)?;
        let alias = root.join("alias");
        let source = root.join("source");
        fs::write(&source, b"source")?;
        symlink(&root, &alias)?;
        assert!(atomic_write(&alias.join("target"), b"bad", 0o600, PublishMode::Replace).is_err());
        assert!(rename_noreplace(&source, &alias.join("target")).is_err());
        assert!(rename_noreplace(&alias.join("source"), &root.join("target")).is_err());
        for name in [
            "",
            ".",
            "..",
            "sub/file",
            "/target",
            "target/",
            "source/.",
            "bad\0name",
        ] {
            assert_eq!(
                atomic_write_at(
                    &directory,
                    OsStr::new(name),
                    b"bad",
                    0o600,
                    PublishMode::Replace
                )
                .err()
                .map(|e| e.kind()),
                Some(ErrorKind::InvalidInput)
            );
            assert_eq!(
                rename_noreplace_at(
                    &directory,
                    OsStr::new("source"),
                    &directory,
                    OsStr::new(name)
                )
                .err()
                .map(|e| e.kind()),
                Some(ErrorKind::InvalidInput)
            );
        }
        assert_eq!(fs::read(&source)?, b"source");
        assert!(!root.join("target").exists());
        Ok(())
    }

    /// Covers collision without clobbering, then an exclusive rename between two directories.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn rename_noreplace_collision_and_move() -> io::Result<()> {
        let (_fixture, root) = fixture()?;
        let child = root.join("child");
        let to = private_dir(&child, RefuseUnlessExact, Create)?;
        let from = File::open(&root)?;
        let source = root.join("source");
        let destination = child.join("target");
        fs::write(&source, b"source")?;
        fs::write(&destination, b"target")?;
        assert_eq!(
            rename_noreplace(&source, &destination)
                .err()
                .map(|e| e.kind()),
            Some(ErrorKind::AlreadyExists)
        );
        assert_eq!(fs::read(&destination)?, b"target");
        fs::remove_file(&destination)?;
        rename_noreplace_at(&from, OsStr::new("source"), &to, OsStr::new("target"))?;
        assert!(!source.exists());
        assert_eq!(fs::read(&destination)?, b"source");
        Ok(())
    }

    /// Covers atomic file no-replace and refusal of a dangling symlink.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn atomic_noreplace_preserves_existing_entries() -> io::Result<()> {
        let (_fixture, root) = fixture()?;
        let target = root.join("target");
        atomic_write(&target, b"first", 0o600, PublishMode::NoReplace)?;
        assert_eq!(
            atomic_write(&target, b"second", 0o600, PublishMode::NoReplace)
                .err()
                .map(|e| e.kind()),
            Some(ErrorKind::AlreadyExists)
        );
        assert_eq!(fs::read(&target)?, b"first");

        fs::remove_file(&target)?;
        symlink(root.join("missing"), &target)?;
        assert_eq!(
            atomic_write(&target, b"bad", 0o600, PublishMode::NoReplace)
                .err()
                .map(|e| e.kind()),
            Some(ErrorKind::AlreadyExists)
        );
        assert!(target.symlink_metadata()?.file_type().is_symlink());
        assert!(!root.join("missing").exists());
        assert_eq!(fs::read_dir(&root)?.count(), 1);
        Ok(())
    }

    /// Confirms unsupported Unix hosts preserve both entries.
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    #[test]
    fn unsupported_rename_preserves_entries() -> io::Result<()> {
        let (_fixture, root) = fixture()?;
        let source = root.join("source");
        let destination = root.join("target");
        fs::write(&source, b"source")?;
        fs::write(&destination, b"target")?;
        assert_eq!(
            rename_noreplace(&source, &destination)
                .err()
                .map(|e| e.kind()),
            Some(ErrorKind::Unsupported)
        );
        assert_eq!(fs::read(source)?, b"source");
        assert_eq!(fs::read(destination)?, b"target");
        Ok(())
    }
}
