use std::path::{Path, PathBuf};

use tracing::warn;

use super::{model::LoadedConfig, Config, CONFIG_PATH_ENV_VAR};

const KNOWN_TOP_LEVEL_CONFIG_KEYS: &[&str] = &[
    "advanced",
    "experimental",
    "keys",
    "onboarding",
    "remote",
    "server",
    "session",
    "terminal",
    "theme",
    "ui",
    "update",
    "worktrees",
];

pub fn app_dir_name() -> &'static str {
    if cfg!(debug_assertions) {
        "herdr-dev"
    } else {
        "herdr"
    }
}

pub fn config_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(root) = test_dirs::explicit_root(test_dirs::Kind::Config) {
        return root.join(app_dir_name());
    }
    if let Some(dir) = env_app_dir("XDG_CONFIG_HOME") {
        return dir;
    }
    #[cfg(test)]
    return test_dirs::fallback_root()
        .join("config")
        .join(app_dir_name());
    #[cfg(not(test))]
    platform_config_dir()
}

pub fn state_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(root) = test_dirs::explicit_root(test_dirs::Kind::State) {
        return root.join(app_dir_name());
    }
    if let Some(dir) = env_app_dir("XDG_STATE_HOME") {
        return dir;
    }
    #[cfg(test)]
    return test_dirs::fallback_root()
        .join("state")
        .join(app_dir_name());
    #[cfg(not(test))]
    platform_state_dir()
}

/// `<env root>/<app dir>`. Test builds check the joined directory too: an
/// acceptable root can still contain an app subdirectory that is a symlink or
/// junction pointing outside the scratch area.
fn env_app_dir(var: &str) -> Option<PathBuf> {
    let dir = env_path(var)?.join(app_dir_name());
    #[cfg(test)]
    if !test_dirs::env_path_allowed(&dir) {
        return None;
    }
    Some(dir)
}

/// A path taken from the environment. Production builds accept any value; test
/// builds only accept paths inside the temp directory (see [`test_dirs`]).
fn env_path(var: &str) -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var(var).ok()?);
    #[cfg(test)]
    if !test_dirs::env_path_allowed(&path) {
        return None;
    }
    Some(path)
}

/// Unit tests must never resolve to the user's real config/state directories.
///
/// Tests isolate themselves by pointing `XDG_CONFIG_HOME`/`XDG_STATE_HOME` (or
/// `HERDR_CONFIG_PATH`) at a temp dir, but many test modules mutate those
/// variables under *different* locks, and the test process may also inherit
/// values that point at a live install. Falling back to `%APPDATA%\herdr` /
/// `%LOCALAPPDATA%\herdr` (or `~/.config/herdr`) — and in `--release` test
/// builds `app_dir_name()` is the production `herdr` — is how detection
/// manifest fixtures (`agent-detection/codex.toml`) leaked into a live install
/// and pinned every Codex pane to idle. In test builds:
///
/// - a thread-local explicit root ([`with_test_dirs`]) wins over everything, so
///   a test that writes files resolves one stable path for its whole operation
///   regardless of what other threads do to the environment;
/// - environment paths are honored only inside the temp directory, so
///   inherited or restored values that point at a live install are ignored;
/// - otherwise paths resolve under a per-process unique temp root.
#[cfg(test)]
pub(crate) mod test_dirs {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    const FALLBACK_PREFIX: &str = "herdr-test-fallback-";
    const STALE_AFTER: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

    #[derive(Clone, Copy)]
    pub(crate) enum Kind {
        Config,
        State,
    }

    thread_local! {
        static EXPLICIT: RefCell<Option<(PathBuf, PathBuf)>> = const { RefCell::new(None) };
    }

    pub(crate) fn explicit_root(kind: Kind) -> Option<PathBuf> {
        EXPLICIT.with(|roots| {
            roots.borrow().as_ref().map(|(config, state)| match kind {
                Kind::Config => config.clone(),
                Kind::State => state.clone(),
            })
        })
    }

    /// Run `f` with config/state roots fixed for this thread. The roots play the
    /// role of `XDG_CONFIG_HOME`/`XDG_STATE_HOME` (`app_dir_name()` is appended).
    pub(crate) fn with_test_dirs<T>(
        config_root: &Path,
        state_root: &Path,
        f: impl FnOnce() -> T,
    ) -> T {
        struct Restore(Option<(PathBuf, PathBuf)>);
        impl Drop for Restore {
            fn drop(&mut self) {
                let previous = self.0.take();
                EXPLICIT.with(|roots| *roots.borrow_mut() = previous);
            }
        }
        let previous = EXPLICIT.with(|roots| {
            roots
                .borrow_mut()
                .replace((config_root.to_path_buf(), state_root.to_path_buf()))
        });
        let _restore = Restore(previous);
        f()
    }

    /// Accept an environment path only if it really stays inside a scratch
    /// root: no `..` components, and its nearest existing ancestor — with
    /// symlinks and Windows junctions resolved — is inside the (equally
    /// resolved) temp dir, or `/tmp` on unix, which some tests use to keep
    /// socket paths short on hosts whose temp dir is long (macOS `TMPDIR`).
    pub(crate) fn env_path_allowed(path: &Path) -> bool {
        env_path_allowed_within(path, &scratch_roots())
    }

    pub(super) fn scratch_roots() -> Vec<PathBuf> {
        let mut roots = vec![std::env::temp_dir()];
        if cfg!(unix) {
            roots.push(PathBuf::from("/tmp"));
        }
        roots
    }

    pub(super) fn env_path_allowed_within(path: &Path, roots: &[PathBuf]) -> bool {
        if !path.is_absolute()
            || path
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return false;
        }
        let Some(resolved) = resolve_existing_prefix(path) else {
            return false;
        };
        roots.iter().any(|root| {
            path.starts_with(root)
                && std::fs::canonicalize(root).is_ok_and(|root| resolved.starts_with(root))
        })
    }

    /// Canonicalize the nearest existing ancestor and re-append the
    /// not-yet-created tail (which cannot contain links).
    fn resolve_existing_prefix(path: &Path) -> Option<PathBuf> {
        let mut existing = path;
        let mut tail = Vec::new();
        loop {
            match std::fs::canonicalize(existing) {
                Ok(resolved) => {
                    return Some(tail.iter().rev().fold(resolved, |acc, part| acc.join(part)));
                }
                Err(_) => {
                    tail.push(existing.file_name()?.to_os_string());
                    existing = existing.parent()?;
                }
            }
        }
    }

    /// Unique per test process (pid + start time, so PID reuse cannot pick up a
    /// previous run's files). Roots older than a day are swept on first use;
    /// libtest has no exit hook, and a killed run would leak them anyway.
    pub(crate) fn fallback_root() -> PathBuf {
        static ROOT: OnceLock<PathBuf> = OnceLock::new();
        ROOT.get_or_init(|| {
            let temp = std::env::temp_dir();
            sweep_stale(&temp);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or_default();
            temp.join(format!("{FALLBACK_PREFIX}{}-{nanos}", std::process::id()))
        })
        .clone()
    }

    fn sweep_stale(temp: &Path) {
        let Ok(entries) = std::fs::read_dir(temp) else {
            return;
        };
        for entry in entries.flatten() {
            if !entry
                .file_name()
                .to_string_lossy()
                .starts_with(FALLBACK_PREFIX)
            {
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
}

#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
fn platform_config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("APPDATA") {
        return PathBuf::from(dir).join(app_dir_name());
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        return PathBuf::from(profile)
            .join("AppData")
            .join("Roaming")
            .join(app_dir_name());
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(format!(".config/{}", app_dir_name()));
    }
    std::env::temp_dir().join(app_dir_name())
}

#[cfg(not(windows))]
#[cfg_attr(test, allow(dead_code))]
fn platform_config_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(format!(".config/{}", app_dir_name()))
    } else {
        std::env::temp_dir().join(app_dir_name())
    }
}

#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
fn platform_state_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(dir).join(app_dir_name());
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        return PathBuf::from(profile)
            .join("AppData")
            .join("Local")
            .join(app_dir_name());
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(format!(".local/state/{}", app_dir_name()));
    }
    std::env::temp_dir().join(format!("{}-state", app_dir_name()))
}

#[cfg(not(windows))]
#[cfg_attr(test, allow(dead_code))]
fn platform_state_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(format!(".local/state/{}", app_dir_name()))
    } else {
        std::env::temp_dir().join(format!("{}-state", app_dir_name()))
    }
}

/// Normalize UTF-8 byte-order marks in config text.
///
/// TOML tolerates a single BOM at the very start of the document, but a BOM at
/// the start of a later line makes the parser reject the whole file. A
/// line-oriented edit can displace a leading BOM into the middle of the file,
/// so drop line-start BOMs that the TOML parser actually rejects. A U+FEFF that
/// is valid string data is kept, because its parse error would not point at it.
fn normalize_utf8_bom(content: &str) -> String {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    if !content.contains('\u{feff}') {
        return content.to_owned();
    }

    let mut normalized = content.to_owned();
    while let Err(error) = normalized.parse::<toml::Value>() {
        let Some(span) = error.span() else {
            break;
        };
        if normalized.get(span.clone()) != Some("\u{feff}") {
            break;
        }
        normalized.replace_range(span, "");
    }
    normalized
}

pub(super) fn read_optional_config(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(content) => Ok(Some(normalize_utf8_bom(&content))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

impl Config {
    pub fn load() -> LoadedConfig {
        let path = config_path();
        let content = match read_optional_config(&path) {
            Ok(Some(content)) => content,
            Ok(None) => {
                return LoadedConfig {
                    config: Self::default(),
                    diagnostics: Vec::new(),
                    invalid_sections: Vec::new(),
                };
            }
            Err(err) => {
                warn!(err = %err, "config read error, using defaults");
                return LoadedConfig {
                    config: Self::default(),
                    diagnostics: vec![format!("config read error: {err}; using defaults")],
                    invalid_sections: Vec::new(),
                };
            }
        };

        match deserialize_with_ignored::<Config, _>(toml::Deserializer::new(&content)) {
            Ok((config, ignored_keys)) => {
                let (unknown_sections, mut diagnostics) =
                    unknown_top_level_sections_from_str(&content);
                diagnostics.extend(unknown_config_key_diagnostics(
                    ignored_keys
                        .into_iter()
                        .filter(|path| {
                            !matches!(path.as_slice(), [ConfigKeyPathSegment::Key(key)] if unknown_sections.contains(key))
                        })
                        .collect(),
                    None,
                ));
                diagnostics.extend(config.collect_diagnostics());
                LoadedConfig {
                    config,
                    diagnostics,
                    invalid_sections: Vec::new(),
                }
            }
            Err(err) => {
                warn!(err = %err, "config parse error, using defaults");
                LoadedConfig {
                    config: Self::default(),
                    diagnostics: vec![format!("config parse error: {err}; using defaults")],
                    invalid_sections: Vec::new(),
                }
            }
        }
    }
}

pub(super) fn resolve_config_relative_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }

    config_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(path)
}

pub fn config_path() -> PathBuf {
    #[cfg(test)]
    if test_dirs::explicit_root(test_dirs::Kind::Config).is_some() {
        return config_dir().join("config.toml");
    }
    if let Some(path) = env_path(CONFIG_PATH_ENV_VAR) {
        return path;
    }
    let path = config_dir().join("config.toml");
    // The file itself may be a link out of an otherwise valid directory.
    #[cfg(test)]
    if !test_dirs::env_path_allowed(&path) {
        return test_dirs::fallback_root()
            .join("config")
            .join(app_dir_name())
            .join("config.toml");
    }
    path
}

pub fn config_diagnostic_summary(diagnostics: &[String]) -> Option<String> {
    if diagnostics.is_empty() {
        return None;
    }

    let target = config_path()
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml")
        .to_string();
    let read_error = diagnostics
        .iter()
        .any(|diagnostic| diagnostic.starts_with("config read error:"));
    let impact = if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.contains("using defaults"))
    {
        if read_error {
            " unreadable; using defaults"
        } else {
            " invalid; using defaults"
        }
    } else if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.contains("keeping current config"))
    {
        if read_error {
            " unreadable; keeping current config"
        } else {
            " invalid; keeping current config"
        }
    } else if diagnostics
        .iter()
        .all(|diagnostic| diagnostic.starts_with("unknown config key "))
    {
        " has unknown keys"
    } else {
        ""
    };

    Some(format!("{target}{impact}; herdr config check"))
}

pub fn load_live_config() -> Result<LoadedConfig, Vec<String>> {
    let path = config_path();
    let content = match read_optional_config(&path) {
        Ok(Some(content)) => content,
        Ok(None) => {
            return Ok(LoadedConfig {
                config: Config::default(),
                diagnostics: Vec::new(),
                invalid_sections: Vec::new(),
            });
        }
        Err(err) => {
            return Err(vec![format!(
                "config read error: {err}; keeping current config"
            )]);
        }
    };
    load_live_config_from_str(&content)
}

fn load_live_config_from_str(content: &str) -> Result<LoadedConfig, Vec<String>> {
    let value = content
        .parse::<toml::Value>()
        .map_err(|err| vec![format!("config parse error: {err}; keeping current config")])?;
    let table = value.as_table().ok_or_else(|| {
        vec![
            "config parse error: top-level config must be a table; keeping current config"
                .to_string(),
        ]
    })?;

    let mut config = Config::default();
    let mut diagnostics = unknown_top_level_section_diagnostics(table);
    diagnostics.extend(unknown_top_level_config_key_diagnostics(table));
    let mut invalid_sections = Vec::new();

    if let Some(value) = table.get("onboarding") {
        match value.clone().try_into::<Option<bool>>() {
            Ok(onboarding) => config.onboarding = onboarding,
            Err(err) => diagnostics.push(format!(
                "invalid onboarding setting: {err}; keeping current onboarding state"
            )),
        }
    }

    load_live_section(
        table,
        "theme",
        "theme config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.theme = section,
    );
    load_live_section(
        table,
        "keys",
        "keybinding config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.keys = section,
    );
    load_live_section(
        table,
        "terminal",
        "terminal config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.terminal = section,
    );
    load_live_section(
        table,
        "session",
        "session config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.session = section,
    );
    load_live_section(
        table,
        "server",
        "server config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.server = section,
    );
    load_live_section(
        table,
        "update",
        "update config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.update = section,
    );
    load_live_section(
        table,
        "ui",
        "ui config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.ui = section,
    );
    load_live_section(
        table,
        "advanced",
        "advanced config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.advanced = section,
    );
    load_live_section(
        table,
        "worktrees",
        "worktree config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.worktrees = section,
    );
    load_live_section(
        table,
        "experimental",
        "experimental config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.experimental = section,
    );
    load_live_section(
        table,
        "remote",
        "remote config",
        &mut diagnostics,
        &mut invalid_sections,
        |section| config.remote = section,
    );

    diagnostics.extend(config.theme.diagnostics());

    Ok(LoadedConfig {
        config,
        diagnostics,
        invalid_sections,
    })
}

fn unknown_top_level_sections_from_str(content: &str) -> (Vec<String>, Vec<String>) {
    let Ok(value) = content.parse::<toml::Value>() else {
        return (Vec::new(), Vec::new());
    };
    let Some(table) = value.as_table() else {
        return (Vec::new(), Vec::new());
    };

    let mut keys = Vec::new();
    let mut diagnostics = Vec::new();
    for (key, value) in table {
        if let Some(diagnostic) = unknown_top_level_section_diagnostic(key, value) {
            keys.push(key.clone());
            diagnostics.push(diagnostic);
        }
    }
    (keys, diagnostics)
}

fn unknown_top_level_section_diagnostics(
    table: &toml::map::Map<String, toml::Value>,
) -> Vec<String> {
    table
        .iter()
        .filter_map(|(key, value)| unknown_top_level_section_diagnostic(key, value))
        .collect()
}

fn unknown_top_level_section_diagnostic(key: &str, value: &toml::Value) -> Option<String> {
    if KNOWN_TOP_LEVEL_CONFIG_KEYS.contains(&key) {
        return None;
    }

    let header = if value.is_table() {
        format!("[{key}]")
    } else if value
        .as_array()
        .is_some_and(|items| !items.is_empty() && items.iter().all(toml::Value::is_table))
    {
        format!("[[{key}]]")
    } else {
        return None;
    };

    if key == "toast" {
        Some(format!(
            "unknown config section {header}; did you mean [ui.toast]? ignoring section"
        ))
    } else {
        Some(format!("unknown config section {header}; ignoring section"))
    }
}

fn unknown_top_level_config_key_diagnostics(
    table: &toml::map::Map<String, toml::Value>,
) -> Vec<String> {
    let paths = table
        .iter()
        .filter(|(key, value)| {
            !KNOWN_TOP_LEVEL_CONFIG_KEYS.contains(&key.as_str())
                && unknown_top_level_section_diagnostic(key, value).is_none()
        })
        .map(|(key, _)| vec![ConfigKeyPathSegment::Key(key.clone())])
        .collect();
    unknown_config_key_diagnostics(paths, None)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ConfigKeyPathSegment {
    Key(String),
    Index(usize),
}

fn config_key_path(path: &serde_ignored::Path<'_>) -> Vec<ConfigKeyPathSegment> {
    fn visit(path: &serde_ignored::Path<'_>, segments: &mut Vec<ConfigKeyPathSegment>) {
        match path {
            serde_ignored::Path::Root => {}
            serde_ignored::Path::Seq { parent, index } => {
                visit(parent, segments);
                segments.push(ConfigKeyPathSegment::Index(*index));
            }
            serde_ignored::Path::Map { parent, key } => {
                visit(parent, segments);
                segments.push(ConfigKeyPathSegment::Key(key.clone()));
            }
            serde_ignored::Path::Some { parent }
            | serde_ignored::Path::NewtypeStruct { parent }
            | serde_ignored::Path::NewtypeVariant { parent } => visit(parent, segments),
        }
    }

    let mut segments = Vec::new();
    visit(path, &mut segments);
    segments
}

fn format_config_key_path(path: &[ConfigKeyPathSegment]) -> String {
    path.iter()
        .map(|segment| match segment {
            ConfigKeyPathSegment::Key(key)
                if !key.is_empty()
                    && key.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
                    }) =>
            {
                key.clone()
            }
            ConfigKeyPathSegment::Key(key) => toml::Value::String(key.clone()).to_string(),
            ConfigKeyPathSegment::Index(index) => index.to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

fn unknown_config_key_diagnostics(
    paths: Vec<Vec<ConfigKeyPathSegment>>,
    section: Option<&str>,
) -> Vec<String> {
    let mut paths: Vec<Vec<ConfigKeyPathSegment>> = paths
        .into_iter()
        .map(|mut path| {
            if let Some(section) = section {
                path.insert(0, ConfigKeyPathSegment::Key(section.to_string()));
            }
            path
        })
        .collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .map(|path| {
            format!(
                "unknown config key {}; ignoring key",
                format_config_key_path(&path)
            )
        })
        .collect()
}

fn deserialize_with_ignored<'de, T, D>(
    deserializer: D,
) -> Result<(T, Vec<Vec<ConfigKeyPathSegment>>), D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    let mut ignored = Vec::new();
    let value = serde_ignored::deserialize(deserializer, |path| {
        ignored.push(config_key_path(&path));
    })?;
    Ok((value, ignored))
}

fn load_live_section<T>(
    table: &toml::map::Map<String, toml::Value>,
    section: &'static str,
    label: &str,
    diagnostics: &mut Vec<String>,
    invalid_sections: &mut Vec<String>,
    apply: impl FnOnce(T),
) where
    T: serde::de::DeserializeOwned,
{
    let Some(value) = table.get(section) else {
        return;
    };

    match deserialize_with_ignored(value.clone()) {
        Ok((section_config, ignored_keys)) => {
            diagnostics.extend(unknown_config_key_diagnostics(ignored_keys, Some(section)));
            apply(section_config);
        }
        Err(err) => {
            diagnostics.push(format!(
                "invalid {label}: {err}; keeping current {section} settings"
            ));
            invalid_sections.push(section.to_string());
        }
    }
}

pub(crate) fn upsert_top_level_bool(content: &str, key: &str, value: bool) -> String {
    let replacement = format!("{key} = {value}");
    let mut lines: Vec<String> = content.lines().map(|line| line.to_string()).collect();
    let mut in_section = false;

    for line in &mut lines {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_section = true;
            continue;
        }
        if in_section {
            continue;
        }
        if trimmed.starts_with(&format!("{key} ")) || trimmed.starts_with(&format!("{key}=")) {
            *line = replacement.clone();
            return lines.join("\n") + "\n";
        }
    }

    if lines.is_empty() {
        format!("{replacement}\n")
    } else {
        format!("{replacement}\n{}\n", lines.join("\n").trim_end())
    }
}

/// Write a key = value pair in a TOML section (creates section if missing).
pub fn upsert_section_value(content: &str, section: &str, key: &str, value: &str) -> String {
    upsert_section_raw(content, section, key, value)
}

pub fn upsert_section_bool(content: &str, section: &str, key: &str, value: bool) -> String {
    upsert_section_raw(content, section, key, &value.to_string())
}

pub fn remove_section_key(content: &str, section: &str, key: &str) -> String {
    let header = format!("[{section}]");
    let lines: Vec<&str> = content.lines().collect();
    let mut result = Vec::new();
    let mut i = 0;
    let mut in_section = false;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_section = trimmed == header;
            result.push(line.to_string());
            i += 1;
            continue;
        }

        if in_section
            && (trimmed.starts_with(&format!("{key} ")) || trimmed.starts_with(&format!("{key}=")))
        {
            i += 1;
            continue;
        }

        result.push(line.to_string());
        i += 1;
    }

    result.join("\n") + "\n"
}

pub fn remove_keybinding_config_sections(content: &str) -> (String, bool) {
    let mut result = Vec::new();
    let mut removed = false;
    let mut skipping_key_section = false;
    let mut in_table = false;

    for line in content.lines() {
        let trimmed = line.trim();

        if let Some(table_name) = toml_table_header_name(trimmed) {
            in_table = true;
            skipping_key_section = is_keys_table_name(table_name);
            if skipping_key_section {
                removed = true;
                continue;
            }
        } else if skipping_key_section || (!in_table && is_top_level_keys_assignment(trimmed)) {
            removed = true;
            continue;
        }

        result.push(line.to_string());
    }

    let mut updated = result.join("\n");
    if content.ends_with('\n') || !updated.is_empty() {
        updated.push('\n');
    }
    (updated, removed)
}

fn toml_table_header_name(trimmed: &str) -> Option<&str> {
    if let Some(name) = trimmed
        .strip_prefix("[[")
        .and_then(|value| value.strip_suffix("]]"))
    {
        return Some(name.trim());
    }
    trimmed
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .map(str::trim)
}

fn is_keys_table_name(name: &str) -> bool {
    name == "keys" || name.starts_with("keys.")
}

fn is_top_level_keys_assignment(trimmed: &str) -> bool {
    trimmed.starts_with("keys ") || trimmed.starts_with("keys=") || trimmed.starts_with("keys.")
}

fn upsert_section_raw(content: &str, section: &str, key: &str, value: &str) -> String {
    let header = format!("[{section}]");
    let assignment = format!("{key} = {value}");
    let lines: Vec<&str> = content.lines().collect();
    let mut result = Vec::new();
    let mut i = 0;
    let mut found_section = false;
    let mut inserted = false;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed == header {
            found_section = true;
            result.push(line.to_string());
            i += 1;

            while i < lines.len() {
                let current = lines[i];
                let current_trimmed = current.trim();
                if current_trimmed.starts_with('[') && current_trimmed.ends_with(']') {
                    if !inserted {
                        result.push(assignment.clone());
                        inserted = true;
                    }
                    break;
                }

                if current_trimmed.starts_with(&format!("{key} "))
                    || current_trimmed.starts_with(&format!("{key}="))
                {
                    result.push(assignment.clone());
                    inserted = true;
                } else {
                    result.push(current.to_string());
                }
                i += 1;
            }

            continue;
        }

        result.push(line.to_string());
        i += 1;
    }

    if !found_section {
        if !result.is_empty() && !result.last().is_some_and(|line| line.trim().is_empty()) {
            result.push(String::new());
        }
        result.push(header);
        result.push(assignment);
    } else if !inserted {
        result.push(assignment);
    }

    result.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The summary names the config file from `config_path()`. Resolve it
    /// against a thread-local root so tests that set `HERDR_CONFIG_PATH`
    /// concurrently (under other locks) cannot change the expected name.
    fn summary_for_default_config(diagnostics: &[String]) -> Option<String> {
        let root = std::env::temp_dir().join("herdr-summary-default-config");
        test_dirs::with_test_dirs(&root, &root, || config_diagnostic_summary(diagnostics))
    }

    /// Explicit per-thread roots win over whatever the environment holds, so
    /// the resolved paths can be asserted exactly even while other tests
    /// mutate XDG variables concurrently.
    #[test]
    fn explicit_test_dirs_resolve_exactly_and_restore() {
        let base = std::env::temp_dir().join(format!("herdr-explicit-dirs-{}", std::process::id()));
        let (config_root, state_root) = (base.join("config"), base.join("state"));
        let inner = base.join("inner");
        test_dirs::with_test_dirs(&config_root, &state_root, || {
            assert_eq!(config_dir(), config_root.join(app_dir_name()));
            assert_eq!(state_dir(), state_root.join(app_dir_name()));
            test_dirs::with_test_dirs(&inner, &inner, || {
                assert_eq!(config_dir(), inner.join(app_dir_name()));
            });
            assert_eq!(config_dir(), config_root.join(app_dir_name()));
        });
        assert!(test_dirs::explicit_root(test_dirs::Kind::Config).is_none());
    }

    /// A scratch root owned by this test, and a directory guaranteed to be
    /// outside it (a sibling of the scratch root).
    fn scratch_and_outside(name: &str) -> (PathBuf, PathBuf) {
        let base =
            std::env::temp_dir().join(format!("herdr-env-filter-{name}-{}", std::process::id()));
        let scratch = base.join("scratch");
        let outside = base.join("outside");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&scratch).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        (scratch, outside)
    }

    /// Deterministic inputs only: the filter is tested against an explicit
    /// scratch root instead of whatever HOME/APPDATA/TEMP hold right now.
    #[test]
    fn env_path_filter_accepts_only_paths_that_stay_inside_scratch_root() {
        let (scratch, outside) = scratch_and_outside("lexical");
        let roots = [scratch.clone()];
        let allowed = |path: &Path| test_dirs::env_path_allowed_within(path, &roots);

        assert!(allowed(&scratch));
        assert!(allowed(&scratch.join("config")), "not yet created child");
        assert!(allowed(&scratch.join("a").join("b")), "deep missing child");
        assert!(!allowed(&outside), "sibling outside the root");
        assert!(!allowed(&outside.join("config")));
        assert!(
            !allowed(&scratch.join("..").join("outside")),
            "parent components escape lexically"
        );
        assert!(!allowed(Path::new("relative/config")), "relative path");
        let _ = std::fs::remove_dir_all(scratch.parent().unwrap());
    }

    /// Directory link without extra privileges: symlink on unix, junction on
    /// Windows (`mklink /J` needs no developer mode).
    fn make_dir_link(link: &Path, target: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/D", "/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success(), "mklink /J failed");
        }
    }

    /// Removing a junction/symlink removes the link, not its target.
    fn remove_dir_link(link: &Path) {
        #[cfg(windows)]
        std::fs::remove_dir(link).unwrap();
        #[cfg(unix)]
        std::fs::remove_file(link).unwrap();
    }

    /// A link inside the scratch root that resolves outside it (symlink on
    /// unix, junction on Windows) must be rejected, for the link itself and
    /// for not-yet-created paths below it.
    #[test]
    fn env_path_filter_rejects_links_that_resolve_outside_scratch_root() {
        let (scratch, outside) = scratch_and_outside("links");
        let link = scratch.join("escape");
        make_dir_link(&link, &outside);
        let roots = [scratch.clone()];
        assert!(!test_dirs::env_path_allowed_within(&link, &roots));
        assert!(!test_dirs::env_path_allowed_within(
            &link.join("config").join("herdr"),
            &roots
        ));
        remove_dir_link(&link);
        assert!(outside.is_dir());
        let _ = std::fs::remove_dir_all(scratch.parent().unwrap());
    }

    #[test]
    fn fallback_root_is_unique_per_process_and_stable() {
        let fallback = test_dirs::fallback_root();
        assert!(fallback.starts_with(std::env::temp_dir()), "{fallback:?}");
        let name = fallback.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with(&format!("herdr-test-fallback-{}-", std::process::id())),
            "{name}"
        );
        assert_eq!(test_dirs::fallback_root(), fallback, "stable per process");
    }

    /// A unique, not-yet-created path that the validator rejects with the
    /// scratch roots it actually uses (temp dir, plus `/tmp` on unix). Tries
    /// `target/` under the crate directory (cwd of `cargo test`), then the crate
    /// directory and its ancestors, then the temp dir's ancestors, so it also
    /// works when the checkout itself lives under a scratch root.
    fn outside_probe_path(tag: &str) -> PathBuf {
        let roots = test_dirs::scratch_roots();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let unique = format!("herdr-outside-probe-{tag}-{}-{nanos}", std::process::id());
        let cwd = std::env::current_dir().unwrap();
        let temp = std::env::temp_dir();
        let build_dir = cwd.join("target"); // git-ignored; preferred
        std::iter::once(build_dir.as_path())
            .chain(cwd.ancestors())
            .chain(temp.ancestors())
            .filter(|dir| dir.is_dir())
            .map(|dir| dir.join(&unique))
            .find(|candidate| {
                !candidate.exists() && !test_dirs::env_path_allowed_within(candidate, &roots)
            })
            .expect("no directory outside the scratch roots is available for the probe")
    }

    const RESOLUTION_PROBE_ENV: &str = "HERDR_TEST_RESOLUTION_PROBE";

    /// Child half of the resolver probes. Runs alone in its own process
    /// (`--exact`), so the environment it sees is exactly what the parent set
    /// and nothing else mutates it.
    ///
    /// - `inside:<dir>`: outside XDG_CONFIG_HOME / HERDR_CONFIG_PATH are
    ///   ignored, an inside XDG_STATE_HOME is honored;
    /// - `escape`: both XDG roots are valid scratch dirs, but their app
    ///   subdirectories are links out of the scratch area.
    #[test]
    fn resolution_probe_child() {
        let Some(mode) = std::env::var_os(RESOLUTION_PROBE_ENV) else {
            return; // not spawned by a parent probe: nothing to check
        };
        let mode = mode.to_string_lossy().into_owned();
        let fallback = test_dirs::fallback_root();
        let expected_config = fallback.join("config").join(app_dir_name());
        let expected_state = match mode.strip_prefix("inside:") {
            Some(inside_state) => PathBuf::from(inside_state).join(app_dir_name()),
            None => {
                assert_eq!(mode, "escape", "unknown probe mode");
                fallback.join("state").join(app_dir_name())
            }
        };
        assert_eq!(config_dir(), expected_config, "config dir ({mode})");
        assert_eq!(state_dir(), expected_state, "state dir ({mode})");
        assert_eq!(
            config_path(),
            expected_config.join("config.toml"),
            "config path ({mode})"
        );
        println!("resolution probe ok: {mode}");
    }

    fn run_resolution_probe(mode: &str, configure: impl FnOnce(&mut std::process::Command)) {
        let exe = std::env::current_exe().unwrap();
        let mut command = std::process::Command::new(exe);
        command
            .args([
                "config::io::tests::resolution_probe_child",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(RESOLUTION_PROBE_ENV, mode)
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_STATE_HOME")
            .env_remove(CONFIG_PATH_ENV_VAR);
        configure(&mut command);
        let output = command.output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mode_label = mode.split(':').next().unwrap_or(mode);
        assert!(
            output.status.success()
                && stdout.contains(&format!("resolution probe ok: {mode_label}")),
            "probe child failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
    }

    /// Exact results of the public resolvers with inherited values outside the
    /// scratch roots, verified in a controlled child process.
    #[test]
    fn public_resolvers_ignore_inherited_outside_paths() {
        if std::env::var_os(RESOLUTION_PROBE_ENV).is_some() {
            return; // never recurse from inside the child
        }
        let (scratch, _outside) = scratch_and_outside("probe");
        let outside_root = outside_probe_path("resolvers");
        assert!(!outside_root.exists());
        let inside_state = scratch.join("state");
        run_resolution_probe(&format!("inside:{}", inside_state.display()), |command| {
            command
                .env("XDG_CONFIG_HOME", &outside_root)
                .env("XDG_STATE_HOME", &inside_state)
                .env(CONFIG_PATH_ENV_VAR, outside_root.join("config.toml"));
        });
        assert!(
            !outside_root.exists(),
            "probe must not create outside paths"
        );
        let _ = std::fs::remove_dir_all(scratch.parent().unwrap());
    }

    /// Regression: the env roots themselves are valid scratch directories, but
    /// the `<root>/<app dir>` subdirectory the resolvers would return is a
    /// link (junction on Windows) pointing outside the scratch area. The
    /// resolvers must check the joined app directory, not only the root.
    #[test]
    fn public_resolvers_reject_app_subdir_linked_outside_scratch() {
        if std::env::var_os(RESOLUTION_PROBE_ENV).is_some() {
            return;
        }
        let (scratch, _outside) = scratch_and_outside("app-link");
        let target = outside_probe_path("app-link-target");
        std::fs::create_dir_all(&target).unwrap();
        let config_root = scratch.join("xdg-config");
        let state_root = scratch.join("xdg-state");
        for root in [&config_root, &state_root] {
            std::fs::create_dir_all(root).unwrap();
            make_dir_link(&root.join(app_dir_name()), &target);
            // The scenario: root accepted, joined app dir escapes.
            assert!(test_dirs::env_path_allowed(root), "{root:?}");
            assert!(!test_dirs::env_path_allowed(&root.join(app_dir_name())));
        }
        run_resolution_probe("escape", |command| {
            command
                .env("XDG_CONFIG_HOME", &config_root)
                .env("XDG_STATE_HOME", &state_root);
        });
        let written = std::fs::read_dir(&target).unwrap().count();
        for root in [&config_root, &state_root] {
            remove_dir_link(&root.join(app_dir_name()));
        }
        let _ = std::fs::remove_dir(&target);
        let _ = std::fs::remove_dir_all(scratch.parent().unwrap());
        assert_eq!(written, 0, "nothing may be written through the link");
    }

    #[test]
    fn upsert_top_level_bool_replaces_existing_value() {
        let content = "onboarding = true\n[keys]\nprefix = \"ctrl+b\"\n";
        let updated = upsert_top_level_bool(content, "onboarding", false);
        assert!(updated.contains("onboarding = false"));
        assert!(!updated.contains("onboarding = true"));
    }

    #[test]
    fn upsert_section_bool_adds_missing_section() {
        let updated = upsert_section_bool("", "ui.toast", "enabled", true);
        assert!(updated.contains("[ui.toast]"));
        assert!(updated.contains("enabled = true"));
    }

    #[test]
    fn remove_section_key_removes_matching_key_from_section() {
        let content =
            "[ui.toast]\nenabled = true\ndelivery = \"herdr\"\n[ui.sound]\nenabled = true\n";
        let updated = remove_section_key(content, "ui.toast", "enabled");
        assert!(!updated.contains("[ui.toast]\nenabled = true"));
        assert!(updated.contains("delivery = \"herdr\""));
        assert!(updated.contains("[ui.sound]\nenabled = true"));
    }

    #[test]
    fn config_diagnostic_summary_uses_compact_actionable_banner() {
        let diagnostics = vec![
            "one".to_string(),
            "two".to_string(),
            "three".to_string(),
            "four".to_string(),
            "five".to_string(),
        ];

        assert_eq!(
            summary_for_default_config(&diagnostics).as_deref(),
            Some("config.toml; herdr config check")
        );
    }

    #[test]
    fn config_diagnostic_summary_reports_unknown_keys_compactly() {
        let diagnostics = vec![
            "unknown config key ui.mouse_captur; ignoring key".to_string(),
            "unknown config key keys.new_tabb; ignoring key".to_string(),
        ];

        assert_eq!(
            summary_for_default_config(&diagnostics).as_deref(),
            Some("config.toml has unknown keys; herdr config check")
        );
    }

    #[test]
    fn config_diagnostic_summary_keeps_mixed_diagnostics_generic() {
        let diagnostics = vec![
            "invalid ui config: invalid type: string; keeping current ui settings".to_string(),
            "unknown config key keys.new_tabb; ignoring key".to_string(),
        ];

        assert_eq!(
            summary_for_default_config(&diagnostics).as_deref(),
            Some("config.toml; herdr config check")
        );
    }

    #[test]
    fn config_diagnostic_summary_reports_default_fallback() {
        let diagnostics = vec![
            "config parse error: TOML parse error at line 33, column 8\n   |\n33 | type = \"popup\"\n   |        ^^^^^^^\nunknown variant `popup`; using defaults"
                .to_string(),
        ];

        assert_eq!(
            summary_for_default_config(&diagnostics).as_deref(),
            Some("config.toml invalid; using defaults; herdr config check")
        );
    }

    #[test]
    fn config_diagnostic_summary_reports_unreadable_config_impact() {
        let startup = vec!["config read error: permission denied; using defaults".to_string()];
        assert_eq!(
            summary_for_default_config(&startup).as_deref(),
            Some("config.toml unreadable; using defaults; herdr config check")
        );

        let reload =
            vec!["config read error: permission denied; keeping current config".to_string()];
        assert_eq!(
            summary_for_default_config(&reload).as_deref(),
            Some("config.toml unreadable; keeping current config; herdr config check")
        );
    }

    #[test]
    fn config_diagnostic_summary_reports_retained_live_config() {
        let diagnostics = vec![
            "config parse error: TOML parse error at line 7, column 4; keeping current config"
                .to_string(),
        ];

        assert_eq!(
            summary_for_default_config(&diagnostics).as_deref(),
            Some("config.toml invalid; keeping current config; herdr config check")
        );
    }

    #[test]
    fn config_loaders_report_unreadable_path() {
        let _guard = crate::config::test_config_env_lock().lock().unwrap();
        let path =
            std::env::temp_dir().join(format!("herdr-config-unreadable-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        std::env::set_var(CONFIG_PATH_ENV_VAR, &path);

        let startup = Config::load();
        assert!(startup
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.contains("config read error")
                && diagnostic.contains("using defaults")));

        let reload = load_live_config().unwrap_err();
        assert!(reload.iter().any(|diagnostic| {
            diagnostic.contains("config read error")
                && diagnostic.contains("keeping current config")
        }));

        std::env::remove_var(CONFIG_PATH_ENV_VAR);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn load_live_config_parses_session_section() {
        let loaded = load_live_config_from_str(
            r#"
[session]
resume_agents_on_restore = true
"#,
        )
        .unwrap();

        assert!(loaded.config.session.resume_agents_on_restore);
        assert!(loaded.diagnostics.is_empty());
        assert!(loaded.invalid_sections.is_empty());
    }

    #[test]
    fn load_live_config_warns_about_unknown_theme_names() {
        let loaded = load_live_config_from_str(
            r#"
[theme]
name = "catppucin"
"#,
        )
        .unwrap();

        assert_eq!(loaded.diagnostics.len(), 1);
        assert!(loaded.diagnostics[0].contains("theme.name = \"catppucin\""));
    }

    #[test]
    fn load_live_config_warns_about_unknown_top_level_sections() {
        let loaded = load_live_config_from_str(
            r#"
[toast]
delivery = "system"

[ui.toast]
delivery = "herdr"
"#,
        )
        .unwrap();

        assert_eq!(
            loaded.diagnostics,
            vec!["unknown config section [toast]; did you mean [ui.toast]? ignoring section"]
        );
        assert!(loaded.invalid_sections.is_empty());
        assert_eq!(
            loaded.config.ui.toast.delivery,
            super::super::ToastDelivery::Herdr
        );
    }

    #[test]
    fn load_live_config_warns_about_unknown_keys_and_applies_known_siblings() {
        let loaded = load_live_config_from_str(
            r##"
plugin = []

[theme.custom]
accentt = "#ffffff"

[advanced]
scrollback_lines = 42

[keys]
fullscreen = "prefix+z"
new_tabb = "prefix+t"

[[keys.command]]
key = "prefix+g"
command = "git status"
descrption = "status"

[ui]
mouse_capture = false
mouse_captur = true
"foo.bar" = true
"foo.?.bar" = false

[ui.toast]
enabled = true
delivry = "system"

[ui.sidebar.agents.rows_by_agent]
claude = [["terminal_title"]]
"##,
        )
        .unwrap();

        assert_eq!(
            loaded.diagnostics,
            vec![
                "unknown config key plugin; ignoring key",
                "unknown config key theme.custom.accentt; ignoring key",
                "unknown config key keys.command.0.descrption; ignoring key",
                "unknown config key keys.new_tabb; ignoring key",
                "unknown config key ui.\"foo.?.bar\"; ignoring key",
                "unknown config key ui.\"foo.bar\"; ignoring key",
                "unknown config key ui.mouse_captur; ignoring key",
                "unknown config key ui.toast.delivry; ignoring key",
            ]
        );
        assert!(loaded.invalid_sections.is_empty());
        assert_eq!(loaded.config.advanced.scrollback_limit_bytes, 42);
        assert!(!loaded.config.ui.mouse_capture);
        assert_eq!(
            loaded.config.ui.toast.delivery,
            super::super::ToastDelivery::Herdr
        );
        assert!(loaded
            .config
            .keybinds()
            .zoom
            .bindings
            .iter()
            .any(|binding| binding.label == "prefix+z"));
    }

    #[test]
    fn load_live_config_accepts_legacy_agent_panel_scope_without_warning() {
        let loaded = load_live_config_from_str(
            r#"
[ui]
agent_panel_scope = "current"
agent_panel_sort = "priority"
"#,
        )
        .unwrap();

        assert!(loaded.diagnostics.is_empty());
        assert!(loaded.invalid_sections.is_empty());
        assert_eq!(
            loaded.config.ui.agent_panel_sort,
            super::super::AgentPanelSortConfig::Priority
        );
    }

    #[test]
    fn load_live_config_discards_ignored_keys_from_an_invalid_section() {
        let loaded = load_live_config_from_str(
            r#"
[ui]
mouse_capture = "yes"
mouse_captur = true
"#,
        )
        .unwrap();

        assert_eq!(loaded.diagnostics.len(), 1);
        assert!(loaded.diagnostics[0].contains("invalid ui config"));
        assert!(!loaded.diagnostics[0].starts_with("unknown config key"));
        assert_eq!(loaded.invalid_sections, vec!["ui"]);
    }

    #[test]
    fn startup_config_accepts_legacy_agent_panel_scope_without_warning() {
        let _guard = crate::config::test_config_env_lock().lock().unwrap();
        let path = std::env::temp_dir().join(format!(
            "herdr-config-legacy-agent-panel-scope-{}.toml",
            std::process::id()
        ));
        std::fs::write(&path, "[ui]\nagent_panel_scope = \"all\"\n").unwrap();
        std::env::set_var(CONFIG_PATH_ENV_VAR, &path);

        let loaded = Config::load();

        std::env::remove_var(CONFIG_PATH_ENV_VAR);
        let _ = std::fs::remove_file(path);

        assert!(loaded.diagnostics.is_empty(), "{:?}", loaded.diagnostics);
    }

    #[test]
    fn startup_config_load_warns_about_unknown_top_level_sections() {
        let _guard = crate::config::test_config_env_lock().lock().unwrap();
        let path = std::env::temp_dir().join(format!(
            "herdr-config-unknown-section-{}.toml",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"
[[plugin]]
id = "example"

[ui.toast]
delivery = "system"
"#,
        )
        .unwrap();
        std::env::set_var(CONFIG_PATH_ENV_VAR, &path);

        let loaded = Config::load();

        assert_eq!(
            loaded.diagnostics,
            vec!["unknown config section [[plugin]]; ignoring section"]
        );
        assert_eq!(
            loaded.config.ui.toast.delivery,
            super::super::ToastDelivery::System
        );

        std::env::remove_var(CONFIG_PATH_ENV_VAR);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn remove_keybinding_config_sections_removes_keys_tables_only() {
        let content = r#"onboarding = false

[theme]
name = "catppuccin"

[keys]
prefix = "ctrl+a"
new_tab = "c"

[[keys.command]]
key = "g"
command = "lazygit"

[keys.indexed]
tabs = "ctrl"

[ui]
mouse_capture = false
"#;

        let (updated, removed) = remove_keybinding_config_sections(content);

        assert!(removed);
        assert!(updated.contains("onboarding = false"));
        assert!(updated.contains("[theme]\nname = \"catppuccin\""));
        assert!(updated.contains("[ui]\nmouse_capture = false"));
        assert!(!updated.contains("[keys]"));
        assert!(!updated.contains("[[keys.command]]"));
        assert!(!updated.contains("[keys.indexed]"));
        assert!(toml::from_str::<toml::Value>(&updated).is_ok());
    }

    #[test]
    fn remove_keybinding_config_sections_reports_noop_without_keys() {
        let content = "[ui]\nmouse_capture = true\n";
        let (updated, removed) = remove_keybinding_config_sections(content);
        assert!(!removed);
        assert_eq!(updated, content);
    }

    #[test]
    fn normalize_utf8_bom_removes_a_leading_bom() {
        let content = "\u{feff}onboarding = false\n[terminal]\n";
        assert_eq!(
            normalize_utf8_bom(content),
            "onboarding = false\n[terminal]\n"
        );
    }

    #[test]
    fn normalize_utf8_bom_recovers_from_a_displaced_mid_file_bom() {
        let content = "onboarding = false\n\u{feff}[terminal]\ndefault_shell = \"pwsh.exe\"\n";
        let normalized = normalize_utf8_bom(content);
        assert_eq!(
            normalized,
            "onboarding = false\n[terminal]\ndefault_shell = \"pwsh.exe\"\n"
        );
        assert!(normalized.parse::<toml::Value>().is_ok());
    }

    #[test]
    fn normalize_utf8_bom_preserves_boms_in_multiline_basic_strings() {
        let content = "[theme]\nname = \"\"\"\nfirst\n\u{feff}second\n\"\"\"\n";
        assert!(content.parse::<toml::Value>().is_ok());
        assert_eq!(normalize_utf8_bom(content), content);
    }

    #[test]
    fn normalize_utf8_bom_preserves_boms_in_multiline_literal_strings() {
        let content = "[theme]\nname = '''\nfirst\n\u{feff}second\n'''\n";
        assert!(content.parse::<toml::Value>().is_ok());
        assert_eq!(normalize_utf8_bom(content), content);
    }

    #[test]
    fn normalize_utf8_bom_preserves_string_boms_despite_other_errors() {
        let content = "[theme]\nname = \"\"\"\nfirst\n\u{feff}second\n\"\"\"\nbroken = \n";
        assert!(content.parse::<toml::Value>().is_err());
        assert_eq!(normalize_utf8_bom(content), content);
    }

    #[test]
    fn config_load_recovers_from_a_mid_file_bom() {
        let _guard = crate::config::test_config_env_lock().lock().unwrap();
        let path = std::env::temp_dir().join(format!(
            "herdr-config-mid-file-bom-{}.toml",
            std::process::id()
        ));
        std::fs::write(
            &path,
            b"onboarding = false\n\xEF\xBB\xBF[terminal]\ndefault_shell = \"pwsh.exe\"\n",
        )
        .unwrap();
        std::env::set_var(CONFIG_PATH_ENV_VAR, &path);

        let loaded = Config::load();

        std::env::remove_var(CONFIG_PATH_ENV_VAR);
        let _ = std::fs::remove_file(path);

        assert!(loaded.diagnostics.is_empty(), "{:?}", loaded.diagnostics);
        assert_eq!(loaded.config.terminal.default_shell, "pwsh.exe");
    }
}
