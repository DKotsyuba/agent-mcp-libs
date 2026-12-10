//! Shared filesystem primitives for the agent-mcp stack.
//!
//! Directory and publication operations are Unix APIs. Bounded reads work on
//! any platform and leave file opening and validation to the caller.

use std::io::{self, Read};

#[cfg(unix)]
mod directory;
#[cfg(unix)]
mod publication;

#[cfg(unix)]
pub use directory::{DirectoryAction, DirectoryPolicy, private_dir};
#[cfg(unix)]
pub use publication::{
    PublishMode, atomic_write, atomic_write_at, rename_noreplace, rename_noreplace_at,
};

/// Returns the current effective user ID from the kernel.
#[cfg(unix)]
pub fn effective_uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// Reads to EOF, returning up to `limit` bytes or `InvalidData` when too large.
///
/// Reads at most one byte beyond the limit to distinguish EOF from a longer
/// input. The limit covers byte count and does not impose an I/O deadline.
///
/// ```
/// use agent_mcp_fs::read_bounded;
///
/// assert_eq!(read_bounded(&b"ok"[..], 2)?, b"ok");
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn read_bounded(reader: impl Read, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "input exceeds byte limit",
        ));
    }
    Ok(bytes)
}

/// Convert a permission constant to the platform's raw mode type (`u16` on macOS, `u32` on Linux).
#[allow(clippy::unnecessary_cast)]
pub(crate) const fn raw_mode(mode: u32) -> rustix::fs::RawMode {
    mode as rustix::fs::RawMode
}
