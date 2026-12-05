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
//! An initializer placed in the platform's static-constructor section runs
//! before `main`, i.e. before libtest starts any worker thread, and changes
//! the *process* environment: all four directory variables point at a fresh
//! per-process temp root and `HERDR_CONFIG_PATH` is removed. Every child
//! spawned afterwards — through `std::process::Command`, `portable_pty`, or
//! anything else — inherits that environment unless a test deliberately
//! overrides a variable on its own command. If any step fails the process
//! aborts, so no test can run (and spawn a child) with the inherited values.
//!
//! This is preferred over setting the variables on each launcher: there are
//! ~70 launch sites across two command builder types, and a new site that
//! forgets the helper would silently be unisolated, while this default cannot
//! be forgotten.
//!
//! Supported targets are those with a known constructor section: ELF systems
//! (`.init_array`), Apple (`__mod_init_func`) and Windows CRT (`.CRT$XCU`).
//! Any other target fails to compile instead of silently skipping isolation.
//! Test crates have no dependency that starts threads from its own static
//! constructors, so the environment is still single-threaded here.
//!
//! Include it from each integration-test crate root, after its crate-level
//! inner attributes:
//! `#[path = "support/isolated_env.rs"] mod isolated_env;`.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly",
    target_os = "illumos",
    target_os = "solaris",
    target_vendor = "apple",
    windows,
)))]
compile_error!(
    "tests/support/isolated_env.rs has no static-constructor section for this target; \
     spawned herdr processes would not be isolated from the live config/state directories"
);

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

/// The isolated root this test process installed. Always set once `main`
/// runs: initialization aborts the process otherwise.
pub fn isolated_root() -> &'static Path {
    ROOT.get()
        .expect("isolated env initializer did not run")
        .as_path()
}

fn fail(step: &str, detail: &dyn std::fmt::Display) -> ! {
    // stderr may not be fully set up for formatting machinery this early on
    // every platform; a best-effort message followed by abort is enough.
    eprintln!("herdr integration tests: isolated env {step} failed: {detail}; aborting");
    std::process::abort();
}

extern "C" fn install_isolated_env() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_else(|err| fail("clock", &err));
    let temp = std::env::temp_dir();
    remove_stale_roots(&temp);
    let root = temp.join(format!("{ROOT_PREFIX}{}-{nanos}", std::process::id()));
    for (var, sub) in ISOLATED_DIR_VARS {
        let dir = root.join(sub);
        if let Err(err) = std::fs::create_dir_all(&dir) {
            fail(&format!("creating {}", dir.display()), &err);
        }
        std::env::set_var(var, &dir);
        if std::env::var_os(var).as_deref() != Some(dir.as_os_str()) {
            fail(&format!("setting {var}"), &dir.display());
        }
    }
    for var in CLEARED_VARS {
        std::env::remove_var(var);
        if std::env::var_os(var).is_some() {
            fail(&format!("clearing {var}"), &"still set");
        }
    }
    if ROOT.set(root).is_err() {
        fail("recording root", &"initializer ran twice");
    }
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
    any(
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "dragonfly",
        target_os = "illumos",
        target_os = "solaris",
    ),
    link_section = ".init_array"
)]
#[cfg_attr(target_vendor = "apple", link_section = "__DATA,__mod_init_func")]
#[cfg_attr(windows, link_section = ".CRT$XCU")]
static INSTALL_ISOLATED_ENV: extern "C" fn() = install_isolated_env;

/// The environment a real child process receives, as printed by the platform
/// shell's environment dump.
fn child_environment() -> std::collections::HashMap<String, String> {
    // `cmd /U` writes built-in command output as UTF-16LE when piped, so
    // non-ASCII temp paths survive regardless of the active OEM/ANSI code
    // page (plain `cmd /C set` would emit legacy code-page bytes).
    #[cfg(windows)]
    let output = std::process::Command::new("cmd")
        .args(["/D", "/U", "/C", "set"])
        .output();
    #[cfg(not(windows))]
    let output = std::process::Command::new("env").output();
    let output = output.expect("spawn environment-dump child");
    assert!(output.status.success(), "environment-dump child failed");
    #[cfg(windows)]
    let text = {
        assert!(output.stdout.len() % 2 == 0, "cmd /U output is not UTF-16");
        let units: Vec<u16> = output
            .stdout
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).expect("cmd /U output is valid UTF-16")
    };
    // Unix environment values are bytes; paths created by this module are
    // valid UTF-8 whenever the temp dir is.
    #[cfg(not(windows))]
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| {
            // Windows environment names are case-insensitive.
            let key = if cfg!(windows) {
                key.to_ascii_uppercase()
            } else {
                key.to_string()
            };
            (key, value.to_string())
        })
        .collect()
}

#[test]
fn spawned_children_inherit_isolated_dirs_by_default() {
    let root = isolated_root();
    assert!(root.starts_with(std::env::temp_dir()), "{root:?}");
    let child = child_environment();
    for (var, sub) in ISOLATED_DIR_VARS {
        let key = if cfg!(windows) {
            var.to_ascii_uppercase()
        } else {
            var.to_string()
        };
        let value = child
            .get(&key)
            .unwrap_or_else(|| panic!("{var} missing from child environment"));
        assert_eq!(Path::new(value), root.join(sub), "{var} in child");
        assert!(root.join(sub).is_dir(), "{var} dir missing");
    }
    for var in CLEARED_VARS {
        let key = if cfg!(windows) {
            var.to_ascii_uppercase()
        } else {
            var.to_string()
        };
        assert!(!child.contains_key(&key), "{var} leaked into child");
    }
}
