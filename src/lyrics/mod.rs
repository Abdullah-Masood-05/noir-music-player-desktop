//! Lyrics for the playing song: from a file next to it, from its tags, from
//! what an earlier lookup cached, or from LRCLIB and YouTube Music. Everything
//! here blocks, so callers run it on the background executor.

mod cache;
mod clean;
mod http;
mod lrc;
mod lrclib;
mod youtube;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::media::Track;
use cache::Stored;
use http::Fetch;

/// One line of lyrics. Plain lyrics have no times.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    #[serde(with = "millis", default)]
    pub time: Option<Duration>,
    pub text: String,
}

/// Where lyrics came from, shown under them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// A `.lrc` file next to the song.
    LocalLrc,
    /// A `.txt` file next to the song.
    LocalTxt,
    /// The song's own tags.
    Embedded,
    Lrclib,
    YoutubeMusic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    /// Every line has a time.
    pub synced: bool,
    pub source: Source,
    /// Who the lyrics are licensed from, when the source says.
    pub credit: Option<String>,
}

impl Lyrics {
    /// The footer under the lyrics: "LRCLIB", "YouTube Music · Musixmatch".
    pub fn attribution(&self) -> String {
        match self.source {
            Source::LocalLrc => "Local .lrc".to_owned(),
            Source::LocalTxt => "Local .txt".to_owned(),
            Source::Embedded => "Embedded".to_owned(),
            Source::Lrclib => "LRCLIB".to_owned(),
            Source::YoutubeMusic => match &self.credit {
                Some(credit) => format!("YouTube Music \u{b7} {credit}"),
                None => "YouTube Music".to_owned(),
            },
        }
    }

    /// The line to highlight at `position`, with the song's timing `offset`
    /// (milliseconds, positive for lyrics that should appear sooner) applied.
    pub fn current_line(&self, position: Duration, offset_ms: i32) -> Option<usize> {
        if !self.synced {
            return None;
        }
        let shifted = if offset_ms >= 0 {
            position.saturating_add(Duration::from_millis(offset_ms as u64))
        } else {
            position.saturating_sub(Duration::from_millis(u64::from(offset_ms.unsigned_abs())))
        };
        current_index(&self.lines, shifted)
    }

    /// Where to seek to make line `index` the current one under `offset_ms`:
    /// its time minus the offset.
    pub fn start_position(&self, index: usize, offset_ms: i32) -> Option<Duration> {
        let time = self.lines.get(index)?.time?;
        let shift = Duration::from_millis(u64::from(offset_ms.unsigned_abs()));
        Some(if offset_ms >= 0 {
            time.saturating_sub(shift)
        } else {
            time.saturating_add(shift)
        })
    }
}

/// What a lookup found.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Found(Lyrics),
    Instrumental,
    /// Every source answered and none has the song.
    NotFound,
    /// A source could not be asked or did not answer; worth trying again.
    Unavailable,
}

/// A song to find lyrics for.
#[derive(Debug, Clone)]
pub struct Query {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
}

impl Query {
    pub fn from_track(track: &Track) -> Self {
        Self {
            path: track.path.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration: track.duration,
        }
    }

    /// What the cache files this song under: the cleaned, normalised artist
    /// and title and the length in whole seconds. See [`cache`] for why this
    /// and not the file path.
    pub fn key(&self) -> String {
        let cleaned = clean::clean(&self.title, &self.artist);
        format!(
            "{}|{}|{}",
            clean::normalize(cleaned.artist.as_deref().unwrap_or("")),
            clean::normalize(&cleaned.title),
            self.duration.as_secs_f64().round() as u64
        )
    }
}

/// One entry of the "search again" list.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub artist: String,
    pub title: String,
    pub duration: Option<Duration>,
    pub synced: bool,
    outcome: Outcome,
}

impl Candidate {
    /// What picking it shows.
    pub fn outcome(&self) -> Outcome {
        self.outcome.clone()
    }

    /// "Synced", "Plain" or "Instrumental".
    pub fn badge(&self) -> &'static str {
        match (&self.outcome, self.synced) {
            (Outcome::Instrumental, _) => "Instrumental",
            (_, true) => "Synced",
            _ => "Plain",
        }
    }
}

/// How many online requests one song may cost: LRCLIB's exact lookup and its
/// search, then YouTube Music's search, watch-next page and lyrics page.
const MAX_REQUESTS: u8 = 5;

#[derive(Debug)]
pub struct Budget(u8);

impl Budget {
    pub fn new() -> Self {
        Self(MAX_REQUESTS)
    }

    /// Spends one request, if any is left.
    pub fn take(&mut self) -> bool {
        match self.0.checked_sub(1) {
            Some(left) => {
                self.0 = left;
                true
            }
            None => false,
        }
    }
}

/// The index of the last line at or before `position`, or `None` before the
/// first line. Lines must be sorted by time.
pub fn current_index(lines: &[Line], position: Duration) -> Option<usize> {
    lines
        .partition_point(|line| line.time.is_some_and(|time| time <= position))
        .checked_sub(1)
}

mod millis {
    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(value: &Option<Duration>, s: S) -> Result<S::Ok, S::Error> {
        value
            .map(|time| u64::try_from(time.as_millis()).unwrap_or(u64::MAX))
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Duration>, D::Error> {
        Ok(Option::<u64>::deserialize(d)?.map(Duration::from_millis))
    }
}

// ---------------------------------------------------------------------------
// Resolution

/// Finds lyrics for `query`. In order: the user's own choice, a `.lrc` or
/// `.txt` next to the file, the file's tags, the cache and, if `online`, LRCLIB
/// and then YouTube Music. Blocks; stops early when `cancel` is set.
pub fn resolve(query: &Query, online: bool, cancel: &AtomicBool) -> Outcome {
    let key = query.key();
    let now = cache::now();

    let cached = cache::shared().get(&key, now).cloned();
    if let Some(entry) = cached.as_ref().filter(|entry| entry.pinned) {
        return entry.result.clone().into_outcome();
    }
    if let Some(lyrics) = read_sidecar(&query.path) {
        return Outcome::Found(lyrics);
    }
    if let Some(lyrics) = read_embedded(&query.path) {
        return Outcome::Found(lyrics);
    }
    if let Some(entry) = cached {
        return entry.result.into_outcome();
    }
    if !online {
        // Nothing was asked, so nothing is learned: not cached.
        return Outcome::NotFound;
    }

    let (outcome, keep) = lookup_online(query, cancel);
    if cancel.load(Ordering::Relaxed) {
        return Outcome::Unavailable;
    }
    if let Some(stored) = keep.then(|| Stored::from_outcome(&outcome)).flatten() {
        cache::shared().put(&key, stored, false, now);
    }
    outcome
}

/// LRCLIB, then YouTube Music for synced lyrics, then LRCLIB's plain text.
/// Also says whether the outcome may be cached: only when every source that
/// was asked answered, so a network error or a rate limit is never remembered
/// as "no lyrics", and plain lyrics found while a source was down do not keep
/// better ones from turning up later.
fn lookup_online(query: &Query, cancel: &AtomicBool) -> (Outcome, bool) {
    let candidates = clean::candidates(&query.title, &query.artist);
    let mut budget = Budget::new();
    let mut degraded = false;
    let mut plain = None;

    match lrclib::lookup(query, &candidates, &mut budget, cancel) {
        Fetch::Hit(lrclib::Found::Synced(lyrics)) => return (Outcome::Found(lyrics), true),
        Fetch::Hit(lrclib::Found::Instrumental) => return (Outcome::Instrumental, true),
        Fetch::Hit(lrclib::Found::Plain(lyrics)) => plain = Some(lyrics),
        Fetch::Miss => {}
        Fetch::Failed => degraded = true,
    }
    if cancel.load(Ordering::Relaxed) {
        return (Outcome::Unavailable, false);
    }
    match youtube::lookup(query, &candidates, &mut budget, cancel) {
        Fetch::Hit(lyrics) => return (Outcome::Found(lyrics), true),
        Fetch::Miss => {}
        Fetch::Failed => degraded = true,
    }
    match plain {
        Some(lyrics) => (Outcome::Found(lyrics), !degraded),
        None if degraded => (Outcome::Unavailable, false),
        None => (Outcome::NotFound, true),
    }
}

/// The lyrics file next to the song: `name.lrc`, else `name.txt`, matching
/// the extension in any case.
fn read_sidecar(song: &Path) -> Option<Lyrics> {
    let folder = song.parent()?;
    let stem = song.file_stem()?;
    let siblings: Vec<PathBuf> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_stem() == Some(stem))
        .collect();
    for (extension, source) in [("lrc", Source::LocalLrc), ("txt", Source::LocalTxt)] {
        let Some(path) = siblings.iter().find(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
        }) else {
            continue;
        };
        if let Some(lyrics) = read_text_file(path).and_then(|text| from_text(&text, source)) {
            return Some(lyrics);
        }
    }
    None
}

/// Lyrics files are small; anything bigger is not one.
const MAX_LYRICS_FILE: u64 = 1024 * 1024;

fn read_text_file(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_LYRICS_FILE {
        return None;
    }
    Some(String::from_utf8_lossy(&fs::read(path).ok()?).into_owned())
}

fn read_embedded(path: &Path) -> Option<Lyrics> {
    from_text(&crate::media::read_lyrics(path)?, Source::Embedded)
}

/// Text that may or may not be LRC, as lyrics. `None` when it is empty.
fn from_text(text: &str, source: Source) -> Option<Lyrics> {
    let parsed = lrc::parse(text);
    (!parsed.lines.is_empty()).then_some(Lyrics {
        lines: parsed.lines,
        synced: parsed.synced,
        source,
        credit: None,
    })
}

// ---------------------------------------------------------------------------
// What the user can do about it

/// Searches LRCLIB for what the user typed. Always asks, whatever the
/// "Online lyrics" setting says: the user just asked.
pub fn search(text: &str, cancel: &AtomicBool) -> Result<Vec<Candidate>, SearchError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    match lrclib::search(text, cancel) {
        Fetch::Hit(candidates) => Ok(candidates),
        Fetch::Miss => Ok(Vec::new()),
        Fetch::Failed => Err(SearchError),
    }
}

/// LRCLIB could not be reached or did not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchError;

/// Remembers `candidate` as the lyrics of the song, over every source.
pub fn choose_candidate(query: &Query, candidate: &Candidate) {
    if let Some(stored) = Stored::from_outcome(&candidate.outcome) {
        cache::shared().put(&query.key(), stored, true, cache::now());
    }
}

/// Remembers that the song has no lyrics, whatever the sources say.
pub fn mark_no_lyrics(query: &Query) {
    cache::shared().put(&query.key(), Stored::NotFound, true, cache::now());
}

/// "Artist - Title" for the search box, from the cleaned tags.
pub fn suggested_search(query: &Query) -> String {
    let cleaned = clean::clean(&query.title, &query.artist);
    match cleaned.artist {
        Some(artist) => format!("{artist} - {}", cleaned.title),
        None => cleaned.title,
    }
}

/// Forgets the cached result and the user's choice for the song.
pub fn forget(query: &Query) {
    cache::shared().remove(&query.key());
}

/// The song's saved timing offset, in milliseconds.
pub fn offset(query: &Query) -> i32 {
    cache::shared().offset(&query.key())
}

/// The most the timing may be shifted either way, in milliseconds.
pub const MAX_OFFSET_MS: i32 = 30_000;

pub fn save_offset(query: &Query, milliseconds: i32) {
    cache::shared().set_offset(
        &query.key(),
        milliseconds.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS),
    );
}

#[cfg(test)]
impl Lyrics {
    pub fn plain_for_test(text: &str) -> Self {
        Self {
            lines: lrc::plain_lines(text.lines()),
            synced: false,
            source: Source::Lrclib,
            credit: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(ms: u64, text: &str) -> Line {
        Line {
            time: Some(Duration::from_millis(ms)),
            text: text.to_owned(),
        }
    }

    fn synced(lines: Vec<Line>) -> Lyrics {
        Lyrics {
            lines,
            synced: true,
            source: Source::Lrclib,
            credit: None,
        }
    }

    #[test]
    fn the_current_line_is_the_last_one_at_or_before_the_position() {
        let lines = vec![
            line(1000, "a"),
            line(2000, "b"),
            line(2000, "c"),
            line(5000, "d"),
        ];
        let at = |ms| current_index(&lines, Duration::from_millis(ms));
        assert_eq!(at(0), None);
        assert_eq!(at(999), None);
        assert_eq!(at(1000), Some(0));
        assert_eq!(at(1999), Some(0));
        assert_eq!(at(2000), Some(2));
        assert_eq!(at(4999), Some(2));
        assert_eq!(at(5000), Some(3));
        assert_eq!(at(9_999_999), Some(3));
        assert_eq!(current_index(&[], Duration::from_secs(1)), None);
    }

    #[test]
    fn the_offset_shifts_the_position_and_never_underflows() {
        let lyrics = synced(vec![line(1000, "a"), line(2000, "b")]);
        let at = |ms, offset| lyrics.current_line(Duration::from_millis(ms), offset);
        assert_eq!(at(1500, 0), Some(0));
        // Positive: lyrics come sooner.
        assert_eq!(at(1500, 500), Some(1));
        // Negative: lyrics come later.
        assert_eq!(at(2200, -500), Some(0));
        assert_eq!(at(100, -500), None);
        assert_eq!(at(0, i32::MIN), None);
        assert_eq!(at(0, i32::MAX), Some(1));
    }

    #[test]
    fn a_click_seeks_to_the_line_time_minus_the_offset() {
        let lyrics = synced(vec![line(1000, "a"), line(2000, "b")]);
        let at = |i, offset| lyrics.start_position(i, offset).map(|d| d.as_millis());
        assert_eq!(at(1, 0), Some(2000));
        assert_eq!(at(1, 500), Some(1500));
        assert_eq!(at(1, -500), Some(2500));
        assert_eq!(at(0, 5000), Some(0));
        assert_eq!(at(2, 0), None);
        // Seeking there makes that line the current one.
        for offset in [-500, 0, 500] {
            let position = lyrics.start_position(1, offset).unwrap();
            assert_eq!(lyrics.current_line(position, offset), Some(1));
        }
    }

    #[test]
    fn plain_lyrics_have_no_current_line() {
        let plain = Lyrics::plain_for_test("one\ntwo");
        assert_eq!(plain.current_line(Duration::from_secs(10), 0), None);
    }

    #[test]
    fn attribution_names_the_source() {
        let mut lyrics = synced(vec![line(0, "a")]);
        assert_eq!(lyrics.attribution(), "LRCLIB");
        lyrics.source = Source::YoutubeMusic;
        assert_eq!(lyrics.attribution(), "YouTube Music");
        lyrics.credit = Some("Musixmatch".into());
        assert_eq!(lyrics.attribution(), "YouTube Music \u{b7} Musixmatch");
        lyrics.source = Source::Embedded;
        assert_eq!(lyrics.attribution(), "Embedded");
        lyrics.source = Source::LocalLrc;
        assert_eq!(lyrics.attribution(), "Local .lrc");
    }

    #[test]
    fn the_budget_runs_out() {
        let mut budget = Budget::new();
        assert!((0..MAX_REQUESTS).all(|_| budget.take()));
        assert!(!budget.take());
        assert!(!budget.take());
    }

    #[test]
    fn the_key_ignores_noise_in_the_tags_but_not_the_song_or_its_length() {
        let query = |title: &str, artist: &str, secs: u64| Query {
            path: "x.mp3".into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration: Duration::from_secs(secs),
        };
        let plain = query("End Of Beginning", "Djo", 159).key();
        assert_eq!(plain, "djo|end of beginning|159");
        assert_eq!(
            query("Djo - End Of Beginning (Lyrics)", "Unknown Artist", 159).key(),
            plain
        );
        assert_ne!(query("End Of Beginning", "Djo", 200).key(), plain);
        assert_ne!(query("Another", "Djo", 159).key(), plain);
    }

    #[test]
    fn lyrics_survive_the_cache_format() {
        let lyrics = synced(vec![line(1500, "a"), line(0, "")]);
        let json = serde_json::to_string(&Stored::Found(lyrics.clone())).unwrap();
        let back: Stored = serde_json::from_str(&json).unwrap();
        assert_eq!(back, Stored::Found(lyrics));
        let plain = Lyrics::plain_for_test("x");
        let back: Stored =
            serde_json::from_str(&serde_json::to_string(&Stored::Found(plain.clone())).unwrap())
                .unwrap();
        assert_eq!(back, Stored::Found(plain));
    }

    #[test]
    fn lrc_text_is_synced_and_other_text_is_plain() {
        let synced = from_text("[00:01.00]a\n[00:02.00]b", Source::Embedded).unwrap();
        assert!(synced.synced);
        let plain = from_text("a\nb", Source::Embedded).unwrap();
        assert!(!plain.synced);
        assert!(from_text("  \n ", Source::Embedded).is_none());
    }

    fn temp_folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("noir-lyrics-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_lrc_file_next_to_the_song_wins_over_txt_and_ignores_extension_case() {
        let dir = temp_folder("sidecar");
        let song = dir.join("Song.mp3");
        fs::write(&song, b"").unwrap();
        assert!(read_sidecar(&song).is_none());

        fs::write(dir.join("Song.TXT"), "plain words").unwrap();
        let found = read_sidecar(&song).unwrap();
        assert_eq!(found.source, Source::LocalTxt);
        assert!(!found.synced);

        fs::write(dir.join("Song.LrC"), "[00:01.00]timed").unwrap();
        let found = read_sidecar(&song).unwrap();
        assert_eq!(found.source, Source::LocalLrc);
        assert!(found.synced);
        assert_eq!(found.lines[0].text, "timed");

        // A different song's file is not this song's.
        fs::write(dir.join("Other.lrc"), "[00:01.00]other").unwrap();
        fs::remove_file(dir.join("Song.LrC")).unwrap();
        assert_eq!(read_sidecar(&song).unwrap().source, Source::LocalTxt);

        // An empty .lrc falls through to the .txt.
        fs::write(dir.join("Song.lrc"), "\n").unwrap();
        assert_eq!(read_sidecar(&song).unwrap().source, Source::LocalTxt);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_text_file_with_stamps_is_synced() {
        let dir = temp_folder("txt");
        let song = dir.join("Song.flac");
        fs::write(dir.join("Song.txt"), "\u{feff}[00:01.00]a\r\n[00:02.00]b").unwrap();
        let found = read_sidecar(&song).unwrap();
        assert!(found.synced);
        assert_eq!(found.lines.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "uses the network, LRCLIB and YouTube Music"]
    fn live_resolve_finds_synced_lyrics_for_djo_end_of_beginning() {
        let query = Query {
            path: PathBuf::from("does-not-exist/End Of Beginning.mp3"),
            title: "Djo - End Of Beginning (Lyrics)".into(),
            artist: "Unknown Artist".into(),
            album: "Unknown Album".into(),
            duration: Duration::from_secs(159),
        };
        let started = std::time::Instant::now();
        let outcome = resolve(&query, true, &AtomicBool::new(false));
        println!("took {:?}", started.elapsed());
        let Outcome::Found(lyrics) = outcome else {
            panic!("expected lyrics, got {outcome:?}");
        };
        println!("{} ({} lines)", lyrics.attribution(), lyrics.lines.len());
        assert!(lyrics.synced);
        forget(&query);
    }
}
