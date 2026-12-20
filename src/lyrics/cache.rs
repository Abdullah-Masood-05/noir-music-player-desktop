//! What the lyrics lookup has learned, kept in
//! `cache_dir/noir-player/lyrics-cache.json`: found lyrics, the songs that
//! have none, the user's own picks and each song's timing offset.
//!
//! Songs are keyed by [`super::Query::key`], not by file path. The same song
//! in two folders, a renamed file and a Discover preview played again all
//! share one entry, which a path would split apart. The cost is that two
//! different recordings with the same artist, title and length share an entry
//! too; that is rare enough to accept and the user can override it.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::{Lyrics, Outcome};

/// Bump when the meaning of an entry changes; an older file is then ignored.
const VERSION: u32 = 1;
/// A song with no lyrics is looked up again after this long, since the
/// services keep gaining lyrics.
pub const NOT_FOUND_TTL_SECS: u64 = 24 * 60 * 60;
/// The oldest entries the user did not choose go first beyond this many.
const MAX_ENTRIES: usize = 3000;

/// What was settled for a song. A lookup that failed is never stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Stored {
    Found(Lyrics),
    Instrumental,
    NotFound,
}

impl Stored {
    pub fn from_outcome(outcome: &Outcome) -> Option<Self> {
        match outcome {
            Outcome::Found(lyrics) => Some(Self::Found(lyrics.clone())),
            Outcome::Instrumental => Some(Self::Instrumental),
            Outcome::NotFound => Some(Self::NotFound),
            Outcome::Unavailable => None,
        }
    }

    pub fn into_outcome(self) -> Outcome {
        match self {
            Self::Found(lyrics) => Outcome::Found(lyrics),
            Self::Instrumental => Outcome::Instrumental,
            Self::NotFound => Outcome::NotFound,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// When it was stored, in seconds since the Unix epoch.
    pub at: u64,
    /// Chosen by the user. Wins over every source and never expires.
    #[serde(default)]
    pub pinned: bool,
    pub result: Stored,
}

impl Entry {
    /// Found lyrics and instrumentals are good indefinitely; a miss only for
    /// [`NOT_FOUND_TTL_SECS`] unless the user chose it.
    pub fn is_fresh(&self, now: u64) -> bool {
        self.pinned
            || self.result != Stored::NotFound
            || now.saturating_sub(self.at) < NOT_FOUND_TTL_SECS
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, Entry>,
    /// Milliseconds, per song; zero is never stored.
    #[serde(default)]
    offsets: BTreeMap<String, i32>,
}

#[derive(Debug, Default)]
pub struct LyricsCache {
    path: Option<PathBuf>,
    file: CacheFile,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl LyricsCache {
    pub fn default_path() -> Option<PathBuf> {
        Some(
            dirs::cache_dir()?
                .join("noir-player")
                .join("lyrics-cache.json"),
        )
    }

    /// An unreadable, corrupt or other-version file yields an empty cache.
    pub fn load(path: &Path) -> Self {
        let file = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<CacheFile>(&bytes).ok())
            .filter(|file| file.version == VERSION)
            .unwrap_or_else(|| CacheFile {
                version: VERSION,
                ..CacheFile::default()
            });
        Self {
            path: Some(path.to_owned()),
            file,
        }
    }

    /// A cache that is never written to disk.
    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self {
            path: None,
            file: CacheFile {
                version: VERSION,
                ..CacheFile::default()
            },
        }
    }

    /// The entry for `key`, unless it has expired.
    pub fn get(&self, key: &str, now: u64) -> Option<&Entry> {
        self.file
            .entries
            .get(key)
            .filter(|entry| entry.is_fresh(now))
    }

    pub fn put(&mut self, key: &str, result: Stored, pinned: bool, now: u64) {
        self.file.entries.insert(
            key.to_owned(),
            Entry {
                at: now,
                pinned,
                result,
            },
        );
        self.evict();
        self.save();
    }

    /// Forgets what is known about the song, including the user's choice.
    pub fn remove(&mut self, key: &str) {
        if self.file.entries.remove(key).is_some() {
            self.save();
        }
    }

    pub fn offset(&self, key: &str) -> i32 {
        self.file.offsets.get(key).copied().unwrap_or(0)
    }

    pub fn set_offset(&mut self, key: &str, milliseconds: i32) {
        if milliseconds == 0 {
            self.file.offsets.remove(key);
        } else {
            self.file.offsets.insert(key.to_owned(), milliseconds);
        }
        self.save();
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.file.entries.len()
    }

    fn evict(&mut self) {
        while self.file.entries.len() > MAX_ENTRIES {
            let oldest = self
                .file
                .entries
                .iter()
                .filter(|(_, entry)| !entry.pinned)
                .min_by_key(|(_, entry)| entry.at)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => {
                    self.file.entries.remove(&key);
                }
                None => break,
            }
        }
    }

    /// Best effort: lyrics are re-fetchable, so a failed write is not an
    /// error worth showing.
    fn save(&self) {
        if let Some(path) = &self.path {
            let _ = write_atomically(path, &self.file);
        }
    }
}

fn write_atomically(path: &Path, file: &CacheFile) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(file).map_err(std::io::Error::other)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    let written = fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(&bytes)?;
        file.sync_all()
    });
    match written.and_then(|()| fs::rename(&temporary, path)) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// The cache shared by every lookup. It is read from disk on first use, on
/// whichever background thread asks first.
pub fn shared() -> MutexGuard<'static, LyricsCache> {
    static CACHE: OnceLock<Mutex<LyricsCache>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            Mutex::new(
                LyricsCache::default_path()
                    .map(|path| LyricsCache::load(&path))
                    .unwrap_or_default(),
            )
        })
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found() -> Stored {
        Stored::Found(Lyrics::plain_for_test("hello\nworld"))
    }

    #[test]
    fn found_lyrics_and_instrumentals_never_expire() {
        let mut cache = LyricsCache::in_memory();
        cache.put("a", found(), false, 1_000);
        cache.put("b", Stored::Instrumental, false, 1_000);
        let year = 1_000 + 365 * 24 * 3600;
        assert!(cache.get("a", year).is_some());
        assert!(cache.get("b", year).is_some());
    }

    #[test]
    fn a_miss_expires_after_a_day() {
        let mut cache = LyricsCache::in_memory();
        cache.put("a", Stored::NotFound, false, 1_000);
        assert!(cache.get("a", 1_000).is_some());
        assert!(cache.get("a", 1_000 + NOT_FOUND_TTL_SECS - 1).is_some());
        assert!(cache.get("a", 1_000 + NOT_FOUND_TTL_SECS).is_none());
        // A clock that went backwards does not expire anything.
        assert!(cache.get("a", 10).is_some());
    }

    #[test]
    fn a_miss_the_user_chose_does_not_expire() {
        let mut cache = LyricsCache::in_memory();
        cache.put("a", Stored::NotFound, true, 1_000);
        assert!(cache.get("a", 1_000 + 10 * NOT_FOUND_TTL_SECS).is_some());
    }

    #[test]
    fn failed_lookups_are_not_storable() {
        assert!(Stored::from_outcome(&Outcome::Unavailable).is_none());
        assert_eq!(
            Stored::from_outcome(&Outcome::NotFound),
            Some(Stored::NotFound)
        );
        assert_eq!(
            Stored::from_outcome(&Outcome::Instrumental),
            Some(Stored::Instrumental)
        );
    }

    #[test]
    fn offsets_are_kept_per_song_and_zero_is_forgotten() {
        let mut cache = LyricsCache::in_memory();
        assert_eq!(cache.offset("a"), 0);
        cache.set_offset("a", -500);
        cache.set_offset("b", 1500);
        assert_eq!(cache.offset("a"), -500);
        assert_eq!(cache.offset("b"), 1500);
        cache.set_offset("a", 0);
        assert_eq!(cache.offset("a"), 0);
        assert_eq!(cache.file.offsets.len(), 1);
    }

    #[test]
    fn remove_forgets_a_pinned_choice() {
        let mut cache = LyricsCache::in_memory();
        cache.put("a", found(), true, 1);
        cache.remove("a");
        assert!(cache.get("a", 2).is_none());
    }

    #[test]
    fn the_oldest_unpinned_entries_are_evicted_first() {
        let mut cache = LyricsCache::in_memory();
        cache.put("mine", Stored::NotFound, true, 0);
        for i in 0..MAX_ENTRIES {
            cache.put(&format!("k{i}"), found(), false, 1 + i as u64);
        }
        assert_eq!(cache.len(), MAX_ENTRIES);
        assert!(cache.get("mine", 5).is_some());
        assert!(cache.get("k0", 5).is_none());
        assert!(cache.get(&format!("k{}", MAX_ENTRIES - 1), 5).is_some());
    }

    #[test]
    fn the_file_round_trips_and_bad_files_are_ignored() {
        let dir = std::env::temp_dir().join(format!("noir-lyrics-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("lyrics-cache.json");

        let mut cache = LyricsCache::load(&path);
        assert_eq!(cache.len(), 0);
        cache.put("song", found(), false, 42);
        cache.set_offset("song", 250);
        assert!(!path.with_extension("json.tmp").exists());

        let reloaded = LyricsCache::load(&path);
        assert_eq!(reloaded.get("song", 43), cache.get("song", 43));
        assert_eq!(reloaded.offset("song"), 250);

        fs::write(&path, b"{ not json").unwrap();
        assert_eq!(LyricsCache::load(&path).len(), 0);
        fs::write(&path, br#"{"version":99,"entries":{}}"#).unwrap();
        assert_eq!(LyricsCache::load(&path).len(), 0);
        // Unknown fields and a missing version-1 section are tolerated.
        fs::write(&path, br#"{"version":1,"future":true}"#).unwrap();
        assert_eq!(LyricsCache::load(&path).len(), 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
