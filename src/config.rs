//! The config file, which holds the user's favorite stations.
//!
//! # Location
//!
//! On macOS and Linux the file is `$XDG_CONFIG_HOME/subway/config.toml`, or
//! `~/.config/subway/config.toml` when `XDG_CONFIG_HOME` isn't set. That includes
//! macOS, where many tools use `~/Library/Application Support` instead: the Python
//! version of this tool used `~/.config`, and existing config files must keep working.
//! On Windows the file is `%APPDATA%\subway\config.toml`.
//!
//! [`config_path`] reads the environment; the rules themselves are pure functions of
//! the environment's values, so tests never depend on the real environment.

use std::ffi::OsString;
use std::path::PathBuf;

/// The config directory's name, inside the user's config directory.
const APP_DIR: &str = "subway";

/// The config file's name.
const FILE_NAME: &str = "config.toml";

/// Something went wrong finding, reading or writing the config file.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The environment doesn't say where the user's config directory is.
    #[error("can't find a config directory: set {variables}")]
    NoLocation {
        /// The environment variables that could say where it is, for the message.
        variables: &'static str,
    },
}

/// Where the config file is, from the current environment (CFG-1).
///
/// # Errors
///
/// [`ConfigError::NoLocation`] if the environment has no config or home directory,
/// which only happens in unusual setups such as some service accounts.
pub fn config_path() -> Result<PathBuf, ConfigError> {
    #[cfg(not(windows))]
    let (path, variables) = (
        unix_config_path(std::env::var_os("XDG_CONFIG_HOME"), std::env::home_dir()),
        "XDG_CONFIG_HOME or HOME",
    );
    #[cfg(windows)]
    let (path, variables) = (windows_config_path(std::env::var_os("APPDATA")), "APPDATA");
    path.ok_or(ConfigError::NoLocation { variables })
}

/// The config file's path on macOS and Linux, given `$XDG_CONFIG_HOME` and the home
/// directory (CFG-1).
///
/// An empty `XDG_CONFIG_HOME` counts as unset. A relative one is used as it is, as the
/// Python version did. `None` if neither directory is known.
#[cfg(any(not(windows), test))]
fn unix_config_path(xdg_config_home: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    let base = match xdg_config_home {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home
            .filter(|home| !home.as_os_str().is_empty())?
            .join(".config"),
    };
    Some(base.join(APP_DIR).join(FILE_NAME))
}

/// The config file's path on Windows, given `%APPDATA%` (CFG-1). `None` if it's unset
/// or empty.
#[cfg(any(windows, test))]
fn windows_config_path(appdata: Option<OsString>) -> Option<PathBuf> {
    let appdata = appdata.filter(|dir| !dir.is_empty())?;
    Some(PathBuf::from(appdata).join(APP_DIR).join(FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `dir/subway/config.toml`, joined the way the platform joins paths.
    fn in_dir(dir: &str) -> PathBuf {
        PathBuf::from(dir).join("subway").join("config.toml")
    }

    /// CFG-1: `XDG_CONFIG_HOME` wins over the home directory.
    #[test]
    fn unix_xdg_config_home() {
        let path = unix_config_path(Some("/xdg".into()), Some("/home/me".into()));
        assert_eq!(path, Some(in_dir("/xdg")));
    }

    /// CFG-1: without `XDG_CONFIG_HOME`, or with an empty one, the file is under
    /// `~/.config`.
    #[test]
    fn unix_home_config() {
        let expected = Some(in_dir("/home/me/.config"));
        assert_eq!(unix_config_path(None, Some("/home/me".into())), expected);
        assert_eq!(
            unix_config_path(Some("".into()), Some("/home/me".into())),
            expected
        );
    }

    /// CFG-1: a relative `XDG_CONFIG_HOME` is used as it is, like the Python version.
    #[test]
    fn unix_relative_xdg_config_home() {
        assert_eq!(
            unix_config_path(Some("cfg".into()), None),
            Some(in_dir("cfg"))
        );
    }

    /// CFG-1: no usable directory at all means no path.
    #[test]
    fn unix_no_directory() {
        assert_eq!(unix_config_path(None, None), None);
        assert_eq!(unix_config_path(Some("".into()), Some("".into())), None);
    }

    /// CFG-1: on Windows the file is under `%APPDATA%`.
    #[test]
    fn windows_appdata() {
        let appdata = r"C:\Users\me\AppData\Roaming";
        assert_eq!(
            windows_config_path(Some(appdata.into())),
            Some(in_dir(appdata))
        );
        assert_eq!(windows_config_path(Some("".into())), None);
        assert_eq!(windows_config_path(None), None);
    }

    /// CFG-1: the Windows path, spelled out with backslashes. Runs only on Windows,
    /// where paths are joined with them.
    #[cfg(windows)]
    #[test]
    fn windows_path_text() {
        let path = windows_config_path(Some(r"C:\Users\me\AppData\Roaming".into())).unwrap();
        assert_eq!(
            path.to_str(),
            Some(r"C:\Users\me\AppData\Roaming\subway\config.toml")
        );
    }

    /// CFG-1: the macOS and Linux path, spelled out. Not `~/Library` on macOS.
    #[cfg(not(windows))]
    #[test]
    fn unix_path_text() {
        let path = unix_config_path(None, Some("/Users/me".into())).unwrap();
        assert_eq!(path.to_str(), Some("/Users/me/.config/subway/config.toml"));
    }

    /// The message for a missing config directory names what to set.
    #[test]
    fn no_location_message() {
        let error = ConfigError::NoLocation {
            variables: "XDG_CONFIG_HOME or HOME",
        };
        assert_eq!(
            error.to_string(),
            "can't find a config directory: set XDG_CONFIG_HOME or HOME"
        );
    }

    /// CFG-1: the real environment gives a path in a `subway` directory. This only
    /// reads environment variables; it doesn't touch the file.
    #[test]
    fn config_path_from_environment() {
        let path = config_path().unwrap();
        assert!(path.ends_with("subway/config.toml"), "{}", path.display());
        assert!(path.is_absolute(), "{}", path.display());
    }
}
