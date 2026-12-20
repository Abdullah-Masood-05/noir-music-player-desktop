//! A hand-rolled LRC reader. LRC is loosely specified and written by many
//! tools, so this accepts what real files contain and ignores the rest instead
//! of rejecting a file for one odd line.

use std::time::Duration;

use super::Line;

/// The lines of an LRC document and whether any carried a timestamp. A
/// document with no timestamps at all comes back as plain text lines.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub lines: Vec<Line>,
    pub synced: bool,
}

/// Reads `[mm:ss]`, `[mm:ss.xx]`, `[mm:ss.xxx]` and `[mm:ss:xx]` stamps (any
/// number in front of one line), applies `[offset:]`, ignores the other
/// `[key:value]` header tags, drops enhanced-LRC `<mm:ss.xx>` word tags and
/// sorts the lines by time.
pub fn parse(text: &str) -> Parsed {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut offset_ms: i64 = 0;
    let mut stamped: Vec<(i64, String)> = Vec::new();

    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps: Vec<i64> = Vec::new();
        let mut header = false;
        while let Some(after) = rest.strip_prefix('[') {
            let Some(end) = after.find(']') else { break };
            let tag = &after[..end];
            if let Some(ms) = parse_timestamp(tag) {
                stamps.push(ms);
            } else if let Some((key, value)) = header_tag(tag) {
                header = true;
                if key.eq_ignore_ascii_case("offset") {
                    offset_ms = value.trim().trim_start_matches('+').parse().unwrap_or(0);
                }
            } else {
                break;
            }
            rest = after[end + 1..].trim_start();
        }
        if header && stamps.is_empty() {
            continue;
        }
        if stamps.is_empty() {
            continue;
        }
        let words = strip_word_tags(rest);
        stamped.extend(stamps.into_iter().map(|ms| (ms, words.clone())));
    }

    if stamped.is_empty() {
        // Without a single stamp this is plain text; keep every line as
        // written, since `[Verse: Djo]` is a lyric there, not a header.
        return Parsed {
            lines: plain_lines(text.lines()),
            synced: false,
        };
    }
    // A positive offset makes lyrics appear sooner, per the LRC convention.
    stamped.sort_by_key(|(ms, _)| *ms);
    let lines = stamped
        .into_iter()
        .map(|(ms, text)| Line {
            time: Some(Duration::from_millis((ms - offset_ms).max(0) as u64)),
            text,
        })
        .collect();
    Parsed {
        lines,
        synced: true,
    }
}

/// Plain text as lines: trailing spaces removed, runs of blank lines folded
/// into one and blank lines at either end dropped.
pub fn plain_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for line in lines {
        let text = line.trim_end();
        if text.is_empty() && out.last().is_none_or(|last| last.text.is_empty()) {
            continue;
        }
        out.push(Line {
            time: None,
            text: text.to_owned(),
        });
    }
    while out.last().is_some_and(|last| last.text.is_empty()) {
        out.pop();
    }
    out
}

/// `[ar:Artist]`: letters, a colon, anything. Never a time stamp.
fn header_tag(tag: &str) -> Option<(&str, &str)> {
    let (key, value) = tag.split_once(':')?;
    (key.len() >= 2 && key.bytes().all(|b| b.is_ascii_alphabetic())).then_some((key, value))
}

/// `mm:ss`, `mm:ss.xx`, `mm:ss.xxx` or `mm:ss:xx` in milliseconds.
fn parse_timestamp(tag: &str) -> Option<i64> {
    let (minutes, rest) = tag.split_once(':')?;
    let (seconds, fraction) = match rest.split_once(['.', ':']) {
        Some((seconds, fraction)) => (seconds, Some(fraction)),
        None => (rest, None),
    };
    let digits =
        |s: &str, max: usize| (1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(minutes, 3) || !digits(seconds, 2) {
        return None;
    }
    let fraction_ms = match fraction {
        None => 0,
        Some(f) if digits(f, 3) => {
            let value: i64 = f.parse().ok()?;
            match f.len() {
                1 => value * 100,
                2 => value * 10,
                _ => value,
            }
        }
        Some(_) => return None,
    };
    let minutes: i64 = minutes.parse().ok()?;
    let seconds: i64 = seconds.parse().ok()?;
    Some((minutes * 60 + seconds) * 1000 + fraction_ms)
}

/// Removes enhanced-LRC word stamps such as `<00:12.34>`; other angle
/// brackets are lyrics and stay.
fn strip_word_tags(text: &str) -> String {
    if !text.contains('<') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('>') {
            Some(end) if parse_timestamp(&after[..end]).is_some() => {
                rest = &after[end + 1..];
            }
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    // A stamp between two words leaves a double space; one inside a word joins it.
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(line: &Line) -> u128 {
        line.time.unwrap().as_millis()
    }

    #[test]
    fn every_stamp_style_is_read() {
        let parsed = parse("[00:01]a\n[01:02.5]b\n[01:03.25]c\n[02:03.456]d\n[03:04:50]e\n");
        assert!(parsed.synced);
        let times: Vec<u128> = parsed.lines.iter().map(ms).collect();
        assert_eq!(times, vec![1000, 62_500, 63_250, 123_456, 184_500]);
        let texts: Vec<&str> = parsed.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn several_stamps_share_one_line_and_lines_are_sorted() {
        let parsed = parse("[00:30.00][00:10.00]chorus\n[00:20.00]verse\n");
        let rows: Vec<(u128, &str)> = parsed
            .lines
            .iter()
            .map(|l| (ms(l), l.text.as_str()))
            .collect();
        assert_eq!(
            rows,
            vec![(10_000, "chorus"), (20_000, "verse"), (30_000, "chorus")]
        );
    }

    #[test]
    fn header_tags_are_ignored_and_offset_shifts_lines_sooner() {
        let parsed = parse("[ar:Djo]\n[ti:End Of Beginning]\n[offset:+500]\n[00:10.00]hello\n");
        assert_eq!(parsed.lines.len(), 1);
        assert_eq!(ms(&parsed.lines[0]), 9_500);
        let later = parse("[offset:-250]\n[00:10.00]hello");
        assert_eq!(ms(&later.lines[0]), 10_250);
        // Never before the start of the song.
        let clamped = parse("[offset:5000]\n[00:01.00]hello");
        assert_eq!(ms(&clamped.lines[0]), 0);
    }

    #[test]
    fn word_tags_are_removed() {
        let parsed = parse("[00:05.00]<00:05.00>Hel<00:05.40>lo <00:06.00>world\n");
        assert_eq!(parsed.lines[0].text, "Hello world");
        let angle = parse("[00:05.00]1 < 2 and 3 > 2");
        assert_eq!(angle.lines[0].text, "1 < 2 and 3 > 2");
    }

    #[test]
    fn empty_stamped_lines_are_kept_as_gaps() {
        let parsed = parse("[00:01.00]one\n[00:05.00]\n[00:09.00]two");
        assert_eq!(parsed.lines.len(), 3);
        assert_eq!(parsed.lines[1].text, "");
    }

    #[test]
    fn unstamped_lines_in_a_synced_file_are_dropped() {
        let parsed = parse("Lyrics by someone\n[00:01.00]one\n");
        assert_eq!(parsed.lines.len(), 1);
        assert!(parsed.synced);
    }

    #[test]
    fn plain_text_is_not_synced() {
        let parsed = parse("\n\nfirst\nsecond\n\n\n\nthird\n\n");
        assert!(!parsed.synced);
        let texts: Vec<&str> = parsed.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["first", "second", "", "third"]);
        assert!(parsed.lines.iter().all(|l| l.time.is_none()));
    }

    #[test]
    fn section_markers_and_odd_tags_are_text_not_stamps() {
        let parsed = parse("[00:01.00][Chorus] hey\n[Verse 1]\nplain");
        assert!(parsed.synced);
        assert_eq!(parsed.lines.len(), 1);
        assert_eq!(parsed.lines[0].text, "[Chorus] hey");
        assert!(!parse("[Verse 1]\nplain").synced);
        assert!(!parse("[1:2:3:4]x").synced);
        assert!(parse("intro\n [00:01.5] x").synced);
    }

    #[test]
    fn malformed_stamps_do_not_panic_or_parse() {
        for bad in [
            "[",
            "[]",
            "[::]",
            "[00:]x",
            "[:00]x",
            "[aa:bb]x",
            "[00:00.]x",
            "[00:00.1234]x",
            "[0000:00]x",
            "[00:001]x",
            "[00:00",
            "[9999999999999999999999:00]x",
            "\u{feff}",
        ] {
            let parsed = parse(bad);
            assert!(!parsed.synced, "{bad}");
        }
    }

    #[test]
    fn a_byte_order_mark_and_crlf_are_tolerated() {
        let parsed = parse("\u{feff}[00:01.00]one\r\n[00:02.00]two\r\n");
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[1].text, "two");
    }
}
