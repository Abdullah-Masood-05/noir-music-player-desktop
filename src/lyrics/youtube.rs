//! Timed lyrics from YouTube Music, the ones its player shows with the song
//! (usually licensed from Musixmatch). Finding them takes three requests: a
//! search for the song's video, the video's "watch next" page, which names its
//! lyrics page, and that page.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{json, Value};

use super::clean::{match_score, Cleaned};
use super::http::{self, Fetch};
use super::{Budget, Line, Lyrics, Query, Source};
use crate::ytmusic::Song;

const NEXT_ENDPOINT: &str = "https://music.youtube.com/youtubei/v1/next?prettyPrint=false";
const BROWSE_ENDPOINT: &str = "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false";
const WEB_CLIENT_VERSION: &str = "1.20241111.01.00";
const WEB_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
const ANDROID_CLIENT_VERSION: &str = "7.21.50";
const ANDROID_USER_AGENT: &str =
    "com.google.android.apps.youtube.music/7.21.50 (Linux; U; Android 14) gzip";
/// The lyrics page is about 640 KB; the watch-next page is smaller.
const MAX_BODY: u64 = 4 * 1024 * 1024;
/// How far a search result's length may differ from the song's.
const DURATION_TOLERANCE: Duration = Duration::from_secs(3);
/// More lines than any real song has; keeps a hostile answer small.
const MAX_LINES: usize = 2000;

/// The first search result that is this song: within three seconds of its
/// length and matching on title (and artist, unless the title is exact).
pub fn pick_song<'a>(
    songs: &'a [Song],
    wanted: &[Cleaned],
    duration: Duration,
) -> Option<&'a Song> {
    songs.iter().find(|song| {
        song.duration.is_some_and(|secs| {
            Duration::from_secs(u64::from(secs)).abs_diff(duration) <= DURATION_TOLERANCE
        }) && match_score(&song.title, &song.artist, wanted).is_some()
    })
}

/// The browse id of the lyrics page, which is the one starting `MPLYt`, among
/// the tabs of a watch-next answer. Videos without lyrics have no such tab.
pub fn lyrics_browse_id(root: &Value) -> Option<String> {
    root.pointer(
        "/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs",
    )?
    .as_array()?
    .iter()
    .filter_map(|tab| {
        tab.pointer("/tabRenderer/endpoint/browseEndpoint/browseId")?
            .as_str()
    })
    .find(|id| id.starts_with("MPLYt"))
    .map(str::to_owned)
}

/// The synced lines of a lyrics page, and who they came from, as in
/// "Source: Musixmatch". `None` when the page has no timed lyrics.
pub fn timed_lyrics(root: &Value) -> Option<(Vec<Line>, Option<String>)> {
    let data = root.pointer(
        "/contents/elementRenderer/newElement/type/componentType/model/timedLyricsModel/lyricsData",
    )?;
    let mut timed: Vec<(u64, String)> = data
        .get("timedLyricsData")?
        .as_array()?
        .iter()
        .take(MAX_LINES)
        .filter_map(|line| {
            let text = line.get("lyricLine")?.as_str()?.trim().to_owned();
            let start = line.pointer("/cueRange/startTimeMilliseconds")?;
            let start = start
                .as_str()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .or_else(|| start.as_u64())?;
            Some((start, text))
        })
        .collect();
    if timed.iter().all(|(_, text)| text.is_empty()) {
        return None;
    }
    timed.sort_by_key(|(start, _)| *start);
    let lines = timed
        .into_iter()
        .map(|(start, text)| Line {
            time: Some(Duration::from_millis(start)),
            text,
        })
        .collect();
    let credit = data
        .get("sourceMessage")
        .and_then(Value::as_str)
        .map(|message| {
            let message = message.trim();
            message
                .strip_prefix("Source:")
                .unwrap_or(message)
                .trim()
                .to_owned()
        })
        .filter(|credit| !credit.is_empty());
    Some((lines, credit))
}

fn web_body(video_id: &str) -> String {
    json!({
        "context": {"client": {
            "clientName": "WEB_REMIX",
            "clientVersion": WEB_CLIENT_VERSION,
            "hl": "en",
            "gl": "US",
        }},
        "videoId": video_id,
        "isAudioOnly": true,
    })
    .to_string()
}

fn browse_body(browse_id: &str) -> String {
    json!({
        "context": {"client": {
            "clientName": "ANDROID_MUSIC",
            "clientVersion": ANDROID_CLIENT_VERSION,
        }},
        "browseId": browse_id,
    })
    .to_string()
}

fn post(user_agent: &str, url: &str, body: String) -> Option<Value> {
    let agent = http::agent(user_agent);
    let reply = http::reply(
        agent
            .post(url)
            .header("content-type", "application/json")
            .header("origin", "https://music.youtube.com")
            .header("referer", "https://music.youtube.com/")
            .send(body),
        MAX_BODY,
    )?;
    if reply.status != 200 {
        return None;
    }
    serde_json::from_str(&reply.body).ok()
}

/// The timed lyrics of a video: two requests.
pub fn fetch(video_id: &str, budget: &mut Budget, cancel: &AtomicBool) -> Fetch<Lyrics> {
    if !crate::ytdlp::valid_video_id(video_id) {
        return Fetch::Miss;
    }
    if cancel.load(Ordering::Relaxed) || !budget.take() {
        return Fetch::Failed;
    }
    let Some(next) = post(WEB_USER_AGENT, NEXT_ENDPOINT, web_body(video_id)) else {
        return Fetch::Failed;
    };
    let Some(browse_id) = lyrics_browse_id(&next) else {
        return Fetch::Miss;
    };
    if cancel.load(Ordering::Relaxed) || !budget.take() {
        return Fetch::Failed;
    }
    let Some(page) = post(ANDROID_USER_AGENT, BROWSE_ENDPOINT, browse_body(&browse_id)) else {
        return Fetch::Failed;
    };
    match timed_lyrics(&page) {
        Some((lines, credit)) => Fetch::Hit(Lyrics {
            lines,
            synced: true,
            source: Source::YoutubeMusic,
            credit,
        }),
        None => Fetch::Miss,
    }
}

/// Finds the song on YouTube Music, then its timed lyrics. Discover files do
/// not keep their video id in the name or the tags, so the song is searched
/// for by artist and title.
pub fn lookup(
    query: &Query,
    candidates: &[Cleaned],
    budget: &mut Budget,
    cancel: &AtomicBool,
) -> Fetch<Lyrics> {
    let primary = &candidates[0];
    let words = format!(
        "{} {}",
        primary.artist.as_deref().unwrap_or(""),
        primary.title
    );
    if words.trim().is_empty() || cancel.load(Ordering::Relaxed) || !budget.take() {
        return Fetch::Failed;
    }
    let songs = match crate::ytmusic::search(words.trim(), cancel) {
        Ok(songs) => songs,
        Err(_) => return Fetch::Failed,
    };
    let wanted: Vec<Cleaned> = candidates.iter().flat_map(Cleaned::variants).collect();
    match pick_song(&songs, &wanted, query.duration) {
        Some(song) => fetch(&song.id, budget, cancel),
        None => Fetch::Miss,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Trimmed from the shape of a live "next" answer: the tabs are Up next,
    // Lyrics and Related; only Lyrics has an MPLYt browse id.
    const NEXT: &str = r#"{"contents":{"singleColumnMusicWatchNextResultsRenderer":{"tabbedRenderer":{"watchNextTabbedResultsRenderer":{"tabs":[
        {"tabRenderer":{"title":"Up next","content":{"musicQueueRenderer":{}}}},
        {"tabRenderer":{"title":"Lyrics","endpoint":{"browseEndpoint":{"browseId":"MPLYt_abc123-XYZ","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_TRACK_LYRICS"}}}}}},
        {"tabRenderer":{"title":"Related","endpoint":{"browseEndpoint":{"browseId":"MPTRt_other"}}}}]}}}}}"#;

    // Trimmed from a live lyrics page. Lines are deliberately out of order,
    // and the second has its time as a number.
    const PAGE: &str = r#"{"contents":{"elementRenderer":{"newElement":{"type":{"componentType":{"model":{"timedLyricsModel":{"lyricsData":{
        "timedLyricsData":[
            {"lyricLine":"Of beginning ","cueRange":{"startTimeMilliseconds":"15000","endTimeMilliseconds":"18000","metadata":{"id":"2"}}},
            {"lyricLine":"I'll be in the end","cueRange":{"startTimeMilliseconds":"12500","endTimeMilliseconds":"15000","metadata":{"id":"1"}}},
            {"lyricLine":"","cueRange":{"startTimeMilliseconds":20000}},
            {"lyricLine":"no time","cueRange":{}},
            {"cueRange":{"startTimeMilliseconds":"21000"}}
        ],
        "sourceMessage":"Source: Musixmatch"}}}}}}}}}"#;

    #[test]
    fn the_lyrics_tab_is_found_by_its_browse_id() {
        let root: Value = serde_json::from_str(NEXT).unwrap();
        assert_eq!(lyrics_browse_id(&root).as_deref(), Some("MPLYt_abc123-XYZ"));
        let without = json!({"contents":{"singleColumnMusicWatchNextResultsRenderer":{"tabbedRenderer":{"watchNextTabbedResultsRenderer":{"tabs":[
            {"tabRenderer":{"title":"Lyrics","unselectable":true}},
            {"tabRenderer":{"endpoint":{"browseEndpoint":{"browseId":"MPTRt_other"}}}}]}}}}});
        assert_eq!(lyrics_browse_id(&without), None);
    }

    #[test]
    fn timed_lines_are_sorted_and_credited() {
        let root: Value = serde_json::from_str(PAGE).unwrap();
        let (lines, credit) = timed_lyrics(&root).unwrap();
        assert_eq!(credit.as_deref(), Some("Musixmatch"));
        let rows: Vec<(u128, &str)> = lines
            .iter()
            .map(|l| (l.time.unwrap().as_millis(), l.text.as_str()))
            .collect();
        assert_eq!(
            rows,
            vec![
                (12_500, "I'll be in the end"),
                (15_000, "Of beginning"),
                (20_000, "")
            ]
        );
    }

    #[test]
    fn the_credit_is_optional_and_may_lack_its_prefix() {
        let page = |message: Value| {
            json!({"contents":{"elementRenderer":{"newElement":{"type":{"componentType":{"model":{"timedLyricsModel":{"lyricsData":{
                "timedLyricsData":[{"lyricLine":"x","cueRange":{"startTimeMilliseconds":"1"}}],
                "sourceMessage": message}}}}}}}}})
        };
        assert_eq!(
            timed_lyrics(&page(json!("LyricFind")))
                .unwrap()
                .1
                .as_deref(),
            Some("LyricFind")
        );
        assert_eq!(timed_lyrics(&page(json!("Source:  "))).unwrap().1, None);
        assert_eq!(timed_lyrics(&page(json!(null))).unwrap().1, None);
    }

    #[test]
    fn malformed_pages_have_no_lyrics_and_do_not_panic() {
        for bad in [
            "null",
            "[]",
            "{}",
            r#"{"contents":"x"}"#,
            r#"{"contents":{"elementRenderer":{"newElement":{"type":{"componentType":{"model":{"timedLyricsModel":{"lyricsData":{}}}}}}}}}"#,
            r#"{"contents":{"elementRenderer":{"newElement":{"type":{"componentType":{"model":{"timedLyricsModel":{"lyricsData":{"timedLyricsData":"x"}}}}}}}}}"#,
            r#"{"contents":{"elementRenderer":{"newElement":{"type":{"componentType":{"model":{"timedLyricsModel":{"lyricsData":{"timedLyricsData":[1,null,{"lyricLine":5}]}}}}}}}}}"#,
            r#"{"contents":{"elementRenderer":{"newElement":{"type":{"componentType":{"model":{"timedLyricsModel":{"lyricsData":{"timedLyricsData":[{"lyricLine":"  ","cueRange":{"startTimeMilliseconds":"1"}}]}}}}}}}}}"#,
        ] {
            let root: Value = serde_json::from_str(bad).unwrap();
            assert!(timed_lyrics(&root).is_none(), "{bad}");
            assert!(lyrics_browse_id(&root).is_none(), "{bad}");
        }
    }

    fn song(id: &str, title: &str, artist: &str, duration: Option<u32>) -> Song {
        Song {
            id: id.to_owned(),
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: None,
            duration,
            thumbnail: None,
        }
    }

    #[test]
    fn the_first_result_of_the_right_length_and_name_is_chosen() {
        let wanted = vec![Cleaned {
            artist: Some("Djo".into()),
            title: "End Of Beginning".into(),
        }];
        let at = Duration::from_secs(159);
        let songs = [
            song("aaaaaaaaaaa", "End Of Beginning (Live)", "Djo", Some(250)),
            song("bbbbbbbbbbb", "Another Song", "Djo", Some(159)),
            song("ccccccccccc", "End Of Beginning", "Djo", None),
            song("ddddddddddd", "End Of Beginning", "Djo", Some(162)),
            song("eeeeeeeeeee", "End Of Beginning", "Djo", Some(159)),
        ];
        assert_eq!(pick_song(&songs, &wanted, at).unwrap().id, "ddddddddddd");
        assert!(pick_song(&songs[..3], &wanted, at).is_none());
        let late = [song("fffffffffff", "End Of Beginning", "Djo", Some(163))];
        assert!(pick_song(&late, &wanted, at).is_none());
    }

    #[test]
    fn request_bodies_name_the_right_clients() {
        let next: Value = serde_json::from_str(&web_body("vxa8ShIm9yw")).unwrap();
        assert_eq!(next["context"]["client"]["clientName"], "WEB_REMIX");
        assert_eq!(next["videoId"], "vxa8ShIm9yw");
        assert_eq!(next["isAudioOnly"], true);
        let browse: Value = serde_json::from_str(&browse_body("MPLYt_x")).unwrap();
        assert_eq!(browse["context"]["client"]["clientName"], "ANDROID_MUSIC");
        assert_eq!(browse["context"]["client"]["clientVersion"], "7.21.50");
        assert_eq!(browse["browseId"], "MPLYt_x");
    }

    #[test]
    #[ignore = "uses the network and YouTube Music"]
    fn live_lookup_finds_timed_lyrics_for_djo_end_of_beginning() {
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
        let Fetch::Hit(lyrics) = found else {
            panic!("expected timed lyrics, got {found:?}");
        };
        println!(
            "{} lines, credit {:?}, first {:?}",
            lyrics.lines.len(),
            lyrics.credit,
            lyrics.lines.first()
        );
        assert!(lyrics.synced);
        assert!(lyrics.lines.len() > 10);
        assert!(lyrics.lines.windows(2).all(|w| w[0].time <= w[1].time));
    }
}
