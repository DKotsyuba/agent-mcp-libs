#![allow(clippy::unwrap_used, reason = "Test fixtures fail explicitly")]

use super::*;

const POOL: InstallOptions<'_> = InstallOptions {
    product: "agent-test",
    target: "aarch64-apple-darwin",
    current_state_schema: 23,
    respect_executable_umask: true,
    recreate_missing_lock: false,
};
const SCHEMA_ONE: InstallOptions<'_> = InstallOptions {
    current_state_schema: 1,
    respect_executable_umask: false,
    recreate_missing_lock: true,
    ..POOL
};

/// Verifies a fixture using Pool's schema ceiling.
fn verify_pool(bundle: &Path) -> Result<Manifest> {
    verify(bundle, POOL.current_state_schema)
}

/// Existing fixture bundles represent the macOS candidate on every test host.
fn install(bundle: &Path, home: &Path, bin_dir: &Path) -> Result<Manifest> {
    super::install(bundle, home, bin_dir, POOL)
}
/// Selects retained versions within the same fixture product and target.
#[cfg(unix)]
fn use_version(home: &Path, bin_dir: &Path, version: &str) -> Result<Manifest> {
    super::use_version(home, bin_dir, version, POOL)
}
/// Packages a fixture at the given on-disk schema.
fn fixture(root: &Path, version: &str, state_schema: u32) -> PathBuf {
    let binary = root.join(format!("source-{version}"));
    fs::write(&binary, b"fixture, not executable").unwrap();
    let bundle = root.join(format!("bundle-{version}"));
    package(
        &binary,
        &bundle,
        Manifest {
            schema_version: 1,
            profile: "single-binary-v1".into(),
            product: "agent-test".into(),
            version: version.into(),
            source_commit: "a".repeat(40),
            target: "aarch64-apple-darwin".into(),
            binary: "agent-test-aarch64-apple-darwin".into(),
            size: 1,
            sha256: "0".repeat(64),
            state_schema,
            run_id: None,
            run_attempt: None,
        },
        POOL.current_state_schema,
    )
    .unwrap();
    bundle
}
#[test]
fn verified_bundle() {
    let t = tempfile::tempdir().unwrap();
    assert_eq!(
        verify_pool(&fixture(t.path(), "0.1.0", 0)).unwrap().version,
        "0.1.0"
    );
}
/// Pin the digests of fixed inputs: manifests from earlier releases must keep verifying.
#[test]
fn digest_matches_known_sha256_vectors() {
    let t = tempfile::tempdir().unwrap();
    for (input, sha) in [
        (
            b"".as_slice(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            b"fixture, not executable".as_slice(),
            "54e2819b324618ba2c323d25ae4393c142dafe228d88f0ab9a5fec013edc35cf",
        ),
        // Exactly one read buffer.
        (
            vec![0u8; 65536].as_slice(),
            "de2f256064a0af797747c2b97505dc0b9f3df0de4f489eac731c23ae9ca9cc31",
        ),
        // More than one read buffer, so the hash is chained across reads.
        (
            vec![0xff; 131_073].as_slice(),
            "5636a1cb044bba050975425902c321b0f7fbfdaab709624a2cafa1743d2be519",
        ),
    ] {
        let path = t.path().join("input");
        fs::write(&path, input).unwrap();
        let (size, sum) = digest(&path).unwrap();
        assert_eq!(size, input.len() as u64);
        assert_eq!(sum, sha);
        // Byte-wise lowercase hex: 64 characters, no separator or prefix.
        assert_eq!(sum.len(), 64);
        assert!(
            sum.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        let (size_again, sum_again) = digest(&path).unwrap();
        assert_eq!((size_again, sum_again), (size, sum));
    }
}

/// Staging never follows an already present destination link into another file.
#[cfg(unix)]
#[test]
fn staged_copy_refuses_existing_symlink() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let source = t.path().join("source");
    let victim = t.path().join("victim");
    let destination = t.path().join("destination");
    fs::write(&source, b"new").unwrap();
    fs::write(&victim, b"keep").unwrap();
    symlink(&victim, &destination).unwrap();
    assert!(copy_new(&source, &destination, 0o600, 16384).is_err());
    assert_eq!(fs::read(victim).unwrap(), b"keep");
}
/// A staging source that grows past its budget cannot be accepted.
#[test]
fn staged_copy_rejects_excess_bytes() {
    let t = tempfile::tempdir().unwrap();
    let source = t.path().join("source");
    let destination = t.path().join("destination");
    fs::write(&source, b"four").unwrap();
    assert!(copy_new(&source, &destination, 0o600, 3).is_err());
    assert_eq!(fs::read(source).unwrap(), b"four");
}
/// Cross-target verification remains useful, but installation refuses a foreign product or target.
#[test]
fn installation_refuses_foreign_identity_before_creating_home() {
    let t = tempfile::tempdir().unwrap();
    let bundle = fixture(t.path(), "0.1.0", 0);
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    assert!(verify_pool(&bundle).is_ok());
    assert!(
        super::install(
            &bundle,
            &home,
            &bin,
            InstallOptions {
                product: "agent-other",
                ..POOL
            }
        )
        .is_err()
    );
    assert!(!home.exists());
    assert!(
        super::install(
            &bundle,
            &home,
            &bin,
            InstallOptions {
                target: "x86_64-unknown-linux-gnu",
                ..POOL
            }
        )
        .is_err()
    );
    assert!(!home.exists());
    assert!(fs::read_dir(&bin).unwrap().next().is_none());
}
/// A mismatched retained version cannot replace a previously active launcher.
#[cfg(unix)]
#[test]
fn activation_refuses_foreign_identity_without_changing_current() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    install(&fixture(t.path(), "0.1.0", 0), &home, &bin).unwrap();
    let current = fs::read_link(home.join("standalone/current")).unwrap();
    let launcher = fs::read(bin.join("agent-test")).unwrap();
    assert!(
        super::use_version(
            &home,
            &bin,
            "0.1.0",
            InstallOptions {
                target: "x86_64-unknown-linux-gnu",
                ..POOL
            }
        )
        .is_err()
    );
    assert!(
        super::use_version(
            &home,
            &bin,
            "0.1.0",
            InstallOptions {
                product: "agent-other",
                ..POOL
            }
        )
        .is_err()
    );
    assert_eq!(
        fs::read_link(home.join("standalone/current")).unwrap(),
        current
    );
    assert_eq!(fs::read(bin.join("agent-test")).unwrap(), launcher);
}
/// A valid bundle stored under a different version cannot redirect activation to another path.
#[cfg(unix)]
#[test]
fn activation_refuses_manifest_version_mismatch() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let bundle = fixture(t.path(), "0.1.0", 0);
    install(&bundle, &home, &bin).unwrap();
    let base = home.join("standalone");
    let current = base.join("current");
    let launcher = fs::read(bin.join("agent-test")).unwrap();
    let mismatched = base.join("releases/0.2.0");
    fs::create_dir(&mismatched).unwrap();
    fs::copy(
        bundle.join("release-manifest.json"),
        mismatched.join("release-manifest.json"),
    )
    .unwrap();
    fs::copy(
        bundle.join("agent-test-aarch64-apple-darwin"),
        mismatched.join("agent-test-aarch64-apple-darwin"),
    )
    .unwrap();
    assert!(use_version(&home, &bin, "0.2.0").is_err());
    assert_eq!(
        fs::read_link(&current).unwrap(),
        PathBuf::from("releases/0.1.0")
    );
    assert_eq!(fs::read(bin.join("agent-test")).unwrap(), launcher);

    fs::remove_file(&current).unwrap();
    symlink("releases/0.2.0", &current).unwrap();
    assert!(install(&fixture(t.path(), "0.3.0", 0), &home, &bin).is_err());
    assert_eq!(
        fs::read_link(&current).unwrap(),
        PathBuf::from("releases/0.2.0")
    );
    assert_eq!(fs::read(bin.join("agent-test")).unwrap(), launcher);
}
/// Installation refuses an existing non-private home without changing its mode or contents.
#[cfg(unix)]
#[test]
fn install_preserves_existing_unprivate_home() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let bundle = fixture(t.path(), "0.1.0", 0);
    for (index, mode) in [0o755, 0o1700].into_iter().enumerate() {
        let home = t.path().join(format!("home-{index}"));
        fs::create_dir(&home).unwrap();
        fs::set_permissions(&home, fs::Permissions::from_mode(mode)).unwrap();
        fs::write(home.join("sentinel"), b"keep").unwrap();
        assert!(install(&bundle, &home, &bin).is_err());
        assert_eq!(
            fs::metadata(&home).unwrap().permissions().mode() & 0o7777,
            mode
        );
        assert_eq!(fs::read(home.join("sentinel")).unwrap(), b"keep");
        assert!(!home.join("standalone").exists());
        assert!(fs::read_dir(&bin).unwrap().next().is_none());
    }
}
/// An insecure nested installation directory is refused without changing it.
#[cfg(unix)]
#[test]
fn install_preserves_existing_unprivate_nested_directory() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let base = home.join("standalone");
    let bin = t.path().join("bin");
    fs::create_dir(&home).unwrap();
    fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(&base).unwrap();
    fs::set_permissions(&base, fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir(&bin).unwrap();
    fs::write(base.join("sentinel"), b"keep").unwrap();
    assert!(install(&fixture(t.path(), "0.1.0", 0), &home, &bin).is_err());
    assert_eq!(
        fs::metadata(&base).unwrap().permissions().mode() & 0o7777,
        0o755
    );
    assert_eq!(fs::read(base.join("sentinel")).unwrap(), b"keep");
    assert!(!base.join("releases").exists());
}
/// Selecting a version in a missing home must not create an installation layout.
#[cfg(unix)]
#[test]
fn activation_of_missing_home_has_no_side_effects() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    assert!(use_version(&home, &bin, "0.1.0").is_err());
    assert!(!home.exists());
    assert!(fs::read_dir(bin).unwrap().next().is_none());
}
/// A missing lock in an existing installation is never silently recreated.
#[cfg(unix)]
#[test]
fn missing_existing_install_lock_is_not_recreated() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let bundle = fixture(t.path(), "0.1.0", 0);
    install(&bundle, &home, &bin).unwrap();
    let base = home.join("standalone");
    let current = fs::read_link(base.join("current")).unwrap();
    let launcher = fs::read(bin.join("agent-test")).unwrap();
    fs::remove_file(base.join("install.lock")).unwrap();
    assert!(install(&bundle, &home, &bin).is_err());
    assert!(use_version(&home, &bin, "0.1.0").is_err());
    assert!(!base.join("install.lock").exists());
    assert_eq!(fs::read_link(base.join("current")).unwrap(), current);
    assert_eq!(fs::read(bin.join("agent-test")).unwrap(), launcher);
}

/// Recovery leaves unrelated lock path entries in place.
#[cfg(unix)]
#[test]
fn lock_recovery_refuses_directory_and_dangling_symlink() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let bundle = fixture(t.path(), "0.1.0", 1);
    super::install(&bundle, &home, &bin, SCHEMA_ONE).unwrap();
    let lock = home.join("standalone/install.lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    assert!(super::install(&bundle, &home, &bin, SCHEMA_ONE).is_err());
    assert!(lock.is_dir());
    fs::remove_dir(&lock).unwrap();
    symlink("missing", &lock).unwrap();
    assert!(super::install(&bundle, &home, &bin, SCHEMA_ONE).is_err());
    assert_eq!(fs::read_link(lock).unwrap(), Path::new("missing"));
}
#[test]
fn tampered_binary_rejected() {
    let t = tempfile::tempdir().unwrap();
    let b = fixture(t.path(), "0.1.0", 0);
    fs::write(b.join("agent-test-aarch64-apple-darwin"), b"tampered").unwrap();
    assert!(verify_pool(&b).is_err());
}
#[test]
fn extra_file_rejected() {
    let t = tempfile::tempdir().unwrap();
    let b = fixture(t.path(), "0.1.0", 0);
    fs::write(b.join("extra"), b"x").unwrap();
    assert!(verify_pool(&b).is_err());
}
#[test]
fn traversal_rejected() {
    for s in ["..", "../x", "/tmp/x", "x/y", "x\\y", ""] {
        assert!(!component(s));
    }
}
#[cfg(unix)]
#[test]
fn binary_symlink_rejected() {
    let t = tempfile::tempdir().unwrap();
    let b = fixture(t.path(), "0.1.0", 0);
    let p = b.join("agent-test-aarch64-apple-darwin");
    fs::remove_file(&p).unwrap();
    std::os::unix::fs::symlink(t.path().join("source-0.1.0"), p).unwrap();
    assert!(verify_pool(&b).is_err());
}
#[cfg(unix)]
#[test]
fn install_noop_and_rollback() {
    let t = tempfile::tempdir().unwrap();
    let h = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let a = fixture(t.path(), "0.1.0", 0);
    let b = fixture(t.path(), "0.2.0", 0);
    install(&a, &h, &bin).unwrap();
    install(&a, &h, &bin).unwrap();
    install(&b, &h, &bin).unwrap();
    use_version(&h, &bin, "0.1.0").unwrap();
    assert_eq!(
        fs::read_link(h.join("standalone/current")).unwrap(),
        PathBuf::from("releases/0.1.0")
    );
}
#[cfg(unix)]
#[test]
fn stateful_upgrade_and_rollback_keep_owner_state_intact() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let h = t.path().join("home");
    // The owner's pre-existing local state, outside `standalone/`.
    fs::create_dir_all(h.join("state/v1")).unwrap();
    fs::set_permissions(&h, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(h.join("config.toml"), b"[storage]\nroot = \"/tmp/wt\"\n").unwrap();
    fs::write(h.join("state/v1/registry.json"), b"{\"entries\":[]}\n").unwrap();
    let (config, registry) = (
        fs::read(h.join("config.toml")).unwrap(),
        fs::read(h.join("state/v1/registry.json")).unwrap(),
    );
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    install(
        &fixture(t.path(), "0.1.0", POOL.current_state_schema),
        &h,
        &bin,
    )
    .unwrap();
    install(
        &fixture(t.path(), "0.2.0", POOL.current_state_schema),
        &h,
        &bin,
    )
    .unwrap();
    use_version(&h, &bin, "0.1.0").unwrap();
    assert_eq!(
        fs::read_link(h.join("standalone/current")).unwrap(),
        PathBuf::from("releases/0.1.0")
    );
    assert_eq!(fs::read(h.join("config.toml")).unwrap(), config);
    assert_eq!(
        fs::read(h.join("state/v1/registry.json")).unwrap(),
        registry
    );
}
#[cfg(unix)]
#[test]
fn older_state_schema_cannot_run_over_newer_state() {
    let t = tempfile::tempdir().unwrap();
    let h = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    install(
        &fixture(t.path(), "0.1.0", POOL.current_state_schema),
        &h,
        &bin,
    )
    .unwrap();
    assert!(install(&fixture(t.path(), "0.2.0", 0), &h, &bin).is_err());
    assert!(use_version(&h, &bin, "0.2.0").is_err());
    assert_eq!(
        fs::read_link(h.join("standalone/current")).unwrap(),
        PathBuf::from("releases/0.1.0")
    );
}
#[cfg(unix)]
#[test]
fn upgraded_state_refuses_older_release_rollback() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    install(&fixture(t.path(), "0.1.0", 1), &home, &bin).unwrap();
    install(&fixture(t.path(), "0.2.0", 2), &home, &bin).unwrap();
    install(&fixture(t.path(), "0.3.0", 3), &home, &bin).unwrap();
    install(
        &fixture(t.path(), "0.4.0", POOL.current_state_schema),
        &home,
        &bin,
    )
    .unwrap();
    assert!(use_version(&home, &bin, "0.1.0").is_err());
    assert!(use_version(&home, &bin, "0.2.0").is_err());
    assert!(use_version(&home, &bin, "0.3.0").is_err());
    assert_eq!(
        fs::read_link(home.join("standalone/current")).unwrap(),
        PathBuf::from("releases/0.4.0")
    );
}
#[cfg(unix)]
#[test]
fn unmanaged_launcher_preserved() {
    let t = tempfile::tempdir().unwrap();
    let b = fixture(t.path(), "0.1.0", 0);
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("agent-test"), b"mine").unwrap();
    let home = t.path().join("home");
    let base = home.join("standalone");
    assert!(install(&b, &home, &bin).is_err());
    assert_eq!(fs::read(bin.join("agent-test")).unwrap(), b"mine");
    assert_eq!(fs::read_dir(&base).unwrap().count(), 2);
    assert_eq!(fs::read_dir(base.join("releases")).unwrap().count(), 0);
    fs::remove_file(bin.join("agent-test")).unwrap();
    install(&b, &home, &bin).unwrap();
}

/// Shared packaging, verification and installation enforce each caller's ceiling.
#[test]
fn product_schema_ceilings() {
    let t = tempfile::tempdir().unwrap();
    let bundle = fixture(t.path(), "0.1.0", POOL.current_state_schema);
    let mut manifest = verify_pool(&bundle).unwrap();
    let binary = bundle.join(&manifest.binary);
    let output = t.path().join("package");
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let schema = SCHEMA_ONE.current_state_schema;

    assert!(manifest.validate(schema).is_err());
    assert!(package(&binary, &output, manifest.clone(), schema).is_err());
    assert!(!output.exists());
    assert!(verify(&bundle, schema).is_err());
    assert!(super::install(&bundle, &home, &bin, SCHEMA_ONE).is_err());
    assert!(!home.exists());
    manifest.state_schema = 24;
    assert!(manifest.validate(POOL.current_state_schema).is_err());
    assert!(
        package(
            &binary,
            &output,
            manifest.clone(),
            POOL.current_state_schema
        )
        .is_err()
    );
    #[cfg(unix)]
    {
        install(&bundle, &home, &bin).unwrap();
        assert!(super::use_version(&home, &bin, "0.1.0", SCHEMA_ONE).is_err());

        manifest.state_schema = schema;
        manifest.version = "0.2.0".into();
        package(&binary, &output, manifest.clone(), schema).unwrap();
        assert_eq!(verify(&output, schema).unwrap(), manifest);
        // The currently active manifest must also pass the selected ceiling.
        assert!(super::install(&output, &home, &bin, SCHEMA_ONE).is_err());
        assert_eq!(
            fs::read_link(home.join("standalone/current")).unwrap(),
            Path::new("releases/0.1.0")
        );
    }
}

/// Pool keeps an already restrictive executable mode, while schema-one callers request 0755.
#[cfg(unix)]
#[test]
fn executable_mode_policies() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let file = create_new_file(&t.path().join("executable"), 0o700).unwrap();
    file.set_permissions(fs::Permissions::from_mode(0o700))
        .unwrap();
    executable_permissions(&file, POOL.respect_executable_umask, "missing owner access").unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    executable_permissions(
        &file,
        SCHEMA_ONE.respect_executable_umask,
        "missing owner access",
    )
    .unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o755);
}

/// Upgrades and rolls back a legacy release without relying on the new installer to build it.
#[cfg(unix)]
fn legacy_upgrade_and_rollback(options: InstallOptions<'_>, lock_mode: u32) {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let base = home.join("standalone");
    let releases = base.join("releases");
    let bin = t.path().join("bin");
    for path in [&home, &base, &releases, &bin] {
        fs::create_dir(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let old = fixture(t.path(), "0.1.0", options.current_state_schema);
    let manifest = verify_pool(&old).unwrap();
    fs::set_permissions(
        old.join(&manifest.binary),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    fs::rename(old, releases.join("0.1.0")).unwrap();
    symlink("releases/0.1.0", base.join("current")).unwrap();
    let lock = base.join("install.lock");
    fs::write(&lock, []).unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(lock_mode)).unwrap();
    let launcher = bin.join(options.product);
    fs::write(
        &launcher,
        format!("#!/bin/sh\n# {} managed launcher v1\nset -eu\nbase={}\nrelease=$(readlink \"$base/current\")\nexec \"$base/$release/{}\" \"$@\"\n",
            options.product, shell_quote(base.to_str().unwrap()), manifest.binary),
    ).unwrap();
    fs::set_permissions(launcher, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(home.join("owner-state"), b"keep").unwrap();

    let new = fixture(t.path(), "0.2.0", options.current_state_schema);
    assert_eq!(
        super::install(&new, &home, &bin, options).unwrap().version,
        "0.2.0"
    );
    assert_eq!(
        fs::metadata(&lock).unwrap().permissions().mode() & 0o777,
        lock_mode
    );
    if options.recreate_missing_lock {
        fs::remove_file(&lock).unwrap();
    }
    assert_eq!(
        super::use_version(&home, &bin, "0.1.0", options).unwrap(),
        manifest
    );
    assert!(lock.is_file());
    assert_eq!(
        fs::read_link(base.join("current")).unwrap(),
        Path::new("releases/0.1.0")
    );
    assert_eq!(fs::read(home.join("owner-state")).unwrap(), b"keep");
}

#[cfg(unix)]
#[test]
fn legacy_pool_schema_23_upgrade_and_rollback() {
    legacy_upgrade_and_rollback(POOL, 0o600);
}

#[cfg(unix)]
#[test]
fn legacy_schema_one_upgrade_and_rollback() {
    legacy_upgrade_and_rollback(SCHEMA_ONE, 0o644);
}

#[cfg(unix)]
#[test]
fn missing_current_blocks_install_and_rollback() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let old = fixture(t.path(), "0.1.0", 15);
    install(&old, &home, &bin).unwrap();
    install(&fixture(t.path(), "0.2.0", 23), &home, &bin).unwrap();
    let current = home.join("standalone/current");
    fs::remove_file(&current).unwrap();
    assert_eq!(
        use_version(&home, &bin, "0.1.0").unwrap_err().to_string(),
        MISSING_CURRENT
    );
    assert_eq!(
        install(&old, &home, &bin).unwrap_err().to_string(),
        MISSING_CURRENT
    );
    assert!(!current.exists());
}

#[cfg(unix)]
#[test]
fn nonexecutable_retained_release_cannot_activate() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let old = fixture(t.path(), "0.1.0", 0);
    let manifest = install(&old, &home, &bin).unwrap();
    install(&fixture(t.path(), "0.2.0", 0), &home, &bin).unwrap();
    let base = home.join("standalone");
    fs::set_permissions(
        base.join("releases/0.1.0").join(manifest.binary),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let expected = "retained executable lacks owner read or execute permission";
    assert_eq!(
        use_version(&home, &bin, "0.1.0").unwrap_err().to_string(),
        expected
    );
    assert_eq!(
        install(&old, &home, &bin).unwrap_err().to_string(),
        expected
    );
    assert_eq!(
        fs::read_link(base.join("current")).unwrap(),
        Path::new("releases/0.2.0")
    );
}

#[cfg(unix)]
#[test]
fn install_and_rollback_under_umask_077() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    // Set the umask before starting the child test harness so no other test sees it.
    const CHILD: &str = "DELIVERY_TEST_UMASK_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = Command::new("/bin/sh")
            .args([
                "-c",
                "umask 077; exec \"$1\" --exact tests::install_and_rollback_under_umask_077",
                "sh",
            ])
            .arg(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    for options in [POOL, SCHEMA_ONE] {
        let t = tempfile::tempdir().unwrap();
        // A default ACL can take precedence over the umask. Compare Pool with
        // the OS creation mode under the same inheritance as the installation.
        let probe = create_new_file(&t.path().join("mode-probe"), 0o755).unwrap();
        let mode = if options.respect_executable_umask {
            probe.metadata().unwrap().permissions().mode() & 0o777
        } else {
            0o755
        };
        let home = t.path().join("home");
        let bin = t.path().join("bin");
        fs::create_dir(&bin).unwrap();
        for version in ["0.1.0", "0.2.0"] {
            let bundle = fixture(t.path(), version, options.current_state_schema);
            let manifest = super::install(&bundle, &home, &bin, options).unwrap();
            let executable = home
                .join("standalone/releases")
                .join(version)
                .join(manifest.binary);
            assert_eq!(
                fs::metadata(executable).unwrap().permissions().mode() & 0o777,
                mode
            );
            assert_eq!(
                fs::metadata(bin.join(options.product))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                mode
            );
        }
        let old = super::use_version(&home, &bin, "0.1.0", options).unwrap();
        assert_eq!(old.version, "0.1.0");
        assert_eq!(
            fs::metadata(bin.join(options.product))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            mode
        );
    }
}

/// Checks the launcher staging directory under a permissive process umask.
#[cfg(unix)]
#[test]
fn launcher_stage_is_private_under_umask_000() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    const CHILD: &str = "DELIVERY_TEST_PRIVATE_STAGE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = Command::new("/bin/sh")
            .args([
                "-c",
                "umask 000; exec \"$1\" --exact tests::launcher_stage_is_private_under_umask_000",
                "sh",
            ])
            .arg(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let bin = tempfile::tempdir().unwrap();
    let stage = launcher_stage(bin.path()).unwrap();
    let mode = fs::metadata(stage.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

/// Concurrent first installs must acquire the same lock inode.
#[cfg(unix)]
#[test]
fn concurrent_layout_creation_keeps_one_lock_inode() {
    use std::os::unix::fs::MetadataExt;
    use std::sync::Barrier;

    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    private_dir(&home, true).unwrap();
    private_dir(&home.join("standalone"), true).unwrap();
    let start = Barrier::new(2);
    let acquire = || {
        start.wait();
        let (_, lock) = layout(&home, true, false).unwrap();
        lock.metadata().unwrap().ino()
    };
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(acquire);
        let b = acquire();
        (a.join().unwrap(), b)
    });
    assert_eq!(a, b);
}

/// A failed restore leaves the previous launcher accessible at the reported path.
#[cfg(unix)]
#[test]
fn failed_launcher_restore_retains_backup() {
    let bin = tempfile::tempdir().unwrap();
    let stage = launcher_stage(bin.path()).unwrap();
    let backup = stage.path().join("previous-launcher");
    fs::write(&backup, b"old launcher").unwrap();
    let blocked = bin.path().join("launcher");
    fs::create_dir(&blocked).unwrap();
    let publication = std::io::Error::other("test current publication failure");
    let error = restore_launcher(stage, &blocked, Some(&backup), publication)
        .unwrap_err()
        .to_string();
    assert!(error.contains("test current publication failure"));
    assert!(error.contains(backup.to_str().unwrap()));
    assert_eq!(fs::read(backup).unwrap(), b"old launcher");
}

/// An interrupted first install can republish the launcher at the established schema.
#[cfg(unix)]
#[test]
fn first_install_recovers_after_current_publication() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let bundle = fixture(t.path(), "0.1.0", 23);
    install(&bundle, &home, &bin).unwrap();
    let launcher = bin.join(POOL.product);
    fs::remove_file(&launcher).unwrap();

    let older = fixture(t.path(), "0.2.0", 22);
    assert_eq!(
        install(&older, &home, &bin).unwrap_err().to_string(),
        "release predates the state schema already in use"
    );
    assert!(!launcher.exists());
    install(&bundle, &home, &bin).unwrap();
    assert!(launcher.is_file());
    assert_eq!(
        fs::read_link(home.join("standalone/current")).unwrap(),
        Path::new("releases/0.1.0")
    );
}
