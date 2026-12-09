//! Immutable local delivery for the single-binary profile, with or without
//! local state. Activation compares the candidate schema with the previously
//! active release. Installations create a managed launcher in the caller's bin
//! directory and keep releases under `<home>/standalone/`.
//! Callers authenticate downloads. Verification checks the manifest and bytes.
#![forbid(unsafe_code)]
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Delivery errors never contain credentials or raw provider bodies.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
/// Only one bounded executable and a small manifest are accepted.
const MAX_BINARY_BYTES: u64 = 512 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 16384;

/// Product policy shared by installation and rollback.
#[derive(Clone, Copy, Debug)]
pub struct InstallOptions<'a> {
    /// Expected product name in the bundle and launcher.
    pub product: &'a str,
    /// Expected Rust target triple of the executable.
    pub target: &'a str,
    /// Highest on-disk state schema supported by this product.
    pub current_state_schema: u32,
    /// Honor the process umask for new executables. When false, set the exact
    /// mode to 0755 for compatibility with existing launchers and releases.
    pub respect_executable_umask: bool,
    /// Allow recovery of a missing lock in an existing release inventory.
    /// Enable only when no installer can still hold the removed lock inode.
    pub recreate_missing_lock: bool,
}

/// The explicit single-binary profile is separate from the older bundle manifest.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Version of this file contract.
    pub schema_version: u32,
    /// Must equal single-binary-v1.
    pub profile: String,
    /// Product/binary identity.
    pub product: String,
    /// Immutable product release version.
    pub version: String,
    /// Exact source commit, not a branch.
    pub source_commit: String,
    /// Rust target triple.
    pub target: String,
    /// Bare release asset name.
    pub binary: String,
    /// Exact byte length.
    pub size: u64,
    /// SHA-256 of the executable.
    pub sha256: String,
    /// State schema the release expects: 0 = stateless, positive values are versioned state.
    pub state_schema: u32,
    /// GitHub run identity, when built there.
    pub run_id: Option<u64>,
    /// GitHub run attempt, when built there.
    pub run_attempt: Option<u64>,
}
/// Restrict path components; callers must never sanitize a component into a different identity.
fn component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
/// Checks that the final path component is a regular file.
fn regular(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err("expected a regular file, not a link".into());
    }
    Ok(())
}
/// Checks for any directory entry, including dangling links, and propagates other I/O errors.
fn entry_exists(path: &Path) -> std::io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
/// Creates a new file without following an existing destination link.
fn create_new_file(path: &Path, mode: u32) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    Ok(options.open(path)?)
}
/// Copies no more than the declared limit into a newly created file and syncs it.
fn copy_new(source: &Path, destination: &Path, mode: u32, max: u64) -> Result<File> {
    regular(source)?;
    let mut input = File::open(source)?.take(max + 1);
    let mut output = create_new_file(destination, mode)?;
    if std::io::copy(&mut input, &mut output)? > max {
        return Err("staged file exceeds size limit".into());
    }
    output.sync_all()?;
    Ok(output)
}

/// Checks owner access on a fresh executable, applying the legacy exact mode if requested.
fn executable_permissions(file: &File, respect_umask: bool, error: &'static str) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if !respect_umask {
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        if file.metadata()?.permissions().mode() & 0o500 != 0o500 {
            return Err(error.into());
        }
    }
    #[cfg(not(unix))]
    let _ = (file, respect_umask, error);
    Ok(())
}
/// Compute a bounded streaming digest without reading the entire binary into memory.
pub fn digest(path: &Path) -> Result<(u64, String)> {
    regular(path)?;
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let (mut total, mut buffer) = (0u64, [0u8; 65536]);
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total = total.checked_add(n as u64).ok_or("size overflow")?;
        if total > MAX_BINARY_BYTES {
            return Err("binary exceeds size limit".into());
        }
        hasher.update(&buffer[..n]);
    }
    let sum = hasher.finalize();
    // Lowercase hex, one padded pair per byte: the manifest contract since 0.1.0.
    let mut sha = String::with_capacity(2 * sum.len());
    for byte in sum {
        use std::fmt::Write as _;
        let _ = write!(sha, "{byte:02x}");
    }
    Ok((total, sha))
}
impl Manifest {
    /// Check fields and reject schemas above the product's supported maximum.
    pub fn validate(&self, current_state_schema: u32) -> Result<()> {
        if self.schema_version != 1
            || self.profile != "single-binary-v1"
            || self.state_schema > current_state_schema
        {
            return Err("unsupported delivery or state profile".into());
        }
        if !self.product.starts_with("agent-")
            || !component(&self.product)
            || !component(&self.version)
            || !component(&self.target)
            || !component(&self.binary)
            || self.binary != format!("{}-{}", self.product, self.target)
            || self.source_commit.len() != 40
            || !self.source_commit.bytes().all(|b| b.is_ascii_hexdigit())
            || self.sha256.len() != 64
            || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || self.size == 0
            || self.size > MAX_BINARY_BYTES
            || self.run_id.is_some() != self.run_attempt.is_some()
            || self.run_id == Some(0)
            || self.run_attempt == Some(0)
        {
            return Err("invalid delivery manifest".into());
        }
        Ok(())
    }
}
/// Validate a downloaded directory against the product's supported schema.
/// Extra files, links and mismatching bytes are refused.
pub fn verify(bundle: &Path, current_state_schema: u32) -> Result<Manifest> {
    if !fs::symlink_metadata(bundle)?.is_dir() {
        return Err("bundle must be a real directory".into());
    }
    let manifest_path = bundle.join("release-manifest.json");
    regular(&manifest_path)?;
    let file = File::open(&manifest_path)?;
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("manifest too large".into());
    }
    let m: Manifest = serde_json::from_slice(&bytes)?;
    m.validate(current_state_schema)?;
    let entries: Vec<_> = fs::read_dir(bundle)?.collect::<std::io::Result<_>>()?;
    if entries.len() != 2
        || entries
            .iter()
            .any(|e| e.file_name() != "release-manifest.json" && e.file_name() != m.binary.as_str())
    {
        return Err("unexpected bundle inventory".into());
    }
    let (size, sha) = digest(&bundle.join(&m.binary))?;
    if size != m.size || sha != m.sha256 {
        return Err("binary integrity mismatch".into());
    }
    Ok(m)
}
/// Write a newly built binary to a new bundle directory using the given schema maximum.
/// The returned manifest contains the computed digest and byte length.
pub fn package(
    binary: &Path,
    output: &Path,
    mut manifest: Manifest,
    current_state_schema: u32,
) -> Result<Manifest> {
    let (size, sha) = digest(binary)?;
    manifest.size = size;
    manifest.sha256 = sha;
    manifest.validate(current_state_schema)?;
    fs::create_dir(output)?;
    let permissions = fs::metadata(binary)?.permissions();
    let executable = copy_new(
        binary,
        &output.join(&manifest.binary),
        0o600,
        MAX_BINARY_BYTES,
    )?;
    executable.set_permissions(permissions)?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join("release-manifest.json"))?;
    out.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    out.sync_all()?;
    verify(output, current_state_schema)
}
/// Ensures a real private directory, normalizing the mode of newly created directories.
fn private_dir(path: &Path, create: bool) -> Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if create && e.kind() == std::io::ErrorKind::NotFound => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
                match fs::DirBuilder::new().mode(0o700).create(path) {
                    Ok(()) => {
                        File::open(path)?.set_permissions(fs::Permissions::from_mode(0o700))?
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.into()),
                }
            }
            #[cfg(not(unix))]
            fs::create_dir(path)?;
            fs::symlink_metadata(path)?
        }
        Err(e) => return Err(e.into()),
    };
    if !metadata.is_dir() {
        return Err("installation path is a link or non-directory".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o7777 != 0o700 {
            return Err("installation directory must be private (0700)".into());
        }
    }
    Ok(())
}
/// Opens the layout and holds its exclusive installation lock in the returned file.
fn layout(home: &Path, create: bool, recreate_missing_lock: bool) -> Result<(PathBuf, File)> {
    if !home.is_absolute() {
        return Err("installation home must be absolute".into());
    }
    private_dir(home, create)?;
    let base = home.join("standalone");
    private_dir(&base, create)?;
    let releases = base.join("releases");
    let lock_path = base.join("install.lock");
    let open_existing = || -> Result<File> {
        regular(&lock_path)?;
        Ok(OpenOptions::new().read(true).write(true).open(&lock_path)?)
    };
    let file = if entry_exists(&lock_path)? {
        open_existing()?
    } else {
        if !recreate_missing_lock
            && (!create || entry_exists(&releases)? || entry_exists(&base.join("current"))?)
            && !entry_exists(&lock_path)?
        {
            return Err("existing installation lock missing; check for holders of the old lock before recovery".into());
        }
        // Exclusive creation never replaces an existing lock inode.
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&lock_path) {
            Ok(file) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    file.set_permissions(fs::Permissions::from_mode(0o600))?;
                }
                file
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => open_existing()?,
            Err(e) => return Err(e.into()),
        }
    };
    FileExt::lock_exclusive(&file)?;
    private_dir(&releases, create)?;
    Ok((base, file))
}
/// Quotes one literal shell argument, including any embedded single quotes.
#[cfg(unix)]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
/// Creates launcher staging with owner-only access from the initial mkdir.
#[cfg(unix)]
fn launcher_stage(bin_dir: &Path) -> std::io::Result<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt;
    tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(bin_dir)
}

/// Restores the previous launcher after a failed current update, retaining the backup on error.
#[cfg(unix)]
fn restore_launcher(
    stage: tempfile::TempDir,
    launcher: &Path,
    backup: Option<&Path>,
    publication: std::io::Error,
) -> Result<()> {
    let restored = match backup {
        Some(path) => fs::rename(path, launcher),
        None => fs::remove_file(launcher),
    };
    if let Err(cleanup) = restored {
        if let Some(path) = backup {
            let _retained_stage = stage.keep();
            return Err(format!(
                "current publication failed: {publication}; could not restore launcher: {cleanup}; backup retained at {}",
                path.display()
            )
            .into());
        }
        return Err(format!(
            "current publication failed: {publication}; could not remove new launcher: {cleanup}"
        )
        .into());
    }
    Err(publication.into())
}

#[cfg(unix)]
/// Publishes the launcher and current link after verifying the previous release.
fn activate(
    base: &Path,
    manifest: &Manifest,
    bin_dir: &Path,
    options: InstallOptions<'_>,
    fresh: bool,
) -> Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let executable = base
        .join("releases")
        .join(&manifest.version)
        .join(&manifest.binary);
    if fs::metadata(executable)?.permissions().mode() & 0o500 != 0o500 {
        return Err("retained executable lacks owner read or execute permission".into());
    }
    if !bin_dir.is_absolute() {
        return Err("bin directory must be absolute".into());
    }
    if !bin_dir.is_dir() {
        return Err("create the bin directory explicitly before installation".into());
    }
    let launcher = bin_dir.join(&manifest.product);
    let marker = format!("#!/bin/sh\n# {} managed launcher v1\n", manifest.product);
    let replace_launcher = match fs::symlink_metadata(&launcher) {
        Ok(metadata) => {
            if !metadata.is_file()
                || metadata.len() > 8192
                || !fs::read_to_string(&launcher)?.starts_with(&marker)
            {
                return Err("refusing to replace an unmanaged launcher".into());
            }
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    let current = base.join("current");
    match fs::symlink_metadata(&current) {
        Ok(m) => {
            if !m.file_type().is_symlink() {
                return Err("current must be a managed symlink".into());
            }
            let previous = fs::read_link(&current)?;
            let version = previous
                .strip_prefix("releases")
                .ok()
                .and_then(Path::to_str);
            if !version.is_some_and(component) {
                return Err("unmanaged current target".into());
            }
            let old = verify(&base.join(&previous), options.current_state_schema)?;
            if previous != Path::new("releases").join(&old.version) {
                return Err("current path does not match its release manifest".into());
            }
            if old.product != manifest.product || old.target != manifest.target {
                return Err("incompatible previous installation".into());
            }
            // Never run an older state schema against newer on-disk state; same or
            // newer is fine (newer code reads or migrates the older state).
            if manifest.state_schema < old.state_schema {
                return Err("release predates the state schema already in use".into());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && fresh => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(MISSING_CURRENT.into()),
        Err(e) => return Err(e.into()),
    }
    // Preserve executable identity for every new process; it does not repeatedly resolve current.
    let body = format!(
        "{marker}set -eu\nbase={}\nrelease=$(readlink \"$base/current\")\nexec \"$base/$release/{}\" \"$@\"\n",
        shell_quote(base.to_str().ok_or("non-UTF8 installation path")?),
        manifest.binary
    );
    let launcher_stage = launcher_stage(bin_dir)?;
    let temp_launcher = launcher_stage.path().join("launcher");
    let mut file = create_new_file(&temp_launcher, 0o755)?;
    file.write_all(body.as_bytes())?;
    executable_permissions(
        &file,
        options.respect_executable_umask,
        "launcher lacks owner read or execute permission",
    )?;
    file.sync_all()?;
    let link_stage = tempfile::tempdir_in(base)?;
    let next = link_stage.path().join("current");
    symlink(Path::new("releases").join(&manifest.version), &next)?;
    if fresh {
        // The target must exist before a first launcher can expose it.
        fs::rename(&next, &current)?;
        if let Err(error) = fs::rename(&temp_launcher, &launcher) {
            if let Err(cleanup) = fs::remove_file(&current) {
                return Err(format!(
                    "launcher publication failed: {error}; could not remove new current: {cleanup}"
                )
                .into());
            }
            return Err(error.into());
        }
    } else {
        // Keep a copy of the previous launcher until the current link commits.
        let backup = launcher_stage.path().join("previous-launcher");
        if replace_launcher {
            fs::copy(&launcher, &backup)?;
        }
        fs::rename(&temp_launcher, &launcher)?;
        if let Err(error) = fs::rename(&next, &current) {
            return restore_launcher(
                launcher_stage,
                &launcher,
                replace_launcher.then_some(backup.as_path()),
                error,
            );
        }
    }
    Ok(())
}
#[cfg(not(unix))]
/// Reports that managed launchers require Unix.
fn activate(_: &Path, _: &Manifest, _: &Path, _: InstallOptions<'_>, _: bool) -> Result<()> {
    Err("installer supports Unix only".into())
}
/// Refuses a bundle outside the calling product and target before activation.
fn require_installation_identity(manifest: &Manifest, options: InstallOptions<'_>) -> Result<()> {
    if manifest.product != options.product || manifest.target != options.target {
        return Err("bundle does not match this product and installation target".into());
    }
    Ok(())
}

const MISSING_CURRENT: &str = "existing installation is missing current; restore the trusted active release pointer before activation";

/// Install the selected product/target without migrating state or restarting services.
/// A missing current pointer is allowed only for a first install with an empty inventory.
pub fn install(
    bundle: &Path,
    home: &Path,
    bin_dir: &Path,
    options: InstallOptions<'_>,
) -> Result<Manifest> {
    let schema = options.current_state_schema;
    let manifest = verify(bundle, schema)?;
    require_installation_identity(&manifest, options)?;
    let (base, _lock) = layout(home, true, options.recreate_missing_lock)?;
    let releases = base.join("releases");
    let fresh = match fs::symlink_metadata(base.join("current")) {
        Ok(_) => false,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if fs::read_dir(&releases)?.next().transpose()?.is_some() {
                return Err(MISSING_CURRENT.into());
            }
            true
        }
        Err(e) => return Err(e.into()),
    };
    let destination = releases.join(&manifest.version);
    if entry_exists(&destination)? {
        if verify(&destination, schema)? != manifest {
            return Err("immutable version already exists with different bytes or metadata".into());
        }
    } else {
        let stage = tempfile::tempdir_in(&base)?;
        let executable = copy_new(
            &bundle.join(&manifest.binary),
            &stage.path().join(&manifest.binary),
            0o755,
            MAX_BINARY_BYTES,
        )?;
        executable_permissions(
            &executable,
            options.respect_executable_umask,
            "staged executable lacks owner read or execute permission",
        )?;
        copy_new(
            &bundle.join("release-manifest.json"),
            &stage.path().join("release-manifest.json"),
            0o600,
            MAX_MANIFEST_BYTES,
        )?;
        if verify(stage.path(), schema)? != manifest {
            return Err("bundle changed during staging".into());
        }
        fs::rename(stage.path(), &destination)?;
    }
    if let Err(error) = activate(&base, &manifest, bin_dir, options, fresh) {
        if fresh
            && let Err(missing) = base.join("current").symlink_metadata()
            && missing.kind() == std::io::ErrorKind::NotFound
            && let Err(cleanup) = fs::remove_dir_all(&destination)
        {
            return Err(format!(
                "activation failed: {error}; could not remove inactive first release: {cleanup}"
            )
            .into());
        }
        return Err(error);
    }
    Ok(manifest)
}
/// Activate a retained executable for the selected identity and an intact, compatible current release.
pub fn use_version(
    home: &Path,
    bin_dir: &Path,
    version: &str,
    options: InstallOptions<'_>,
) -> Result<Manifest> {
    if !component(version) {
        return Err("invalid version component".into());
    }
    let (base, _lock) = layout(home, false, options.recreate_missing_lock)?;
    let manifest = verify(
        &base.join("releases").join(version),
        options.current_state_schema,
    )?;
    require_installation_identity(&manifest, options)?;
    if manifest.version != version {
        return Err("retained path does not match its release manifest".into());
    }
    activate(&base, &manifest, bin_dir, options, false)?;
    Ok(manifest)
}

#[cfg(test)]
mod tests;
