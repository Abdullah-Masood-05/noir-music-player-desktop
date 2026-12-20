//! LRCLIB (https://lrclib.net): a free, open lyrics database that serves
//! synced (LRC) and plain lyrics. Asked politely: a descriptive User-Agent,
//! one request at a time and a stop at the first sign of a rate limit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use super::clean::{match_score, normalize, Cleaned};
use super::http::{self, Fetch};
use super::{lrc, Budget, Candidate, Lyrics, Query, Source};

const BASE: &str = "https://lrclib.net";
pub const USER_AGENT: &str = concat!(
    "NoirPlayer/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/Abdullah-Masood-05/noir-music-player-desktop)"
);
const MAX_BODY: u64 = 4 * 1024 * 1024;
/// How far a record's length may differ from the song's and still be it.
const DURATION_TOLERANCE: Duration = Duration::from_secs(2);
/// How many matches the manual search lists.
pub const MAX_CANDIDATES: usize = 8;

/// One song as LRCLIB describes it. Every field is optional: a record with a
/// missing or odd field is still read as far as it goes.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    track_name: Option<String>,
    artist_name: Option<String>,
    duration: Option<f64>,
    instrumental: Option<bool>,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

/// What a record has to offer.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    Synced(Lyrics),
    Plain(Lyrics),
    Instrumental,
}

fn text(field: &Option<String>) -> Option<&str> {
    field.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

impl Record {
    fn from_value(value: Value) -> Option<Self> {
        serde_json::from_value(value).ok()
    }

    pub fn title(&self) -> &str {
        text(&self.track_name).unwrap_or("")
    }

    pub fn artist(&self) -> &str {
        text(&self.artist_name).unwrap_or("")
    }

    pub fn duration(&self) -> Option<Duration> {
        self.duration
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .map(Duration::from_secs_f64)
    }

    /// Synced lyrics when the record has them and they read as LRC, else the
    /// plain text, else nothing.
    pub fn found(&self) -> Option<Found> {
        if self.instrumental == Some(true) {
            return Some(Found::Instrumental);
        }
        if let Some(synced) = text(&self.synced_lyrics) {
            let parsed = lrc::parse(synced);
            if parsed.synced && !parsed.lines.is_empty() {
                return Some(Found::Synced(Lyrics {
                    lines: parsed.lines,
                    synced: true,
                    source: Source::Lrclib,
                    credit: None,
                }));
            }
        }
        let plain = text(&self.plain_lyrics)?;
        let lines = lrc::plain_lines(plain.lines());
        (!lines.is_empty()).then_some(Found::Plain(Lyrics {
            lines,
            synced: false,
            source: Source::Lrclib,
            credit: None,
        }))
    }

    fn duration_matches(&self, wanted: Duration) -> bool {
        self.duration()
            .is_some_and(|got| got.abs_diff(wanted) <= DURATION_TOLERANCE)
    }

    /// A line for the manual search list.
    pub fn candidate(&self) -> Option<Candidate> {
        let found = self.found()?;
        let (synced, outcome) = match found {
            Found::Synced(lyrics) => (true, super::Outcome::Found(lyrics)),
            Found::Plain(lyrics) => (false, super::Outcome::Found(lyrics)),
            Found::Instrumental => (false, super::Outcome::Instrumental),
        };
        Some(Candidate {
            artist: self.artist().to_owned(),
            title: self.title().to_owned(),
            duration: self.duration(),
            synced,
            outcome,
        })
    }
}

/// `/api/get`: 200 is a record, 404 (`{"name":"TrackNotFound",...}`) is a
/// clean miss, and anything else, 429 and 5xx included, is a failure.
pub fn parse_get(status: u16, body: &str) -> Fetch<Record> {
    match status {
        200 => serde_json::from_str::<Value>(body)
            .ok()
            .filter(Value::is_object)
            .and_then(Record::from_value)
            .map_or(Fetch::Failed, Fetch::Hit),
        404 => Fetch::Miss,
        _ => Fetch::Failed,
    }
}

/// `/api/search`: 200 is an array of records, possibly empty.
pub fn parse_search(status: u16, body: &str) -> Fetch<Vec<Record>> {
    match status {
        200 => match serde_json::from_str::<Value>(body) {
            Ok(Value::Array(items)) => {
                let records: Vec<Record> =
                    items.into_iter().filter_map(Record::from_value).collect();
                if records.is_empty() {
                    Fetch::Miss
                } else {
                    Fetch::Hit(records)
                }
            }
            _ => Fetch::Failed,
        },
        404 => Fetch::Miss,
        _ => Fetch::Failed,
    }
}

/// The best record for a song, or none. Its length must be within two
/// seconds; after that synced lyrics beat plain, an exact title beats a
/// similar one and a matching artist beats a mismatch. A merely similar title
/// is only accepted together with a similar artist.
pub fn choose<'a>(
    records: &'a [Record],
    wanted: &[Cleaned],
    duration: Duration,
) -> Option<&'a Record> {
    let mut best: Option<(i32, &Record)> = None;
    for record in records {
        if !record.duration_matches(duration) {
            continue;
        }
        let Some(found) = record.found() else {
            continue;
        };
        let Some(mut score) = match_score(record.title(), record.artist(), wanted) else {
            continue;
        };
        if matches!(found, Found::Synced(_)) {
            score += 100;
        }
        if best.is_none_or(|(top, _)| score > top) {
            best = Some((score, record));
        }
    }
    best.map(|(_, record)| record)
}

fn encode(value: &str) -> String {
    urlencoding::encode(value).into_owned()
}

fn get_url(artist: &str, title: &str, album: Option<&str>, seconds: u64) -> String {
    let mut url = format!(
        "{BASE}/api/get?artist_name={}&track_name={}",
        encode(artist),
        encode(title)
    );
    if let Some(album) = album {
        url.push_str("&album_name=");
        url.push_str(&encode(album));
    }
    url.push_str(&format!("&duration={seconds}"));
    url
}

fn search_url(params: &[(&str, String)]) -> String {
    let query: Vec<String> = params
        .iter()
        .map(|(key, value)| format!("{key}={}", encode(value)))
        .collect();
    format!("{BASE}/api/search?{}", query.join("&"))
}

/// Placeholder and empty albums are left out; they only make `/api/get` miss.
fn album_param(album: &str) -> Option<&str> {
    let album = album.trim();
    (!album.is_empty() && !album.eq_ignore_ascii_case("unknown album")).then_some(album)
}

/// What a fuzzy search is asked for: the loosest reading of the song. With no
/// artist and an "A - B" title of unknown order, the words go in `q`.
fn search_params(candidates: &[Cleaned]) -> Vec<(&'static str, String)> {
    if candidates.len() > 1 {
        let first = &candidates[0];
        let words = [first.artist.as_deref().unwrap_or(""), &first.title];
        return vec![("q", words.join(" ").trim().to_owned())];
    }
    let loose = candidates[0].loose();
    match loose.artist {
        Some(artist) => vec![("track_name", loose.title), ("artist_name", artist)],
        None => vec![("track_name", loose.title)],
    }
}

fn request(agent: &ureq::Agent, url: &str) -> Option<http::Reply> {
    http::reply(agent.get(url).call(), MAX_BODY)
}

/// Looks the song up on LRCLIB: an exact `/api/get` first, then a search. At
/// most two requests, and the first rate limit or error ends it.
pub fn lookup(
    query: &Query,
    candidates: &[Cleaned],
    budget: &mut Budget,
    cancel: &AtomicBool,
) -> Fetch<Found> {
    let agent = http::agent(USER_AGENT);
    let seconds = query.duration.as_secs_f64().round() as u64;
    let primary = &candidates[0];

    if let Some(artist) = &primary.artist {
        if cancel.load(Ordering::Relaxed) || !budget.take() {
            return Fetch::Failed;
        }
        let url = get_url(artist, &primary.title, album_param(&query.album), seconds);
        let Some(reply) = request(&agent, &url) else {
            return Fetch::Failed;
        };
        match parse_get(reply.status, &reply.body) {
            Fetch::Hit(record) if record.duration_matches(query.duration) => {
                if let Some(found) = record.found() {
                    return Fetch::Hit(found);
                }
            }
            Fetch::Failed => return Fetch::Failed,
            Fetch::Hit(_) | Fetch::Miss => {}
        }
    }

    if cancel.load(Ordering::Relaxed) || !budget.take() {
        return Fetch::Failed;
    }
    let Some(reply) = request(&agent, &search_url(&search_params(candidates))) else {
        return Fetch::Failed;
    };
    match parse_search(reply.status, &reply.body) {
        Fetch::Hit(records) => {
            let wanted: Vec<Cleaned> = candidates.iter().flat_map(Cleaned::variants).collect();
            match choose(&records, &wanted, query.duration).and_then(Record::found) {
                Some(found) => Fetch::Hit(found),
                None => Fetch::Miss,
            }
        }
        Fetch::Miss => Fetch::Miss,
        Fetch::Failed => Fetch::Failed,
    }
}

/// The user's own search: up to [`MAX_CANDIDATES`] songs that have lyrics.
/// "artist - title" is searched by name first and, if that finds nothing, as
/// free text; anything else is free text.
pub fn search(text: &str, cancel: &AtomicBool) -> Fetch<Vec<Candidate>> {
    let agent = http::agent(USER_AGENT);
    let mut attempts: Vec<Vec<(&str, String)>> = Vec::new();
    if let Some((artist, title)) = super::clean::split_query(text) {
        attempts.push(vec![("track_name", title), ("artist_name", artist)]);
    }
    attempts.push(vec![("q", text.trim().to_owned())]);

    for params in attempts {
        if cancel.load(Ordering::Relaxed) {
            return Fetch::Failed;
        }
        let Some(reply) = request(&agent, &search_url(&params)) else {
            return Fetch::Failed;
        };
        match parse_search(reply.status, &reply.body) {
            Fetch::Hit(records) => {
                let candidates = candidates_of(&records);
                if !candidates.is_empty() {
                    return Fetch::Hit(candidates);
                }
            }
            Fetch::Miss => {}
            Fetch::Failed => return Fetch::Failed,
        }
    }
    Fetch::Miss
}

/// The records that have lyrics, as list entries. LRCLIB often holds a dozen
/// copies of one song, so entries that would look the same are listed once.
fn candidates_of(records: &[Record]) -> Vec<Candidate> {
    let mut seen: Vec<(String, String, Option<u64>, &'static str)> = Vec::new();
    let mut out = Vec::new();
    for candidate in records.iter().filter_map(Record::candidate) {
        let look = (
            normalize(&candidate.artist),
            normalize(&candidate.title),
            candidate.duration.map(|d| d.as_secs()),
            candidate.badge(),
        );
        if seen.contains(&look) {
            continue;
        }
        seen.push(look);
        out.push(candidate);
        if out.len() == MAX_CANDIDATES {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const GET: &str = r#"{"id":4021,"name":"End Of Beginning","trackName":"End Of Beginning","artistName":"Djo","albumName":"DECIDE","duration":159.0,"instrumental":false,"plainLyrics":"I'll be in the end\nOf beginning","syncedLyrics":"[00:12.50] I'll be in the end\n[00:15.00] Of beginning"}"#;
    const NOT_FOUND: &str =
        r#"{"code":404,"name":"TrackNotFound","message":"Failed to find specified track"}"#;

    fn cleaned(artist: &str, title: &str) -> Vec<Cleaned> {
        vec![Cleaned {
            artist: Some(artist.to_owned()),
            title: title.to_owned(),
        }]
    }

    #[test]
    fn a_found_record_reads_synced_lyrics() {
        let Fetch::Hit(record) = parse_get(200, GET) else {
            panic!("expected a record");
        };
        assert_eq!(record.title(), "End Of Beginning");
        assert_eq!(record.artist(), "Djo");
        assert_eq!(record.duration(), Some(Duration::from_secs(159)));
        let Some(Found::Synced(lyrics)) = record.found() else {
            panic!("expected synced lyrics");
        };
        assert!(lyrics.synced);
        assert_eq!(lyrics.source, Source::Lrclib);
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].text, "I'll be in the end");
        assert_eq!(lyrics.lines[0].time, Some(Duration::from_millis(12_500)));
    }

    #[test]
    fn plain_only_instrumental_and_empty_records() {
        let plain = r#"{"trackName":"A","artistName":"B","duration":100,"plainLyrics":"one\n\n\ntwo","syncedLyrics":null}"#;
        let Fetch::Hit(record) = parse_get(200, plain) else {
            panic!()
        };
        let Some(Found::Plain(lyrics)) = record.found() else {
            panic!("expected plain lyrics");
        };
        assert!(!lyrics.synced);
        assert_eq!(lyrics.lines.len(), 3);

        let instrumental = r#"{"trackName":"A","artistName":"B","duration":100,"instrumental":true,"plainLyrics":null,"syncedLyrics":null}"#;
        let Fetch::Hit(record) = parse_get(200, instrumental) else {
            panic!()
        };
        assert_eq!(record.found(), Some(Found::Instrumental));

        let empty = r#"{"trackName":"A","artistName":"B","duration":100,"plainLyrics":"  ","syncedLyrics":""}"#;
        let Fetch::Hit(record) = parse_get(200, empty) else {
            panic!()
        };
        assert_eq!(record.found(), None);

        // Synced text that is not LRC falls back to the plain lyrics.
        let odd = r#"{"duration":1,"plainLyrics":"words","syncedLyrics":"no stamps here"}"#;
        let Fetch::Hit(record) = parse_get(200, odd) else {
            panic!()
        };
        assert!(matches!(record.found(), Some(Found::Plain(_))));
    }

    #[test]
    fn statuses_and_bad_bodies() {
        assert_eq!(parse_get(404, NOT_FOUND), Fetch::Miss);
        assert_eq!(parse_get(429, "{}"), Fetch::Failed);
        assert_eq!(parse_get(503, ""), Fetch::Failed);
        assert_eq!(parse_get(500, "oops"), Fetch::Failed);
        for bad in [
            "",
            "null",
            "[]",
            "not json",
            "\"x\"",
            "{\"duration\":\"x\"}",
        ] {
            assert_eq!(parse_get(200, bad), Fetch::Failed, "{bad}");
        }
        assert_eq!(parse_search(404, NOT_FOUND), Fetch::Miss);
        assert_eq!(parse_search(200, "[]"), Fetch::Miss);
        assert_eq!(parse_search(429, "[]"), Fetch::Failed);
        assert_eq!(parse_search(200, "{}"), Fetch::Failed);
        assert_eq!(parse_search(200, "nope"), Fetch::Failed);
        // One odd record does not spoil the rest.
        let Fetch::Hit(records) =
            parse_search(200, r#"[1,null,{"duration":"x"},{"trackName":"A"}]"#)
        else {
            panic!()
        };
        assert_eq!(records.len(), 1);
    }

    fn record(title: &str, artist: &str, duration: f64, synced: bool) -> Record {
        Record {
            track_name: Some(title.to_owned()),
            artist_name: Some(artist.to_owned()),
            duration: Some(duration),
            instrumental: Some(false),
            plain_lyrics: Some("plain words".to_owned()),
            synced_lyrics: synced.then(|| "[00:01.00] words".to_owned()),
        }
    }

    #[test]
    fn the_duration_must_be_within_two_seconds() {
        let wanted = cleaned("Djo", "End Of Beginning");
        let at = Duration::from_secs(159);
        let near = [record("End Of Beginning", "Djo", 160.9, true)];
        assert!(choose(&near, &wanted, at).is_some());
        let far = [record("End Of Beginning", "Djo", 162.5, true)];
        assert!(choose(&far, &wanted, at).is_none());
        let unknown = Record {
            duration: None,
            ..record("End Of Beginning", "Djo", 0.0, true)
        };
        assert!(choose(&[unknown], &wanted, at).is_none());
    }

    #[test]
    fn synced_beats_plain_and_exact_beats_similar() {
        let wanted = cleaned("Djo", "End Of Beginning");
        let at = Duration::from_secs(159);
        let records = [
            record("End Of Beginning", "Djo", 159.0, false),
            record("End Of Beginning (Live)", "Djo", 159.0, true),
            record("End Of Beginning", "Djo", 159.0, true),
        ];
        let best = choose(&records, &wanted, at).unwrap();
        assert_eq!(best.title(), "End Of Beginning");
        assert!(matches!(best.found(), Some(Found::Synced(_))));
        // Synced is worth more than an exact title on a plain record.
        let records = [
            record("End Of Beginning", "Djo", 159.0, false),
            record("End Of Beginning (Live)", "Djo", 159.0, true),
        ];
        assert_eq!(
            choose(&records, &wanted, at).unwrap().title(),
            "End Of Beginning (Live)"
        );
    }

    #[test]
    fn a_different_song_is_never_chosen() {
        let wanted = cleaned("Djo", "End Of Beginning");
        let at = Duration::from_secs(159);
        let other = [record("Another Song", "Djo", 159.0, true)];
        assert!(choose(&other, &wanted, at).is_none());
        // A similar title by another artist is not enough.
        let cover = [record(
            "End Of Beginning Remix",
            "Someone Else",
            159.0,
            true,
        )];
        assert!(choose(&cover, &wanted, at).is_none());
        // An exact title by a differently credited artist still is.
        let credited = [record("End Of Beginning", "Joe Keery", 159.0, true)];
        assert!(choose(&credited, &wanted, at).is_some());
    }

    #[test]
    fn records_without_lyrics_are_skipped() {
        let wanted = cleaned("Djo", "End Of Beginning");
        let mut empty = record("End Of Beginning", "Djo", 159.0, false);
        empty.plain_lyrics = None;
        assert!(choose(&[empty], &wanted, Duration::from_secs(159)).is_none());
    }

    #[test]
    fn variants_of_the_song_match_the_record() {
        let wanted: Vec<Cleaned> = Cleaned {
            artist: Some("Imagine Dragons, JID".into()),
            title: "Enemy (feat. JID)".into(),
        }
        .variants();
        let records = [record("Enemy", "Imagine Dragons", 173.0, true)];
        assert!(choose(&records, &wanted, Duration::from_secs(174)).is_some());
    }

    #[test]
    fn urls_are_encoded_and_the_placeholder_album_is_left_out() {
        assert_eq!(
            get_url("Imagine Dragons & JID", "Enemy (feat. JID)", Some("Arcane"), 174),
            "https://lrclib.net/api/get?artist_name=Imagine%20Dragons%20%26%20JID&track_name=Enemy%20%28feat.%20JID%29&album_name=Arcane&duration=174"
        );
        assert_eq!(
            get_url("Djo", "End Of Beginning", None, 159),
            "https://lrclib.net/api/get?artist_name=Djo&track_name=End%20Of%20Beginning&duration=159"
        );
        assert_eq!(album_param("Unknown Album"), None);
        assert_eq!(album_param(" unknown album "), None);
        assert_eq!(album_param(""), None);
        assert_eq!(album_param("DECIDE"), Some("DECIDE"));
        assert_eq!(
            search_url(&[("q", "Djo - End".to_owned())]),
            "https://lrclib.net/api/search?q=Djo%20-%20End"
        );
        assert!(USER_AGENT.starts_with("NoirPlayer/"));
        assert!(USER_AGENT
            .ends_with("(https://github.com/Abdullah-Masood-05/noir-music-player-desktop)"));
    }

    #[test]
    fn search_parameters_follow_what_is_known() {
        let known = [Cleaned {
            artist: Some("Imagine Dragons, JID".into()),
            title: "Enemy (feat. JID)".into(),
        }];
        assert_eq!(
            search_params(&known),
            vec![
                ("track_name", "Enemy".to_owned()),
                ("artist_name", "Imagine Dragons".to_owned())
            ]
        );
        let unknown = [Cleaned {
            artist: None,
            title: "Enemy".into(),
        }];
        assert_eq!(
            search_params(&unknown),
            vec![("track_name", "Enemy".to_owned())]
        );
        let ambiguous = super::super::clean::candidates("Blinding Lights - The Weeknd", "");
        assert_eq!(
            search_params(&ambiguous),
            vec![("q", "Blinding Lights The Weeknd".to_owned())]
        );
    }

    #[test]
    fn the_manual_list_is_capped_and_skips_records_without_lyrics() {
        let mut records: Vec<Record> = (0..12)
            .map(|i| record(&format!("Song {i}"), "A", 100.0, i % 2 == 0))
            .collect();
        records[0].plain_lyrics = None;
        records[0].synced_lyrics = None;
        let list = candidates_of(&records);
        assert_eq!(list.len(), MAX_CANDIDATES);
        assert_eq!(list[0].title, "Song 1");
        assert!(!list[0].synced);
        assert!(list[1].synced);
    }

    #[test]
    fn copies_that_look_alike_are_listed_once() {
        let mut records = vec![
            record("End of Beginning", "Djo", 159.0, true),
            record("End Of Beginning", "djo", 159.4, true),
            record("End of Beginning", "Djo", 159.0, false),
            record("End of Beginning", "Djo", 163.0, true),
        ];
        records.push(records[0].clone());
        let list = candidates_of(&records);
        let badges: Vec<(&str, u64)> = list
            .iter()
            .map(|c| (c.badge(), c.duration.unwrap().as_secs()))
            .collect();
        assert_eq!(
            badges,
            vec![("Synced", 159), ("Plain", 159), ("Synced", 163)]
        );
    }

    #[test]
    #[ignore = "uses the network and LRCLIB"]
    fn live_lookup_finds_djo_end_of_beginning() {
        let query = Query {
            path: "End Of Beginning.mp3".into(),
            title: "End Of Beginning".into(),
            artist: "Djo".into(),
            album: "Unknown Album".into(),
            duration: Duration::from_secs(159),
        };
        let candidates = super::super::clean::candidates(&query.title, &query.artist);
        let mut budget = Budget::new();
        let found = lookup(&query, &candidates, &mut budget, &AtomicBool::new(false));
        println!("{found:?}");
        let Fetch::Hit(Found::Synced(lyrics)) = found else {
            panic!("expected synced lyrics from LRCLIB");
        };
        println!(
            "{} lines, first: {:?}",
            lyrics.lines.len(),
            lyrics.lines.first()
        );
        assert!(lyrics.lines.len() > 10);

        let list = search("Djo - End Of Beginning", &AtomicBool::new(false));
        let Fetch::Hit(list) = list else {
            panic!("expected search results, got {list:?}");
        };
        for c in &list {
            println!(
                "{} | {} | {:?} | synced {}",
                c.artist, c.title, c.duration, c.synced
            );
        }
        assert!(list.len() <= MAX_CANDIDATES);
        assert!(list.iter().any(|c| c.artist == "Djo"));
    }
}
