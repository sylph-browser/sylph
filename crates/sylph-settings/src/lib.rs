//! Settings and history storage for sylph.
//!
//! Settings live in `settings.toml` and history in `history.json`, both in the
//! platform config directory. Files are written to a temporary file first and
//! then renamed over the old one, so a crash never leaves half a file behind.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub mod import;

/// The settings schema this build writes.
pub const VERSION: u32 = 1;

/// The most pages history keeps.
pub const HISTORY_LIMIT: usize = 500;

const DEFAULT_SEARCH: &str = "https://duckduckgo.com/?q={query}";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];

    pub fn from_name(name: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    /// Name of the layout preset, such as `breeze`.
    pub layout: String,
    pub compact: bool,
    pub theme: Theme,
    /// Search URL with `{query}` where the search terms go.
    pub search: String,
    /// Whether the first-run setup has been finished or skipped.
    pub setup_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: VERSION,
            layout: "breeze".into(),
            compact: false,
            theme: Theme::default(),
            search: DEFAULT_SEARCH.into(),
            setup_done: false,
        }
    }
}

impl Settings {
    /// The search URL for `query`, falling back to the default engine when the
    /// configured template has no `{query}`.
    pub fn search_url(&self, query: &str) -> String {
        let template = if self.search.contains("{query}") {
            &self.search
        } else {
            DEFAULT_SEARCH
        };
        template.replace("{query}", &encode(query))
    }

    /// Reads settings from TOML text, migrating older schemas.
    pub fn parse(text: &str) -> Result<Settings, String> {
        let mut table: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
        migrate(&mut table);
        let mut settings: Settings = toml::Value::Table(table)
            .try_into()
            .map_err(|e| e.to_string())?;
        if settings.version < VERSION {
            settings.version = VERSION;
        }
        Ok(settings)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("settings serialize")
    }
}

/// Brings a settings table up to [`VERSION`]. Files without a version predate
/// the field and are read as version 1.
fn migrate(table: &mut toml::Table) {
    let version = table
        .get("version")
        .and_then(|v| v.as_integer())
        .unwrap_or(1);
    if version < 1 {
        table.insert("version".into(), toml::Value::Integer(1));
    }
}

/// Percent-encodes a search query for use in a URL query string.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A visited page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    pub url: String,
    pub title: String,
}

/// Where sylph keeps its files: `SYLPH_CONFIG_DIR` if set, otherwise the
/// platform config directory.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SYLPH_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("sylph"))
}

/// The settings and history files of one profile.
pub struct Store {
    dir: Option<PathBuf>,
    /// False when the settings file comes from a newer sylph, so this build
    /// does not overwrite fields it does not know.
    writable: bool,
}

impl Store {
    /// A store in `dir`, or one that keeps nothing when `dir` is `None`.
    pub fn new(dir: Option<PathBuf>) -> Store {
        Store {
            dir,
            writable: true,
        }
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(name))
    }

    /// Loads the settings, or the defaults when there are none yet. A file
    /// that cannot be read is moved aside to `settings.toml.bad`.
    pub fn load_settings(&mut self) -> (Settings, Option<String>) {
        let Some(path) = self.file("settings.toml") else {
            return (Settings::default(), None);
        };
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Settings::default(), None),
            Err(e) => {
                self.writable = false;
                return (
                    Settings::default(),
                    Some(format!("{}: {e}", path.display())),
                );
            }
        };
        match Settings::parse(&text) {
            Ok(settings) => {
                self.writable = settings.version <= VERSION;
                (settings, None)
            }
            Err(e) => {
                let _ = fs::rename(&path, path.with_extension("toml.bad"));
                (
                    Settings::default(),
                    Some(format!("{}: {e}", path.display())),
                )
            }
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        match self.file("settings.toml") {
            Some(path) if self.writable => write_atomic(&path, settings.to_toml().as_bytes()),
            _ => Ok(()),
        }
    }

    /// Loads history, newest first. Missing or unreadable history is empty.
    pub fn load_history(&self) -> Vec<Visit> {
        let Some(text) = self
            .file("history.json")
            .and_then(|p| fs::read_to_string(p).ok())
        else {
            return Vec::new();
        };
        let mut visits: Vec<Visit> = serde_json::from_str(&text).unwrap_or_default();
        visits.truncate(HISTORY_LIMIT);
        visits
    }

    pub fn save_history(&self, visits: &[Visit]) -> io::Result<()> {
        let Some(path) = self.file("history.json") else {
            return Ok(());
        };
        let visits = &visits[..visits.len().min(HISTORY_LIMIT)];
        let json = serde_json::to_vec(visits).map_err(io::Error::other)?;
        write_atomic(&path, &json)
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("sylph-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let s = Settings::parse("compact = true").unwrap();
        assert!(s.compact);
        assert_eq!(s.layout, "breeze");
        assert_eq!(s.version, VERSION);
        assert_eq!(s.theme, Theme::System);
    }

    #[test]
    fn settings_round_trip_through_toml() {
        let s = Settings {
            layout: "mirror".into(),
            compact: true,
            theme: Theme::Dark,
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&s.to_toml()).unwrap(), s);
    }

    #[test]
    fn bad_values_are_errors() {
        assert!(Settings::parse("compact = \"yes\"").is_err());
        assert!(Settings::parse("theme = \"pink\"").is_err());
        assert!(Settings::parse("not toml at all [").is_err());
    }

    #[test]
    fn search_urls_encode_the_query() {
        let s = Settings::default();
        assert_eq!(
            s.search_url("rust & servo"),
            "https://duckduckgo.com/?q=rust+%26+servo"
        );
        let broken = Settings {
            search: "https://example.com/".into(),
            ..Settings::default()
        };
        assert!(
            broken
                .search_url("x")
                .starts_with("https://duckduckgo.com/")
        );
    }

    #[test]
    fn store_saves_and_loads() {
        let dir = temp_dir("roundtrip");
        let mut store = Store::new(Some(dir.clone()));
        assert_eq!(store.load_settings(), (Settings::default(), None));

        let s = Settings {
            layout: "calm".into(),
            ..Settings::default()
        };
        store.save_settings(&s).unwrap();
        let visits = vec![Visit {
            url: "https://servo.org/".into(),
            title: "Servo".into(),
        }];
        store.save_history(&visits).unwrap();

        let mut again = Store::new(Some(dir.clone()));
        assert_eq!(again.load_settings().0, s);
        assert_eq!(again.load_history(), visits);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_settings_are_moved_aside() {
        let dir = temp_dir("bad");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.toml"), "compact = 3").unwrap();
        let mut store = Store::new(Some(dir.clone()));
        let (settings, error) = store.load_settings();
        assert_eq!(settings, Settings::default());
        assert!(error.is_some());
        assert!(dir.join("settings.toml.bad").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn newer_settings_are_not_overwritten() {
        let dir = temp_dir("newer");
        fs::create_dir_all(&dir).unwrap();
        let text = format!("version = {}\nlayout = \"drift\"\n", VERSION + 1);
        fs::write(dir.join("settings.toml"), &text).unwrap();
        let mut store = Store::new(Some(dir.clone()));
        let (settings, _) = store.load_settings();
        assert_eq!(settings.layout, "drift");
        store.save_settings(&Settings::default()).unwrap();
        assert_eq!(fs::read_to_string(dir.join("settings.toml")).unwrap(), text);
        let _ = fs::remove_dir_all(&dir);
    }
}
