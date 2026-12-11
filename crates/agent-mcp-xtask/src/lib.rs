//! Shared helpers for product-owned Rust automation.

mod command;
mod project;
mod release;
mod scratch;
mod tree;

pub mod upgrade;

pub use command::{capture, helper, run, scrub_helper_env, text};
pub use project::{Project, workspace_has_doctests, workspace_has_features};
pub use release::{bump_workspace_version, repo_valid, unreleased_heading};
pub use scratch::{ScratchConfig, TestScratch, owner_writable};
#[cfg(unix)]
pub use scratch::{remove_stale_scratch, scratch_usable};
pub use tree::{check_destination, files, integration_tests_included, tool_name_valid};

/// Error contract shared with the product xtask entry points.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
