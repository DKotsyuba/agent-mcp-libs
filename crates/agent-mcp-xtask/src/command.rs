//! Command construction and execution.

use crate::Result;
use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

/// Builds a command in the product root with the helper environment policy applied.
pub fn helper(root: &Path, program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.current_dir(root);
    scrub_helper_env(&mut command);
    command
}

/// Removes release credentials and Actions command-file paths from non-`gh` helpers.
/// Only the literal program name `gh` retains the inherited release environment.
pub fn scrub_helper_env(command: &mut Command) {
    // Only gh needs these transport credentials. This does not sandbox credential files.
    if command.get_program() != "gh" {
        for name in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
            "ACTIONS_RUNTIME_TOKEN",
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
            "GITHUB_OUTPUT",
            "GITHUB_ENV",
            "GITHUB_PATH",
            "GITHUB_STATE",
            "GITHUB_STEP_SUMMARY",
        ] {
            command.env_remove(name);
        }
    }
}

/// Captures up to 4 MiB of stdout and stops a hung direct helper.
/// Descendants can outlive the helper and hold stdout open.
pub fn capture(root: &Path, program: &str, args: &[&str], seconds: u64) -> Result<Vec<u8>> {
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(seconds))
        .ok_or("helper deadline out of range")?;
    let mut child = helper(root, program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdout = child.stdout.take().ok_or("helper stdout unavailable")?;
    let too_large = Arc::new(AtomicBool::new(false));
    let flag = too_large.clone();
    let reader = std::thread::spawn(move || -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        stdout
            .by_ref()
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 4 * 1024 * 1024 {
            flag.store(true, Ordering::Relaxed);
        }
        Ok(bytes)
    });
    let status = loop {
        if Instant::now() >= deadline || too_large.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("helper deadline or output budget exceeded".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if !status.success() {
        return Err(format!("{program} failed; rerun it locally to inspect diagnostics").into());
    }
    while !reader.is_finished() {
        if Instant::now() >= deadline {
            return Err("helper output did not close".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let result = reader.join().map_err(|_| "helper output thread failed")??;
    if too_large.load(Ordering::Relaxed) {
        return Err("helper output too large".into());
    }
    Ok(result)
}
/// Captures UTF-8 output with a 60-second timeout and trims surrounding whitespace.
pub fn text(root: &Path, program: &str, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(capture(root, program, args, 60)?)?
        .trim()
        .to_owned())
}
/// Logs and runs a helper with inherited I/O, returning an error on failure.
pub fn run(root: &Path, program: &str, args: &[&str]) -> Result<()> {
    eprintln!("xtask: {program} {}", args.join(" "));
    if !helper(root, program).args(args).status()?.success() {
        return Err(format!("{program} failed").into());
    }
    Ok(())
}
