#![cfg(all(unix, not(target_os = "macos")))]

#[path = "support/isolated_env.rs"]
mod isolated_env;

pub mod support;

#[path = "cli/mod.rs"]
mod cases;
