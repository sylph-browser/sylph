//! History import from other browsers.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::{HISTORY_LIMIT, Visit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Chrome,
    Edge,
    Firefox,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Chrome, Source::Edge, Source::Firefox];

    pub fn name(self) -> &'static str {
        match self {
            Source::Chrome => "chrome",
            Source::Edge => "edge",
            Source::Firefox => "firefox",
        }
    }

    pub fn from_name(name: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The history database of this browser's default profile, if it exists.
    pub fn database(self) -> Option<PathBuf> {
        let path = match self {
            Source::Chrome => chromium_profile(&["Google/Chrome", "google-chrome"])?,
            Source::Edge => chromium_profile(&["Microsoft/Edge", "microsoft-edge"])?,
            Source::Firefox => return firefox_places(),
        };
        let path = path.join("History");
        path.is_file().then_some(path)
    }
}

/// The browsers on this machine that have history to import.
pub fn available() -> Vec<Source> {
    Source::ALL
        .into_iter()
        .filter(|s| s.database().is_some())
        .collect()
}

/// Reads the most recently visited pages from `source`, newest first.
pub fn history(source: Source) -> Result<Vec<Visit>, String> {
    let db = source
        .database()
        .ok_or_else(|| format!("no {} history found", source.name()))?;
    let query = match source {
        Source::Chrome | Source::Edge => CHROMIUM_QUERY,
        Source::Firefox => FIREFOX_QUERY,
    };
    read_copy(&db, query)
}

const CHROMIUM_QUERY: &str = "SELECT url, title FROM urls WHERE hidden = 0 \
     ORDER BY last_visit_time DESC LIMIT ?1";

const FIREFOX_QUERY: &str = "SELECT url, COALESCE(title, '') FROM moz_places \
     WHERE hidden = 0 AND visit_count > 0 ORDER BY last_visit_date DESC LIMIT ?1";

/// Browsers keep their database locked while they run, so read a copy.
fn read_copy(db: &Path, query: &str) -> Result<Vec<Visit>, String> {
    let dir = std::env::temp_dir().join(format!("sylph-import-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let copy = dir.join("history.sqlite");
    let result = (|| {
        fs::copy(db, &copy).map_err(|e| e.to_string())?;
        let mut wal = db.as_os_str().to_owned();
        wal.push("-wal");
        if Path::new(&wal).is_file() {
            fs::copy(&wal, dir.join("history.sqlite-wal")).map_err(|e| e.to_string())?;
        }
        read(&copy, query)
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

fn read(db: &Path, query: &str) -> Result<Vec<Visit>, String> {
    let conn = Connection::open(db).map_err(|e| e.to_string())?;
    let mut statement = conn.prepare(query).map_err(|e| e.to_string())?;
    // Fetch extra rows to make up for the ones filtered out below.
    let rows = statement
        .query_map([(HISTORY_LIMIT * 2) as i64], |row| {
            Ok(Visit {
                url: row.get(0)?,
                title: row.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut visits = Vec::new();
    for visit in rows.flatten() {
        if (visit.url.starts_with("https://") || visit.url.starts_with("http://"))
            && !visits.iter().any(|v: &Visit| v.url == visit.url)
        {
            visits.push(visit);
        }
        if visits.len() == HISTORY_LIMIT {
            break;
        }
    }
    Ok(visits)
}

/// Adds imported pages after the ones sylph already has.
pub fn merge(history: &mut Vec<Visit>, imported: Vec<Visit>) -> usize {
    let before = history.len();
    for visit in imported {
        if history.len() >= HISTORY_LIMIT {
            break;
        }
        if !history.iter().any(|v| v.url == visit.url) {
            history.push(visit);
        }
    }
    history.len() - before
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// The `Default` profile of a Chromium browser. `names[0]` is the folder on
/// Windows and macOS, `names[1]` the one on Linux.
fn chromium_profile(names: &[&str; 2]) -> Option<PathBuf> {
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join(names[0])
            .join("User Data")
    } else if cfg!(target_os = "macos") {
        home()?
            .join("Library/Application Support")
            .join(names[0].replace("Microsoft/Edge", "Microsoft Edge"))
    } else {
        home()?.join(".config").join(names[1])
    };
    Some(base.join("Default"))
}

/// The `places.sqlite` of the Firefox profile used last.
fn firefox_places() -> Option<PathBuf> {
    let profiles = if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?).join("Mozilla/Firefox/Profiles")
    } else if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support/Firefox/Profiles")
    } else {
        home()?.join(".mozilla/firefox")
    };
    fs::read_dir(profiles)
        .ok()?
        .flatten()
        .map(|e| e.path().join("places.sqlite"))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(url: &str) -> Visit {
        Visit {
            url: url.into(),
            title: String::new(),
        }
    }

    #[test]
    fn reads_chromium_history() {
        let dir = std::env::temp_dir().join(format!("sylph-import-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("History");
        let _ = fs::remove_file(&db);
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE urls (url TEXT, title TEXT, hidden INTEGER, last_visit_time INTEGER);
             INSERT INTO urls VALUES ('https://old.org/', 'Old', 0, 1);
             INSERT INTO urls VALUES ('https://new.org/', 'New', 0, 3);
             INSERT INTO urls VALUES ('chrome://settings/', 'Settings', 0, 4);
             INSERT INTO urls VALUES ('https://hidden.org/', 'Hidden', 1, 5);",
        )
        .unwrap();
        drop(conn);
        let visits = read_copy(&db, CHROMIUM_QUERY).unwrap();
        let urls: Vec<&str> = visits.iter().map(|v| v.url.as_str()).collect();
        assert_eq!(urls, ["https://new.org/", "https://old.org/"]);
        assert_eq!(visits[0].title, "New");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn merging_keeps_existing_pages_first() {
        let mut history = vec![visit("https://a.org/")];
        let added = merge(
            &mut history,
            vec![visit("https://b.org/"), visit("https://a.org/")],
        );
        assert_eq!(added, 1);
        assert_eq!(history, [visit("https://a.org/"), visit("https://b.org/")]);
    }

    #[test]
    fn sources_have_names() {
        for source in Source::ALL {
            assert_eq!(Source::from_name(source.name()), Some(source));
        }
        assert_eq!(Source::from_name("netscape"), None);
    }
}
