//! Default environment isolation for every `herdr` binary an integration test
//! spawns.
//!
//! Integration tests launch the ordinary release/debug binary, which resolves
//! its config and state directories from `XDG_CONFIG_HOME`/`XDG_STATE_HOME`,
//! then `APPDATA`/`LOCALAPPDATA` (Windows) or `HOME`, and reads
//! `HERDR_CONFIG_PATH` directly. A launcher that forgets one of these lets the
//! child write detection-manifest caches, update status, or config into the
//! developer's live herdr directories.
//!
//! This module runs before `main` (before any test thread exists) and points
//! all four directory variables at a fresh per-process temp root, and clears
//! `HERDR_CONFIG_PATH`. Children inherit the isolation by default; a test that
//! needs a specific layout still overrides individual variables on its own
//! `Command`.
//!
//! Include it from each integration-test crate root with
//! `#[path = "support/isolated_env.rs"] mod isolated_env;`.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ROOT_PREFIX: &str = "herdr-it-env-";
const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// (variable, subdirectory of the isolated root)
pub const ISOLATED_DIR_VARS: [(&str, &str); 4] = [
    ("APPDATA", "appdata"),
    ("LOCALAPPDATA", "localappdata"),
    ("XDG_CONFIG_HOME", "xdg-config"),
    ("XDG_STATE_HOME", "xdg-state"),
];

/// Variables that would bypass directory resolution entirely.
pub const CLEARED_VARS: [&str; 1] = ["HERDR_CONFIG_PATH"];

static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// The isolated root this test process installed, if initialization ran.
pub fn isolated_root() -> Option<&'static Path> {
    ROOT.get().map(PathBuf::as_path)
}

extern "C" fn install_isolated_env() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let temp = std::env::temp_dir();
    remove_stale_roots(&temp);
    let root = temp.join(format!("{ROOT_PREFIX}{}-{nanos}", std::process::id()));
    for (var, sub) in ISOLATED_DIR_VARS {
        let dir = root.join(sub);
        if std::fs::create_dir_all(&dir).is_ok() {
            std::env::set_var(var, &dir);
        }
    }
    for var in CLEARED_VARS {
        std::env::remove_var(var);
    }
    let _ = ROOT.set(root);
}

/// Roots are tiny and normally empty; sweep ones left by earlier runs instead of
/// relying on an exit hook (test binaries may be killed).
fn remove_stale_roots(temp: &Path) {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(ROOT_PREFIX) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > STALE_AFTER);
        if stale {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[used]
#[cfg_attr(
    any(target_os = "linux", target_os = "android", target_os = "freebsd"),
    link_section = ".init_array"
)]
#[cfg_attr(target_vendor = "apple", link_section = "__DATA,__mod_init_func")]
#[cfg_attr(windows, link_section = ".CRT$XCU")]
static INSTALL_ISOLATED_ENV: extern "C" fn() = install_isolated_env;

#[test]
fn spawned_herdr_inherits_isolated_dirs_by_default() {
    let root = isolated_root().expect("isolated env initializer did not run");
    for (var, sub) in ISOLATED_DIR_VARS {
        let value = std::env::var_os(var).unwrap_or_else(|| panic!("{var} not set"));
        assert_eq!(Path::new(&value), root.join(sub), "{var}");
    }
    for var in CLEARED_VARS {
        assert!(std::env::var_os(var).is_none(), "{var} still set");
    }
}
