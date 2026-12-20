//! Turns the title and artist of a library file into something a lyrics
//! service can match. Files named by a downloader or tagged by hand carry
//! numbering, "(Official Video)" and "Artist - Title" in the title field; the
//! services want the bare song and its artist. Everything here is pure.

/// A song as the lyrics services should see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    /// `None` when the file gives no usable artist.
    pub artist: Option<String>,
    pub title: String,
}

const AUDIO_EXTENSIONS: [&str; 10] = [
    "mp3", "flac", "m4a", "wav", "ogg", "opus", "aac", "wma", "aiff", "alac",
];

/// Words that only ever describe the upload, never the song. A bracket or a
/// trailing " - " part made of nothing else is removed.
const JUNK_WORDS: [&str; 22] = [
    "official",
    "music",
    "video",
    "lyrics",
    "lyric",
    "lyrical",
    "audio",
    "visualizer",
    "visualiser",
    "hd",
    "4k",
    "hq",
    "mv",
    "explicit",
    "clean",
    "remastered",
    "remaster",
    "full",
    "song",
    "with",
    "letra",
    "oficial",
];

const PLACEHOLDER_ARTISTS: [&str; 5] =
    ["unknown", "unknown artist", "va", "various artists", "n a"];

/// Lowercase letters and digits separated by single spaces, so that
/// "Don't Stop" and "dont stop" compare equal.
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '\'' || c == '\u{2019}' {
            continue;
        }
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// Tags that say nothing: "Unknown Artist", "<unknown>", "Various Artists".
pub fn is_placeholder_artist(artist: &str) -> bool {
    let normalized = normalize(artist);
    normalized.is_empty() || PLACEHOLDER_ARTISTS.contains(&normalized.as_str())
}

/// Whether two names plausibly name the same thing: equal once normalised, or
/// one contains the other ("Imagine Dragons, JID" and "Imagine Dragons").
pub fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (normalize(a), normalize(b));
    // Whole words only, so that the artist "A" does not match every title.
    let (padded_a, padded_b) = (format!(" {a} "), format!(" {b} "));
    !a.is_empty() && !b.is_empty() && (padded_a.contains(&padded_b) || padded_b.contains(&padded_a))
}

/// How well a service's `title` and `artist` match the song, or `None` when
/// they do not. An exact title scores above a similar one, and a matching
/// artist adds to either. A title that is only similar is accepted solely
/// together with a similar artist, so "End Of Beginning Remix" by someone else
/// is not "End Of Beginning" by Djo.
pub fn match_score(title: &str, artist: &str, wanted: &[Cleaned]) -> Option<i32> {
    let title_key = normalize(title);
    let exact_title = wanted.iter().any(|w| normalize(&w.title) == title_key);
    if !exact_title && !wanted.iter().any(|w| similar(&w.title, title)) {
        return None;
    }
    let artists: Vec<&str> = wanted.iter().filter_map(|w| w.artist.as_deref()).collect();
    let artist_key = normalize(artist);
    let exact_artist = artists.iter().any(|a| normalize(a) == artist_key);
    let similar_artist = exact_artist || artists.iter().any(|a| similar(a, artist));
    if !exact_title && !artists.is_empty() && !similar_artist {
        return None;
    }
    let title_points = if exact_title { 40 } else { 10 };
    let artist_points = if exact_artist {
        30
    } else if similar_artist {
        15
    } else {
        0
    };
    Some(title_points + artist_points)
}

/// The song to look up, from the title and artist tags of a file.
pub fn clean(title: &str, artist: &str) -> Cleaned {
    candidates(title, artist).swap_remove(0)
}

/// Readings of the tags, best first. There is a second one only when there is
/// no artist and the title reads "A - B", which could be either order.
pub fn candidates(title: &str, artist: &str) -> Vec<Cleaned> {
    let tagged = Some(collapse(artist)).filter(|a| !is_placeholder_artist(a));
    let text = clean_text(title);
    let parts = split_parts(&text);

    // A title that was nothing but upload junk falls back to what was there.
    let joined = parts.join(" - ");
    let whole = if joined.is_empty() {
        collapse(title)
    } else {
        joined
    };
    if parts.len() < 2 {
        return vec![Cleaned {
            artist: tagged,
            title: whole,
        }];
    }
    let left = parts[0].clone();
    let right = parts[1..].join(" - ");
    match tagged {
        Some(artist) => {
            let (artist, title) = if similar(&artist, &left) {
                (left, right)
            } else if similar(&artist, &right) {
                (right, left)
            } else {
                // The dash is part of the title ("Song - Live at Wembley").
                (artist, whole)
            };
            vec![Cleaned {
                artist: Some(artist),
                title,
            }]
        }
        None => vec![
            Cleaned {
                artist: Some(left.clone()),
                title: right.clone(),
            },
            Cleaned {
                artist: Some(right),
                title: left,
            },
        ],
    }
}

impl Cleaned {
    /// Progressively looser forms, this one first, with repeats removed:
    /// without `feat.`, without a trailing "(...)", with only the first
    /// artist of a list.
    pub fn variants(&self) -> Vec<Cleaned> {
        let mut out = vec![self.clone()];
        let mut push = |next: Cleaned| {
            if !out.iter().any(|seen| same(seen, &next)) {
                out.push(next);
            }
        };
        let no_feat = Cleaned {
            artist: self.artist.as_deref().map(strip_feat),
            title: strip_feat(&self.title),
        };
        push(no_feat.clone());
        let no_paren = Cleaned {
            artist: no_feat.artist.clone(),
            title: strip_trailing_group(&no_feat.title),
        };
        push(no_paren.clone());
        push(Cleaned {
            artist: no_paren.artist.as_deref().map(first_artist),
            title: no_paren.title,
        });
        out
    }

    /// The loosest variant: what a fuzzy search should be asked for.
    pub fn loose(&self) -> Cleaned {
        self.variants().pop().unwrap_or_else(|| self.clone())
    }
}

fn same(a: &Cleaned, b: &Cleaned) -> bool {
    normalize(&a.title) == normalize(&b.title)
        && a.artist.as_deref().map(normalize) == b.artist.as_deref().map(normalize)
}

/// "artist - title" as typed into a search box, split at the first dash.
pub fn split_query(query: &str) -> Option<(String, String)> {
    let normalized = query
        .replace('\u{a0}', " ")
        .replace(" \u{2013} ", " - ")
        .replace(" \u{2014} ", " - ");
    let (artist, title) = normalized.split_once(" - ")?;
    let (artist, title) = (collapse(artist), collapse(title));
    (!artist.is_empty() && !title.is_empty()).then_some((artist, title))
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Everything that does not need the artist: extension, underscores, track
/// number, `| ...` tails and bracketed upload junk.
fn clean_text(raw: &str) -> String {
    let mut text = raw.trim().to_owned();
    if let Some((stem, extension)) = text.rsplit_once('.') {
        if AUDIO_EXTENSIONS
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
        {
            text = stem.to_owned();
        }
    }
    let mut text = collapse(&text.replace('_', " "));
    text = strip_track_number(&text).to_owned();
    if let Some((head, _)) = text.split_once('|') {
        text = head.to_owned();
    }
    collapse(&remove_junk_groups(&text))
}

/// "03 - ", "03. ", "03) " and "3 - ", but not "99 Problems" or "1-800".
fn strip_track_number(text: &str) -> &str {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return text;
    }
    let after = &text[digits..];
    let trimmed = after.trim_start();
    let had_space = trimmed.len() != after.len();
    let rest = if let Some(rest) = trimmed
        .strip_prefix(['-', '\u{2013}', '\u{2014}'])
        .filter(|rest| had_space || rest.starts_with(' '))
    {
        rest
    } else if let Some(rest) = trimmed
        .strip_prefix(['.', ')'])
        .filter(|rest| rest.starts_with(' '))
    {
        rest
    } else {
        return text;
    };
    let rest = rest.trim_start();
    if rest.is_empty() {
        text
    } else {
        rest
    }
}

const OPENERS: [char; 5] = ['(', '[', '{', '\u{3010}', '\u{ff08}'];

fn closer(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '\u{3010}' => '\u{3011}',
        _ => '\u{ff09}',
    }
}

/// Drops "(Official Video)", "[Lyrics]", "(Remastered 2011)" and the like,
/// and keeps every other bracket ("(Jawani Phir Nahi Ani 2)").
fn remove_junk_groups(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(OPENERS) {
        let open = rest[start..].chars().next().unwrap_or('(');
        let inner_start = start + open.len_utf8();
        match rest[inner_start..].find(closer(open)) {
            Some(length) => {
                let inner = &rest[inner_start..inner_start + length];
                let end = inner_start + length + closer(open).len_utf8();
                out.push_str(&rest[..start]);
                if is_junk(inner) {
                    out.push(' ');
                } else {
                    out.push_str(&rest[start..end]);
                }
                rest = &rest[end..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// Only upload words, plus a year when it follows "remastered".
fn is_junk(text: &str) -> bool {
    let normalized = normalize(text);
    let words: Vec<&str> = normalized.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return false;
    }
    let remaster = words.iter().any(|w| w.starts_with("remaster"));
    words.iter().all(|word| {
        JUNK_WORDS.contains(word)
            || (remaster && word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit()))
            || matches!(*word, "720p" | "1080p" | "1440p" | "2160p")
    })
}

/// "A - B - C" as parts, with trailing upload parts ("- Official Video")
/// removed. The dashes counted are " - ", with spaces, and the en and em dash.
fn split_parts(text: &str) -> Vec<String> {
    let text = text
        .replace(" \u{2013} ", " - ")
        .replace(" \u{2014} ", " - ");
    let mut parts: Vec<String> = text
        .split(" - ")
        .map(collapse)
        .filter(|part| !part.is_empty())
        .collect();
    while parts.len() > 1 && parts.last().is_some_and(|part| is_junk(part)) {
        parts.pop();
    }
    parts
}

/// Removes `feat. X`, `(ft. X)` and `[featuring X]`: the bracket alone when
/// bracketed, everything after it otherwise.
fn strip_feat(text: &str) -> String {
    const OPEN: [&str; 6] = ["(feat", "[feat", "(ft.", "[ft.", "(ft ", "[ft "];
    const PLAIN: [&str; 4] = [" feat.", " feat ", " ft.", " ft "];
    let lower = text.to_ascii_lowercase();
    let mut text = text.to_owned();
    let mut lower = lower;
    while let Some(start) = OPEN.iter().filter_map(|m| lower.find(m)).min() {
        let open = text[start..].chars().next().unwrap_or('(');
        let end = text[start..]
            .find(closer(open))
            .map_or(text.len(), |i| start + i + 1);
        text.replace_range(start..end, " ");
        lower.replace_range(start..end, " ");
    }
    let cut = PLAIN
        .iter()
        .chain([" featuring "].iter())
        .filter_map(|m| lower.find(m))
        .min();
    if let Some(cut) = cut {
        text.truncate(cut);
    }
    collapse(&text)
}

/// "Behka Re (Jawani Phir Nahi Ani 2)" to "Behka Re".
fn strip_trailing_group(text: &str) -> String {
    let trimmed = text.trim_end();
    let open = match trimmed.chars().last() {
        Some(')') => '(',
        Some(']') => '[',
        _ => return text.to_owned(),
    };
    match trimmed.rfind(open) {
        Some(start) if !trimmed[..start].trim().is_empty() => trimmed[..start].trim().to_owned(),
        _ => text.to_owned(),
    }
}

/// "Imagine Dragons, JID" and "A & B" and "A x B" to the first name.
fn first_artist(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let cut = [lower.find(','), lower.find('&'), lower.find(" x ")]
        .into_iter()
        .flatten()
        .min();
    match cut {
        Some(cut) if !text[..cut].trim().is_empty() => text[..cut].trim().to_owned(),
        _ => text.trim().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(title: &str, artist: &str) -> (Option<String>, String) {
        let cleaned = clean(title, artist);
        (cleaned.artist, cleaned.title)
    }

    fn some(artist: &str, title: &str) -> (Option<String>, String) {
        (Some(artist.to_owned()), title.to_owned())
    }

    #[test]
    fn artist_dash_title_with_a_placeholder_artist() {
        assert_eq!(
            pair("Djo - End Of Beginning (Lyrics)", "Unknown Artist"),
            some("Djo", "End Of Beginning")
        );
    }

    #[test]
    fn underscored_download_names_are_read() {
        assert_eq!(
            pair("The_Weeknd_-_Blinding_Lights_(Official_Video)", ""),
            some("The Weeknd", "Blinding Lights")
        );
    }

    #[test]
    fn track_numbers_and_extensions_are_removed() {
        assert_eq!(
            pair(
                "03 - Shiraz Uppal - Behka Re (Jawani Phir Nahi Ani 2).mp3",
                "<unknown>"
            ),
            some("Shiraz Uppal", "Behka Re (Jawani Phir Nahi Ani 2)")
        );
        assert_eq!(pair("07. Hello.FLAC", ""), (None, "Hello".to_owned()));
        assert_eq!(pair("12) Hello", "Adele"), some("Adele", "Hello"));
        assert_eq!(pair("99 Problems", "Jay-Z"), some("Jay-Z", "99 Problems"));
        assert_eq!(
            pair("1-800-273-8255", "Logic"),
            some("Logic", "1-800-273-8255")
        );
        assert_eq!(pair("7 Rings", "Ariana Grande").1, "7 Rings");
    }

    #[test]
    fn pipe_tails_and_lists_of_artists() {
        let c = clean("Imagine Dragons, JID - Enemy | Arcane | Lyrics", "");
        assert_eq!(c.artist.as_deref(), Some("Imagine Dragons, JID"));
        assert_eq!(c.title, "Enemy");
        assert_eq!(c.loose().artist.as_deref(), Some("Imagine Dragons"));
    }

    #[test]
    fn the_tag_artist_picks_which_side_of_the_dash_is_the_artist() {
        assert_eq!(
            pair("End Of Beginning - Djo", "Djo"),
            some("Djo", "End Of Beginning")
        );
        assert_eq!(
            pair("Djo - End Of Beginning", "Djo"),
            some("Djo", "End Of Beginning")
        );
        assert_eq!(
            pair("Imagine Dragons - Enemy", "Imagine Dragons, JID"),
            some("Imagine Dragons", "Enemy")
        );
        // The artist matches neither side: the dash belongs to the title.
        assert_eq!(
            pair("Layla - Acoustic Version", "Derek"),
            some("Derek", "Layla - Acoustic Version")
        );
        // A trailing upload part is not a side.
        assert_eq!(
            pair("Hello - Official Video", "Adele"),
            some("Adele", "Hello")
        );
    }

    #[test]
    fn without_an_artist_both_orders_are_offered_artist_first() {
        let all = candidates("Blinding Lights - The Weeknd", "Unknown Artist");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].artist.as_deref(), Some("Blinding Lights"));
        assert_eq!(all[1].artist.as_deref(), Some("The Weeknd"));
        assert_eq!(all[1].title, "Blinding Lights");
        assert_eq!(candidates("Blinding Lights", "").len(), 1);
    }

    #[test]
    fn en_and_em_dashes_split_too() {
        assert_eq!(
            pair("Djo \u{2013} End Of Beginning", ""),
            some("Djo", "End Of Beginning")
        );
        assert_eq!(
            pair("Djo \u{2014} End Of Beginning", ""),
            some("Djo", "End Of Beginning")
        );
        // A hyphen inside a word is not a separator.
        assert_eq!(pair("Jay-Z", "Jay-Z").1, "Jay-Z");
    }

    #[test]
    fn upload_junk_is_removed_from_every_bracket_style() {
        for junk in [
            "(Official Video)",
            "[Official Music Video]",
            "(Lyrics)",
            "[LYRICS]",
            "(Lyric Video)",
            "(Lyrical)",
            "(Official Audio)",
            "(Visualizer)",
            "[HD]",
            "(4K)",
            "[HQ]",
            "(MV)",
            "(Explicit)",
            "(Clean)",
            "(Remastered)",
            "(Remastered 2011)",
            "[Remaster 2009]",
            "(Full Song)",
            "(With Lyrics)",
            "(Letra)",
            "(Video Oficial)",
            "(Official Lyric Video)",
            "(official audio hd)",
            "\u{3010}Lyrics\u{3011}",
        ] {
            assert_eq!(
                pair(&format!("Hello {junk}"), "Adele"),
                some("Adele", "Hello"),
                "{junk}"
            );
        }
    }

    #[test]
    fn brackets_that_belong_to_the_title_stay() {
        for keep in [
            "(Live)",
            "(feat. JID)",
            "(Taylor's Version)",
            "(Acoustic)",
            "[2011]",
            "(Remix)",
            "(Part 2)",
        ] {
            let title = format!("Hello {keep}");
            assert_eq!(pair(&title, "Adele").1, title, "{keep}");
        }
        // An unbalanced bracket is left alone rather than eating the title.
        assert_eq!(pair("Hello (Official", "Adele").1, "Hello (Official");
    }

    #[test]
    fn trailing_upload_parts_after_a_dash_are_dropped() {
        assert_eq!(
            pair("Adele - Hello - Official Video", ""),
            some("Adele", "Hello")
        );
        assert_eq!(
            pair("Adele - Hello - Lyrics Video", ""),
            some("Adele", "Hello")
        );
    }

    #[test]
    fn placeholder_artists_are_missing() {
        for placeholder in [
            "",
            "  ",
            "Unknown",
            "unknown artist",
            "Unknown Artist",
            "<unknown>",
            "<Unknown>",
            "Various Artists",
            "VA",
            "va",
            "N/A",
            "n/a",
        ] {
            assert!(is_placeholder_artist(placeholder), "{placeholder:?}");
            assert_eq!(pair("Hello", placeholder), (None, "Hello".to_owned()));
        }
        assert!(!is_placeholder_artist("Vance Joy"));
        assert!(!is_placeholder_artist("Unknown Mortal Orchestra"));
    }

    #[test]
    fn variants_strip_features_trailing_groups_and_extra_artists() {
        let c = Cleaned {
            artist: Some("Imagine Dragons, JID feat. Someone".into()),
            title: "Enemy (feat. JID) (From Arcane)".into(),
        };
        let v = c.variants();
        assert_eq!(v[0], c);
        assert_eq!(v[1].title, "Enemy (From Arcane)");
        assert_eq!(v[1].artist.as_deref(), Some("Imagine Dragons, JID"));
        assert_eq!(v[2].title, "Enemy");
        let loose = c.loose();
        assert_eq!(loose.title, "Enemy");
        assert_eq!(loose.artist.as_deref(), Some("Imagine Dragons"));
    }

    #[test]
    fn variants_have_no_repeats() {
        let c = Cleaned {
            artist: Some("Djo".into()),
            title: "End Of Beginning".into(),
        };
        assert_eq!(c.variants(), vec![c.clone()]);
        assert_eq!(c.loose(), c);
    }

    #[test]
    fn feat_forms_are_all_removed() {
        assert_eq!(strip_feat("Song (ft. Bob)"), "Song");
        assert_eq!(strip_feat("Song [Feat. Bob] (Live)"), "Song (Live)");
        assert_eq!(strip_feat("Song feat. Bob"), "Song");
        assert_eq!(strip_feat("Song ft Bob"), "Song");
        assert_eq!(strip_feat("Song featuring Bob"), "Song");
        assert_eq!(strip_feat("Defeat"), "Defeat");
        assert_eq!(strip_feat("Left Alone"), "Left Alone");
    }

    #[test]
    fn first_artist_splits_on_commas_ampersands_and_x() {
        assert_eq!(first_artist("A, B"), "A");
        assert_eq!(first_artist("A & B"), "A");
        assert_eq!(first_artist("A x B"), "A");
        assert_eq!(first_artist("Xzibit"), "Xzibit");
        assert_eq!(first_artist("Alex Turner"), "Alex Turner");
    }

    #[test]
    fn typed_queries_split_at_the_first_dash() {
        assert_eq!(
            split_query("Djo - End Of Beginning"),
            Some(("Djo".into(), "End Of Beginning".into()))
        );
        assert_eq!(
            split_query("Djo \u{2013} End - Of"),
            Some(("Djo".into(), "End - Of".into()))
        );
        assert_eq!(split_query("End Of Beginning"), None);
        assert_eq!(split_query(" - x"), None);
    }

    #[test]
    fn normalisation_and_similarity() {
        assert_eq!(normalize("Don't Stop (Me Now)!"), "dont stop me now");
        assert_eq!(normalize("  A   B "), "a b");
        assert!(similar("Imagine Dragons, JID", "imagine dragons"));
        assert!(!similar("Djo", ""));
        assert!(!similar("Djo", "Adele"));
    }

    #[test]
    fn nothing_left_falls_back_to_the_original_text() {
        assert_eq!(pair("(Official Video)", "Adele").1, "(Official Video)");
        assert_eq!(pair("", "Adele").1, "");
    }
}
