use std::borrow::Cow;
use std::cell::Cell;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use image::{ImageDecoder, ImageEncoder};
use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use rodio::cpal::{self, traits::HostTrait};
use rodio::mixer::Mixer;
use rodio::{Decoder, DeviceTrait, OutputStream, OutputStreamBuilder, Sink, Source};
use walkdir::WalkDir;

use crate::library_cache::LibraryCache;

#[derive(Clone, Debug)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
    /// The cover re-encoded down to `HERO_EDGE`, kept only so the now-playing
    /// hero can be built on demand. A track never holds the original blob: a
    /// 3000px embedded cover would cost megabytes per album for pixels no part
    /// of the UI ever draws.
    pub artwork: Option<Arc<[u8]>>,
    /// The cover every list, card and thumbnail draws, decoded once at scan
    /// time and bounded to `COVER_EDGE`. Handing the renderer a decoded image
    /// keeps the pixels ours: an encoded `Image` is decoded into a global cache
    /// that is never evicted, so every cover drawn would be retained at its
    /// full embedded size for the life of the process.
    pub artwork_image: Option<Arc<gpui_kit::RenderImage>>,
    pub year: Option<u32>,
    /// Last modified time of the file, used for the "Recently added" ordering.
    pub added: Option<std::time::SystemTime>,
    /// Lowercased `title\0artist\0album`, built once so search allocates nothing.
    pub search_key: String,
}

impl Track {
    pub fn build_search_key(title: &str, artist: &str, album: &str) -> String {
        let mut key = String::with_capacity(title.len() + artist.len() + album.len() + 2);
        key.push_str(&title.to_lowercase());
        key.push('\0');
        key.push_str(&artist.to_lowercase());
        key.push('\0');
        key.push_str(&album.to_lowercase());
        key
    }

    pub fn rebuild_search_key(&mut self) {
        self.search_key = Self::build_search_key(&self.title, &self.artist, &self.album);
    }
}

/// Longest edge of the cover cached for every track. The largest cover the UI
/// draws outside the now-playing hero is a 158px card, and the extra headroom
/// keeps that sharp on a display scaled past 100%. Costs 147KB of resident
/// memory per distinct cover, where a 1300px embedded cover costs 6.5MB decoded.
const COVER_EDGE: u32 = 192;
/// Longest edge of the bytes the 276px now-playing hero is built from. Kept
/// encoded rather than decoded because only one hero exists at a time.
const HERO_EDGE: u32 = 320;
/// Quality for the re-encoded hero. The source is already lossy and this is
/// only ever drawn at 276px.
const HERO_QUALITY: u8 = 86;

/// Decodes `bytes` once and returns the cover every list draws plus the bytes
/// the hero is built from. Artwork that will not decode yields `None`, which
/// leaves the track looking like it carries no cover at all.
fn build_cover(bytes: &Arc<[u8]>) -> Option<(Arc<gpui_kit::RenderImage>, Arc<[u8]>)> {
    let decoded = decode_artwork(bytes)?;
    let cover = render_image(fit_within(&decoded, COVER_EDGE));

    let scaled = fit_within(&decoded, HERO_EDGE);
    let shrunk = matches!(scaled, Cow::Owned(_));
    let hero = match encode_hero(&scaled) {
        // A cover that already fit can re-encode larger than it arrived, so keep
        // whichever of the two is less to hold. One that had to be scaled down
        // has no choice: the bytes it came in are the ones worth dropping.
        Some(encoded) if shrunk || encoded.len() < bytes.len() => encoded,
        _ => bytes.clone(),
    };
    Some((Arc::new(cover), hero))
}

/// Builds the now-playing hero from the bytes `build_cover` kept.
pub fn hero_image(bytes: &[u8]) -> Option<gpui_kit::RenderImage> {
    decode_artwork(bytes).map(|decoded| render_image(Cow::Owned(decoded)))
}

/// Longest edge of a Discover row's thumbnail: twice the 48 px it is drawn at.
const DISCOVER_THUMB_EDGE: u32 = 96;

/// Decodes downloaded Discover cover art into a thumbnail ready to draw.
pub fn discover_thumb(bytes: &[u8]) -> Option<Arc<gpui_kit::RenderImage>> {
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    // A few hundred KiB of JPEG can still claim enormous dimensions.
    if width.max(height) > 4096 {
        return None;
    }
    let decoded = decode_artwork(bytes)?;
    Some(Arc::new(render_image(fit_within(
        &decoded,
        DISCOVER_THUMB_EDGE,
    ))))
}

/// Longest edge of the app logo in the sidebar: twice the 30 px it is drawn at.
const APP_LOGO_EDGE: u32 = 64;

thread_local! {
    static APP_LOGO: Option<Arc<gpui_kit::RenderImage>> =
        decode_artwork(include_bytes!("../Noir_Player_Logo.png")).map(|decoded| {
            let mut logo = fit_within(&decoded, APP_LOGO_EDGE).into_owned();
            lift_off_tile(&mut logo);
            Arc::new(render_image(Cow::Owned(logo)))
        });
}

/// Makes the logo's dark tile transparent so only the red mark is drawn: grey
/// and black pixels have no red bias, so their opacity goes to zero.
fn lift_off_tile(logo: &mut image::RgbaImage) {
    for pixel in logo.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let redness = f32::from(r.saturating_sub(g.max(b))) / 150.0;
        pixel.0[3] = (redness.clamp(0.0, 1.0) * f32::from(a)).round() as u8;
    }
}

/// The app's logo, decoded once per thread and kept for the life of the app.
pub fn app_logo() -> Option<Arc<gpui_kit::RenderImage>> {
    APP_LOGO.with(Clone::clone)
}

fn decode_artwork(bytes: &[u8]) -> Option<image::RgbaImage> {
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    // Cover art lifted from a photo carries an orientation tag; without this it
    // is drawn on its side.
    let orientation = decoder.orientation().ok()?;
    let mut decoded = image::DynamicImage::from_decoder(decoder).ok()?;
    decoded.apply_orientation(orientation);
    Some(decoded.into_rgba8())
}

/// Scales `source` down so its longest edge is at most `max_edge`, borrowing
/// when it is already small enough.
fn fit_within(source: &image::RgbaImage, max_edge: u32) -> Cow<'_, image::RgbaImage> {
    let (width, height) = source.dimensions();
    let longest = width.max(height);
    if longest <= max_edge || longest == 0 {
        return Cow::Borrowed(source);
    }
    let scale = f64::from(max_edge) / f64::from(longest);
    let scaled = |edge: u32| ((f64::from(edge) * scale).round() as u32).max(1);
    Cow::Owned(image::imageops::resize(
        source,
        scaled(width),
        scaled(height),
        image::imageops::FilterType::Triangle,
    ))
}

fn render_image(rgba: Cow<'_, image::RgbaImage>) -> gpui_kit::RenderImage {
    let mut buffer = rgba.into_owned();
    // The renderer reads BGRA.
    for pixel in buffer.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    gpui_kit::RenderImage::new(vec![image::Frame::new(buffer)])
}

fn encode_hero(rgba: &image::RgbaImage) -> Option<Arc<[u8]>> {
    let mut out = Vec::new();
    // JPEG has no alpha, so cover art that uses it stays PNG rather than being
    // flattened onto black.
    if rgba.pixels().any(|pixel| pixel.0[3] != u8::MAX) {
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                image::ExtendedColorType::Rgba8,
            )
            .ok()?;
        return Some(Arc::from(out));
    }
    let rgb = image::DynamicImage::ImageRgba8(rgba.clone()).into_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, HERO_QUALITY)
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .ok()?;
    Some(Arc::from(out))
}

/// One worker per core, never more than there is work for.
fn worker_count(items: usize) -> usize {
    if items < 2 {
        return items;
    }
    std::thread::available_parallelism()
        .map_or(1, |count| count.get())
        .min(items)
}

/// Runs `work` over every item across all cores and returns the results in
/// input order. Scanning is the one place the app does sustained CPU work —
/// tag parsing and cover decoding are per-file and independent — and it used to
/// run on a single thread.
fn map_parallel<T, R, F>(items: &[T], work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    let workers = worker_count(items.len());
    if workers <= 1 {
        return items.iter().map(work).collect();
    }

    let cursor = AtomicUsize::new(0);
    let parts: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let (cursor, work) = (&cursor, &work);
                scope.spawn(move || {
                    let mut done = Vec::new();
                    loop {
                        // A shared cursor rather than fixed chunks: files vary
                        // enormously in size, so chunking would leave one worker
                        // grinding while the rest sat idle.
                        let index = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(index) else { break };
                        done.push((index, work(item)));
                    }
                    done
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("scan worker panicked"))
            .collect()
    });

    let mut slots: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    for (index, value) in parts.into_iter().flatten() {
        slots[index] = Some(value);
    }
    slots
        .into_iter()
        .map(|slot| slot.expect("every index is claimed by exactly one worker"))
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct ScanResult {
    pub tracks: Vec<Track>,
    pub errors: Vec<String>,
}

pub fn default_music_folder() -> Option<PathBuf> {
    dirs::audio_dir()
}

fn discover_cache_folder() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("noir-player").join("discover"))
}

/// Whether `path` is a Discover preview: a play-cache file, which can be
/// played but is never a song of the library.
pub fn is_discover_preview(path: &Path) -> bool {
    static FOLDER: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOLDER
        .get_or_init(discover_cache_folder)
        .as_deref()
        .is_some_and(|folder| path.starts_with(folder))
}

/// How old a leftover preview has to be before it is treated as abandoned.
/// Previews are deleted as the app exits, so anything this old belongs to a
/// session that was killed or crashed.
const DISCOVER_CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// Deletes Discover previews left behind by a session that did not exit
/// cleanly. Nothing else ever reclaims them, so the cache folder otherwise
/// keeps a few megabytes for every preview played in such a session, forever.
pub fn sweep_discover_cache() -> usize {
    discover_cache_folder().map_or(0, |folder| sweep_abandoned(&folder, DISCOVER_CACHE_TTL))
}

/// Removes files in `folder` last modified at least `ttl` ago. Deliberately
/// age-based rather than exhaustive: a second copy of the app running at the
/// same time has previews of its own in here that are still in use.
fn sweep_abandoned(folder: &Path, ttl: Duration) -> usize {
    let Ok(entries) = fs::read_dir(folder) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let abandoned = metadata.is_file()
            && metadata
                .modified()
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age >= ttl);
        if abandoned && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub struct PreparedAudio {
    pub track: Track,
    remove_on_drop: bool,
}

impl PreparedAudio {
    pub fn keep(&mut self) {
        self.remove_on_drop = false;
    }
}

impl Drop for PreparedAudio {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = fs::remove_file(&self.track.path);
        }
    }
}

struct TemporaryAudio(PathBuf);

impl Drop for TemporaryAudio {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// One job's yt-dlp working folder, removed with everything in it.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        // A just-killed process can hold its files open for a moment on
        // Windows. Jobs are dropped on a background thread, so waiting is fine.
        for _ in 0..20 {
            match fs::remove_dir_all(&self.0) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                _ => break,
            }
        }
    }
}

fn audio_filename(title: &str, artist: &str) -> String {
    let clean = |value: &str| {
        let value: String = value
            .chars()
            .map(|c| {
                if c.is_control() || "\\/:*?\"<>|".contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut bytes = 0;
        let value: String = value
            .trim_matches(['.', ' '])
            .chars()
            .take(60)
            .take_while(|c| {
                bytes += c.len_utf8();
                bytes <= 90
            })
            .collect();
        let value = value.trim_end_matches(['.', ' ']);
        let stem = value.split('.').next().unwrap_or("").to_ascii_uppercase();
        if value.is_empty() {
            "track".to_owned()
        } else if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$")
            || ["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix).is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            })
        {
            format!("_{value}")
        } else {
            value.to_owned()
        }
    };
    format!("{} - {}", clean(artist), clean(title))
}

fn publish_audio(temp: &Path, folder: &Path, stem: &str, extension: &str) -> Result<PathBuf> {
    for number in 0..10_000 {
        let name = if number == 0 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({number}).{extension}")
        };
        let destination = folder.join(name);
        match fs::hard_link(temp, &destination) {
            Ok(()) => return Ok(destination),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => bail!("Could not publish audio atomically. The destination must support hard links and allow writing."),
        }
    }
    bail!("Too many files share this audio filename.")
}

fn validate_prepared_audio(path: &Path, cancel: &std::sync::atomic::AtomicBool) -> Result<()> {
    let decoder = decode_file(path)
        .map_err(|_| anyhow!("Downloaded data could not be decoded as playable audio."))?;
    let rate = u64::from(decoder.sample_rate());
    let channels = u64::from(decoder.channels());
    if rate == 0 || rate > 384_000 || channels == 0 || channels > 8 {
        bail!("Downloaded audio has unsupported sample parameters.");
    }
    let started = std::time::Instant::now();
    let maximum = rate * channels * 60 * 60 * 3;
    let mut samples = 0_u64;
    for sample in decoder {
        samples += 1;
        if !sample.is_finite() || samples > maximum {
            bail!("Downloaded audio is invalid or exceeds the three-hour limit.");
        }
        if samples.is_multiple_of(65_536) {
            crate::api::check_cancel(cancel)?;
            if started.elapsed() > Duration::from_secs(60) {
                bail!("Audio validation timed out.");
            }
        }
    }
    crate::api::check_cancel(cancel)?;
    if samples == 0 {
        bail!("Downloaded audio contains no playable samples.");
    }
    Ok(())
}

pub fn prepare_discover_audio(
    source: &crate::api::Track,
    format: crate::ytdlp::AudioFormat,
    download: bool,
    cached: Option<&Path>,
    download_folder: Option<&Path>,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &impl Fn(&str),
) -> Result<PreparedAudio> {
    use lofty::file::FileType;
    use std::sync::atomic::{AtomicU64, Ordering};

    crate::api::check_cancel(cancel)?;
    let folder = if download {
        download_folder
            .map(Path::to_path_buf)
            .or_else(default_music_folder)
            .ok_or_else(|| anyhow!("Could not locate the download music folder."))?
    } else {
        discover_cache_folder()
            .ok_or_else(|| anyhow!("Could not locate the audio cache folder."))?
    };
    fs::create_dir_all(&folder)
        .map_err(|_| anyhow!("Could not create the audio folder. Check permissions."))?;
    for ancestor in folder.ancestors() {
        let metadata = fs::symlink_metadata(ancestor)
            .map_err(|_| anyhow!("Could not inspect the audio folder."))?;
        if is_link(&metadata) || !metadata.is_dir() {
            bail!("Audio destination must not contain links or non-directory components.");
        }
    }
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = folder.join(format!(
        ".noir-{}-{stamp}-{}.part",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| {
            anyhow!("Could not create a temporary audio file. Check free space and permissions.")
        })?;
    let temp = TemporaryAudio(path);
    let mut file = file;
    if let Some(cached) = cached {
        progress("Copying prepared audio...");
        use std::io::{Read, Write};
        let mut input = File::open(cached)
            .map_err(|_| anyhow!("Prepared audio is unavailable. Retry Play first."))?;
        let metadata = input
            .metadata()
            .map_err(|_| anyhow!("Could not inspect prepared audio."))?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 100 * 1024 * 1024 {
            bail!("Prepared audio is empty or exceeds the 100 MiB limit.");
        }
        let mut received = 0_u64;
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            crate::api::check_cancel(cancel)?;
            let count = input
                .read(&mut buffer)
                .map_err(|_| anyhow!("Could not read prepared audio."))?;
            if count == 0 {
                break;
            }
            received += count as u64;
            if received > 100 * 1024 * 1024 {
                bail!("Prepared audio exceeds the 100 MiB limit.");
            }
            file.write_all(&buffer[..count])
                .map_err(|_| anyhow!("Could not copy prepared audio."))?;
        }
        if received != metadata.len() {
            bail!("Prepared audio changed while copying.");
        }
        file.sync_all()
            .map_err(|_| anyhow!("Could not flush the temporary audio file."))?;
        drop(file);
    } else {
        drop(file);
        fetch_with_ytdlp(source, format, &folder, &temp.0, cancel, progress)?;
    }
    crate::api::check_cancel(cancel)?;
    progress("Validating audio and saving metadata...");
    validate_prepared_audio(&temp.0, cancel)?;
    let probe = Probe::open(&temp.0)
        .and_then(|probe| Ok(probe.guess_file_type()?))
        .map_err(|_| anyhow!("Could not identify the downloaded audio format."))?;
    let kind = probe
        .file_type()
        .ok_or_else(|| anyhow!("Unknown downloaded audio format."))?;
    let extension = match kind {
        FileType::Mpeg => "mp3",
        FileType::Flac => "flac",
        FileType::Wav => "wav",
        FileType::Vorbis => "ogg",
        FileType::Mp4 => "m4a",
        FileType::Aac => "aac",
        FileType::Aiff => "aiff",
        _ => bail!("Downloaded audio uses an unsupported format."),
    };
    // Copied audio already carries the cover this job embedded when it was played.
    let cover = match cached.and_then(|_| embedded_cover(&temp.0)) {
        Some(cover) => Some(cover),
        None => {
            progress("Fetching cover art...");
            crate::api::fetch_cover_art(source)
        }
    };
    crate::api::check_cancel(cancel)?;
    progress("Saving metadata...");
    let tagged = cover
        .as_deref()
        .and_then(cover_picture)
        .is_some_and(|picture| {
            write_discover_tags(&temp.0, kind, &source.name, &source.artist, Some(picture)).is_ok()
        });
    // Art is a nicety: a song whose cover would not embed is saved without one.
    if !tagged {
        write_discover_tags(&temp.0, kind, &source.name, &source.artist, None).map_err(|_| {
            anyhow!("Could not preserve title and artist in downloaded audio metadata.")
        })?;
    }
    let duration = decoded_duration(&temp.0)
        .map_err(|_| anyhow!("Audio validation failed after writing metadata."))?;
    let mut track =
        read_track(&temp.0).map_err(|_| anyhow!("Could not read prepared audio metadata."))?;
    track.title = source.name.clone();
    track.artist = source.artist.clone();
    track.duration = duration;
    track.rebuild_search_key();
    fs::OpenOptions::new()
        .write(true)
        .open(&temp.0)
        .and_then(|file| file.sync_all())
        .map_err(|_| anyhow!("Could not flush prepared audio."))?;
    crate::api::check_cancel(cancel)?;
    track.path = publish_audio(
        &temp.0,
        &folder,
        &audio_filename(&source.name, &source.artist),
        extension,
    )?;
    let prepared = PreparedAudio {
        track,
        remove_on_drop: true,
    };
    crate::api::check_cancel(cancel)?;
    Ok(prepared)
}

/// Finds the song on YouTube and downloads its audio with yt-dlp, leaving it
/// at `target`. yt-dlp works in a scratch folder beside `target`, which is
/// removed afterwards however it ends.
fn fetch_with_ytdlp(
    source: &crate::api::Track,
    format: crate::ytdlp::AudioFormat,
    folder: &Path,
    target: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &impl Fn(&str),
) -> Result<()> {
    let scratch = Scratch(folder.join(format!(
        ".noir-dl-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )));
    fs::create_dir(&scratch.0).map_err(|_| {
        anyhow!("Could not create a temporary folder. Check free space and permissions.")
    })?;
    // A row from YouTube names its video; if that one fails, look the song up.
    let named = match source.youtube_id().and_then(crate::ytdlp::Match::known) {
        Some(found) => match crate::ytdlp::download(&found, &scratch.0, format, progress, cancel) {
            Ok(path) => Some(path),
            Err(error) if crate::ytdlp::is_refusal(&error) => return Err(error),
            Err(_) => None,
        },
        None => None,
    };
    let downloaded = match named {
        Some(path) => path,
        None => {
            crate::api::check_cancel(cancel)?;
            let found = crate::ytdlp::find(&source.name, &source.artist, progress, cancel)?;
            crate::ytdlp::download(&found, &scratch.0, format, progress, cancel)?
        }
    };
    crate::api::check_cancel(cancel)?;
    let metadata = fs::metadata(&downloaded)
        .map_err(|_| anyhow!("The downloaded audio could not be read."))?;
    if metadata.len() == 0 || metadata.len() > 100 * 1024 * 1024 {
        bail!("Downloaded audio is empty or exceeds the 100 MiB limit.");
    }
    fs::rename(&downloaded, target).map_err(|_| {
        anyhow!("Could not save the downloaded audio. Check free space and permissions.")
    })?;
    Ok(())
}

/// Writes the title, artist and (when given) front cover into a downloaded
/// song, replacing the tag of the format's usual kind.
fn write_discover_tags(
    path: &Path,
    kind: lofty::file::FileType,
    title: &str,
    artist: &str,
    cover: Option<lofty::picture::Picture>,
) -> Result<()> {
    use lofty::config::WriteOptions;
    use lofty::file::FileType;
    use lofty::tag::{Tag, TagExt, TagType};

    let mut tag = Tag::new(kind.primary_tag_type());
    tag.set_title(title.to_owned());
    tag.set_artist(artist.to_owned());
    let mut pictured = None;
    if let Some(cover) = cover {
        // RIFF INFO, WAV's usual tag, has no pictures; WAV also carries ID3v2,
        // which every player that shows WAV art reads.
        if kind == FileType::Wav {
            let mut id3 = Tag::new(TagType::Id3v2);
            id3.set_title(title.to_owned());
            id3.set_artist(artist.to_owned());
            id3.push_picture(cover);
            pictured = Some(id3);
        } else {
            tag.push_picture(cover);
        }
    }
    tag.save_to_path(path, WriteOptions::default())?;
    if let Some(id3) = pictured {
        id3.save_to_path(path, WriteOptions::default())?;
    }
    Ok(())
}

/// The cover to embed, if `bytes` is a JPEG or PNG of sane dimensions.
fn cover_picture(bytes: &[u8]) -> Option<lofty::picture::Picture> {
    use lofty::picture::{MimeType, Picture};

    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if width == 0 || height == 0 || width.max(height) > 4096 {
        return None;
    }
    let mut picture = Picture::from_reader(&mut &bytes[..]).ok()?;
    if !matches!(picture.mime_type(), Some(MimeType::Jpeg | MimeType::Png)) {
        return None;
    }
    picture.set_pic_type(PictureType::CoverFront);
    Some(picture)
}

/// The front cover already embedded in `path`, if any.
fn embedded_cover(path: &Path) -> Option<Vec<u8>> {
    let tagged = Probe::open(path)
        .ok()?
        .options(ParseOptions::new().parsing_mode(ParsingMode::Relaxed))
        .read()
        .ok()?;
    let mut pictures = tagged.tags().iter().flat_map(|tag| tag.pictures());
    // M4A stores no picture type, so its cover reads back as "other".
    let mut first = None;
    pictures
        .find(|picture| {
            first.get_or_insert(*picture);
            picture.pic_type() == PictureType::CoverFront
        })
        .or(first)
        .map(|picture| picture.data().to_vec())
}

fn scan_folder_inner(
    folder: &Path,
    sort: bool,
    cache: Option<&LibraryCache>,
    mut fresh: Option<&mut LibraryCache>,
) -> ScanResult {
    let mut result = ScanResult::default();
    match fs::symlink_metadata(folder) {
        Ok(metadata) if is_link(&metadata) || !metadata.is_dir() => {
            result.errors.push(format!(
                "{}: expected a directory that is not a link",
                folder.display()
            ));
            return result;
        }
        Err(error) => {
            result.errors.push(format!("{}: {error}", folder.display()));
            return result;
        }
        Ok(_) => {}
    }

    let entries = WalkDir::new(folder)
        .follow_links(false)
        .follow_root_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            !entry.path_is_symlink()
                && entry
                    .metadata()
                    .map(|metadata| !is_link(&metadata))
                    .unwrap_or(true)
        });

    // Walking is inherently serial; collect the whole list first so the reads
    // can be spread across every core.
    let mut found: Vec<(PathBuf, Option<std::time::SystemTime>, u64)> = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                result.errors.push(error.to_string());
                continue;
            }
        };
        if !entry.file_type().is_file() || !supported_extension(entry.path()) {
            continue;
        }
        // WalkDir already statted this entry; reuse it instead of a second stat.
        let metadata = entry.metadata().ok();
        let added = metadata
            .as_ref()
            .and_then(|metadata| metadata.modified().ok());
        let size = metadata.map_or(0, |metadata| metadata.len());
        found.push((entry.into_path(), added, size));
    }

    result.tracks.reserve(found.len());
    let reads = map_parallel(&found, |(path, added, size)| {
        if let (Some(cache), Some(added)) = (cache, added) {
            if let Some(track) = cache.lookup(path, *size, *added) {
                return Ok(track);
            }
        }
        // Standalone scans have no later pass to attach covers.
        read_track_with_added(path, *added, sort)
    });
    for (read, (_, _, size)) in reads.into_iter().zip(&found) {
        match read {
            Ok(track) => {
                if let Some(fresh) = fresh.as_deref_mut() {
                    fresh.insert(&track, *size);
                }
                result.tracks.push(track);
            }
            Err(error) => result.errors.push(format!("{error:#}")),
        }
    }

    if sort {
        // The standalone entry point has no later pass to attach covers.
        attach_covers(&mut result.tracks);
        sort_tracks(&mut result.tracks);
    }
    result.errors.sort();
    result
}

/// Sorted single-folder scan. Kept as the stable single-folder entry point
/// (and used by tests); multi-folder scans go through `scan_folders` so the
/// final sort happens once.
#[allow(dead_code)]
pub fn scan_folder(folder: &Path) -> ScanResult {
    scan_folder_inner(folder, true, None, None)
}
fn sort_tracks(tracks: &mut [Track]) {
    tracks.sort_by_cached_key(|track| {
        (
            track.title.to_lowercase(),
            track.artist.to_lowercase(),
            track.album.to_lowercase(),
            track.path.clone(),
        )
    });
}

/// Scans every folder without touching artwork; covers are loaded afterwards by
/// `CoverLoader`. Files unchanged since `cache` was written are not re-read.
/// Returns the cache describing what was found.
/// The tracks a cache remembers under `folders`, sorted like a scan: what is
/// shown while the scan itself is still running.
pub fn cached_library(cache: &LibraryCache, folders: &[PathBuf]) -> Vec<Track> {
    let mut tracks = cache.tracks_under(folders);
    sort_tracks(&mut tracks);
    tracks
}

pub fn scan_folders(folders: &[PathBuf], cache: &LibraryCache) -> (ScanResult, LibraryCache) {
    let mut fresh = LibraryCache::default();
    let mut result = ScanResult::default();
    let mut total = 0usize;
    let mut subs: Vec<ScanResult> = Vec::with_capacity(folders.len());
    for folder in folders {
        // Skip the per-folder sort; one final sort covers the merge.
        let sub = scan_folder_inner(folder, false, Some(cache), Some(&mut fresh));
        total += sub.tracks.len();
        subs.push(sub);
    }
    result.tracks.reserve(total);
    for sub in subs {
        result.errors.extend(sub.errors);
        result.tracks.extend(sub.tracks);
    }
    // Dedupe without cloning a PathBuf per track: adjacent after a path sort.
    result.tracks.sort_by(|a, b| a.path.cmp(&b.path));
    result.tracks.dedup_by(|a, b| a.path == b.path);
    sort_tracks(&mut result.tracks);
    result.errors.sort();
    result.errors.dedup();
    (result, fresh)
}

/// Groups tracks by the exact bytes of their cover. Tracks from one album carry
/// byte-identical covers, so this is what keeps an album from decoding, scaling
/// and holding the same JPEG once per track.
fn artwork_groups(tracks: &[Track]) -> Vec<(Arc<[u8]>, Vec<usize>)> {
    use std::collections::hash_map::DefaultHasher;
    use std::collections::HashMap;
    use std::hash::{Hash, Hasher};

    let mut buckets: HashMap<u64, Vec<usize>> = HashMap::new();
    for (index, track) in tracks.iter().enumerate() {
        let Some(bytes) = &track.artwork else {
            continue;
        };
        let mut hasher = DefaultHasher::new();
        bytes.len().hash(&mut hasher);
        hasher.write(bytes);
        buckets.entry(hasher.finish()).or_default().push(index);
    }

    let mut groups: Vec<(Arc<[u8]>, Vec<usize>)> = Vec::new();
    for indices in buckets.into_values() {
        // Confirm byte equality inside a bucket before sharing one cover.
        let first = groups.len();
        for index in indices {
            let Some(bytes) = &tracks[index].artwork else {
                continue;
            };
            match groups[first..]
                .iter_mut()
                .find(|(known, _)| Arc::ptr_eq(known, bytes) || known.as_ref() == bytes.as_ref())
            {
                Some((_, members)) => members.push(index),
                None => groups.push((bytes.clone(), vec![index])),
            }
        }
    }
    groups
}

/// Builds one cover per distinct artwork, across all cores, and shares each
/// result with every track that carries it.
fn attach_covers(tracks: &mut [Track]) {
    let groups = artwork_groups(tracks);
    if groups.is_empty() {
        return;
    }
    let built = map_parallel(&groups, |(bytes, _)| build_cover(bytes));
    for ((_, members), cover) in groups.iter().zip(built) {
        for &index in members {
            match &cover {
                Some((image, hero)) => {
                    tracks[index].artwork = Some(hero.clone());
                    tracks[index].artwork_image = Some(image.clone());
                }
                // Undecodable artwork is dropped rather than carried around as
                // bytes nothing can draw.
                None => tracks[index].artwork = None,
            }
        }
    }
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

const SUPPORTED_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "ogg", "oga", "m4a", "mp4", "aac", "aif", "aiff",
];

fn supported_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            SUPPORTED_EXTENSIONS
                .iter()
                .any(|supported| extension.eq_ignore_ascii_case(supported))
        })
}

/// Single-track read, used for freshly downloaded audio. The bulk scan defers
/// cover building to `attach_covers` so albums decode once.
fn read_track(path: &Path) -> Result<Track> {
    let mut track = read_track_with_added(path, None, true)?;
    attach_covers(std::slice::from_mut(&mut track));
    Ok(track)
}

fn read_track_with_added(
    path: &Path,
    added_hint: Option<std::time::SystemTime>,
    covers: bool,
) -> Result<Track> {
    let tagged = Probe::open(path)
        .map_err(|error| anyhow!("{}: {error}", path.display()))
        .and_then(|probe| {
            probe
                .guess_file_type()
                .map_err(|error| anyhow!("{}: {error}", path.display()))
        })
        .and_then(|probe| {
            probe
                .options(
                    ParseOptions::new()
                        .parsing_mode(ParsingMode::Relaxed)
                        .read_cover_art(covers),
                )
                .read()
                .map_err(|error| anyhow!("{}: {error}", path.display()))
        });
    let tagged = match tagged {
        Ok(tagged) => tagged,
        Err(metadata_error) => {
            let duration = decoded_duration(path).with_context(|| {
                format!(
                    "{}: failed to read audio metadata ({metadata_error}) and validate audio",
                    path.display()
                )
            })?;
            let title = filename_title(path);
            let artist = "Unknown Artist".to_owned();
            let album = "Unknown Album".to_owned();
            let search_key = Track::build_search_key(&title, &artist, &album);
            return Ok(Track {
                path: path.to_path_buf(),
                title,
                artist,
                album,
                duration,
                artwork: None,
                artwork_image: None,
                year: None,
                added: added_hint.or_else(|| file_added(path)),
                search_key,
            });
        }
    };
    let duration = if tagged.properties().duration().is_zero()
        || tagged.properties().sample_rate().unwrap_or(0) == 0
        || tagged.properties().channels().unwrap_or(0) == 0
    {
        decoded_duration(path)?
    } else {
        tagged.properties().duration()
    };
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let title = tag
        .and_then(|tag| tag.title())
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.into_owned())
        .unwrap_or_else(|| filename_title(path));
    let artist = tag
        .and_then(|tag| tag.artist())
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.into_owned())
        .unwrap_or_else(|| "Unknown Artist".to_owned());
    let album = tag
        .and_then(|tag| tag.album())
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.into_owned())
        .unwrap_or_else(|| "Unknown Album".to_owned());
    let artwork = if covers { cover_bytes(&tagged) } else { None };
    let year = tag.and_then(|tag| tag.year()).filter(|year| *year > 0);

    let search_key = Track::build_search_key(&title, &artist, &album);
    Ok(Track {
        path: path.to_path_buf(),
        title,
        artist,
        album,
        duration,
        artwork,
        artwork_image: None,
        year,
        added: added_hint.or_else(|| file_added(path)),
        search_key,
    })
}

/// The cover embedded in a tagged file: the front cover if there is one, else
/// the first picture. A WAV's usual tag (RIFF INFO) cannot hold pictures, so its
/// cover lives in the ID3v2 tag beside it.
fn cover_bytes(tagged: &lofty::file::TaggedFile) -> Option<Arc<[u8]>> {
    let cover_of = |tag: &lofty::tag::Tag| {
        tag.pictures()
            .iter()
            .find(|picture| picture.pic_type() == PictureType::CoverFront)
            .or_else(|| tag.pictures().first())
            .map(|picture| Arc::from(picture.data()))
    };
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    tag.and_then(cover_of)
        .or_else(|| tagged.tags().iter().find_map(cover_of))
}

fn read_cover_bytes(path: &Path) -> Option<Arc<[u8]>> {
    let tagged = Probe::open(path)
        .ok()?
        .guess_file_type()
        .ok()?
        .options(
            ParseOptions::new()
                .parsing_mode(ParsingMode::Relaxed)
                .read_properties(false),
        )
        .read()
        .ok()?;
    cover_bytes(&tagged)
}

/// A cover ready to draw: the list image and the bytes the hero is built from.
pub type BuiltCover = (Arc<gpui_kit::RenderImage>, Arc<[u8]>);

/// Reads and builds covers for a library in batches. Identical artwork, which
/// is what an album's tracks carry, is decoded once for the whole library, and
/// only a digest of it is kept between batches.
#[derive(Default)]
pub struct CoverLoader {
    built: std::collections::HashMap<[u8; 32], Option<BuiltCover>>,
}

impl CoverLoader {
    /// One entry per path: its cover, or `None` when it has none that decodes.
    pub fn load(&mut self, paths: &[PathBuf]) -> Vec<Option<BuiltCover>> {
        use sha2::{Digest, Sha256};
        let raw = map_parallel(paths, |path| {
            read_cover_bytes(path).map(|bytes| {
                let digest: [u8; 32] = Sha256::digest(&bytes).into();
                (digest, bytes)
            })
        });
        let mut fresh: Vec<([u8; 32], Arc<[u8]>)> = Vec::new();
        for (digest, bytes) in raw.iter().flatten() {
            if !self.built.contains_key(digest) && !fresh.iter().any(|(known, _)| known == digest) {
                fresh.push((*digest, bytes.clone()));
            }
        }
        let made = map_parallel(&fresh, |(_, bytes)| build_cover(bytes));
        for ((digest, _), cover) in fresh.into_iter().zip(made) {
            self.built.insert(digest, cover);
        }
        raw.into_iter()
            .map(|entry| entry.and_then(|(digest, _)| self.built.get(&digest)?.clone()))
            .collect()
    }
}

/// Modified time of a library file, used to order "Recently added".
fn file_added(path: &Path) -> Option<std::time::SystemTime> {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
}

/// Reads lyrics embedded in a file's tags. Returns `None` when the file has no
/// lyrics tag, or cannot be read.
pub fn read_lyrics(path: &Path) -> Option<String> {
    let tagged = Probe::open(path)
        .ok()?
        .options(ParseOptions::new().parsing_mode(ParsingMode::Relaxed))
        .read()
        .ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    tag.get_string(&ItemKey::Lyrics)
        .map(str::trim)
        .filter(|lyrics| !lyrics.is_empty())
        .map(ToOwned::to_owned)
}

fn filename_title(path: &Path) -> String {
    path.file_stem()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn decoded_duration(path: &Path) -> Result<Duration> {
    let mut decoder = decode_file(path)?;
    let sample_rate = decoder.sample_rate();
    let channels = decoder.channels();
    if sample_rate == 0 || channels == 0 || decoder.next().is_none() {
        bail!("{}: no playable audio samples", path.display());
    }
    if let Some(duration) = decoder
        .total_duration()
        .filter(|duration| !duration.is_zero())
    {
        return Ok(duration);
    }
    let samples = decoder.fold(1_u64, |count, _| count + 1);
    Ok(Duration::from_secs_f64(
        samples as f64 / f64::from(sample_rate) / f64::from(channels),
    ))
}

pub const EQ_FREQUENCIES: [f32; 5] = [60.0, 230.0, 910.0, 3600.0, 14000.0];

pub const EQ_PRESETS: &[(&str, [f32; 5])] = &[
    ("Flat", [0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Bass Boost", [6.0, 4.0, 1.0, 0.0, 0.0]),
    ("Treble Boost", [0.0, 0.0, 1.0, 4.0, 6.0]),
    ("Vocal", [-2.0, 1.0, 5.0, 3.0, 0.0]),
    ("Rock", [5.0, 3.0, -1.0, 3.0, 5.0]),
    ("Pop", [2.0, 4.0, 3.0, 1.0, -1.0]),
];

#[derive(Clone, Debug, PartialEq)]
pub struct EqualizerState {
    pub enabled: bool,
    pub gains: [f32; 5],
}

impl Default for EqualizerState {
    fn default() -> Self {
        Self {
            enabled: false,
            gains: [0.0; 5],
        }
    }
}

/// Lock-free EQ parameters shared between the UI thread and the realtime
/// audio thread. The old `RwLock<EqualizerState>` read on every sample (up to
/// 44,100 lock acquisitions per second) risked priority inversion and audible
/// dropouts; these atomics publish gains with a generation counter instead.
pub struct EqualizerShared {
    enabled: std::sync::atomic::AtomicBool,
    gains_bits: [std::sync::atomic::AtomicU32; 5],
    generation: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for EqualizerShared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (enabled, gains, generation) = self.load();
        f.debug_struct("EqualizerShared")
            .field("enabled", &enabled)
            .field("gains", &gains)
            .field("generation", &generation)
            .finish()
    }
}

impl EqualizerShared {
    pub fn new(enabled: bool, gains: [f32; 5]) -> Self {
        Self {
            enabled: std::sync::atomic::AtomicBool::new(enabled),
            gains_bits: gains.map(|gain| std::sync::atomic::AtomicU32::new(gain.to_bits())),
            generation: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Publish new parameters. Called from the UI thread only.
    pub fn store(&self, enabled: bool, gains: [f32; 5]) {
        use std::sync::atomic::Ordering;
        for (slot, &gain) in self.gains_bits.iter().zip(gains.iter()) {
            slot.store(gain.to_bits(), Ordering::Relaxed);
        }
        self.enabled.store(enabled, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn load(&self) -> (bool, [f32; 5], u64) {
        use std::sync::atomic::Ordering;
        let gains = self
            .gains_bits
            .each_ref()
            .map(|slot| f32::from_bits(slot.load(Ordering::Relaxed)));
        let enabled = self.enabled.load(Ordering::Relaxed);
        let generation = self.generation.load(Ordering::Acquire);
        (enabled, gains, generation)
    }
}

/// Maximum channels per EQ frame. Five bands times eight channels fits in a
/// few cache lines and avoids the old double `Vec` pointer chase.
pub const MAX_EQ_CHANNELS: usize = 8;

#[derive(Clone, Copy, Debug)]
pub struct BiquadCoeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl BiquadCoeffs {
    pub fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }

    pub fn peaking(f0: f32, gain_db: f32, sample_rate: f32, q: f32) -> Self {
        if gain_db.abs() < 0.05 || f0 <= 0.0 || sample_rate <= 0.0 || f0 >= sample_rate * 0.49 {
            return Self::identity();
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (f0 / sample_rate);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BiquadChannel {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl BiquadChannel {
    #[inline]
    pub fn process(&mut self, input: f32, coeffs: &BiquadCoeffs) -> f32 {
        let output = coeffs.b0 * input + coeffs.b1 * self.x1 + coeffs.b2 * self.x2
            - coeffs.a1 * self.y1
            - coeffs.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = input;
        self.y2 = self.y1;
        self.y1 = output;
        output
    }
}

/// Peak level of the audio leaving the player, written by the audio thread
/// and read by the interface. Cloning shares the same reading.
#[derive(Clone, Debug, Default)]
pub struct LevelMeter(Arc<std::sync::atomic::AtomicU32>);

impl LevelMeter {
    /// The current level, roughly 0 for silence and 1 for a full scale peak.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.0.load(std::sync::atomic::Ordering::Relaxed))
    }

    fn store(&self, value: f32) {
        self.0
            .store(value.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
}

/// Samples per meter update: about 11 ms at 48 kHz stereo, fast enough to
/// follow a beat without writing on every sample.
const METER_WINDOW: u32 = 1024;

pub struct EqualizerSource<I> {
    input: I,
    channels: u16,
    sample_rate: u32,
    current_channel: usize,
    /// Flat `[band][channel]` storage: contiguous, no per-band heap pointer.
    filters: [[BiquadChannel; MAX_EQ_CHANNELS]; 5],
    coeffs: [BiquadCoeffs; 5],
    cached_enabled: bool,
    cached_gains: [f32; 5],
    cached_generation: u64,
    /// Bit `b` set while band `b` is enabled and audible (|gain| >= 0.05).
    active_mask: u8,
    shared: Arc<EqualizerShared>,
    meter: LevelMeter,
    peak: f32,
    metered: u32,
}

fn active_band_mask(enabled: bool, gains: &[f32; 5]) -> u8 {
    if !enabled {
        return 0;
    }
    let mut mask = 0u8;
    for (b, &gain) in gains.iter().enumerate() {
        if gain.abs() >= 0.05 {
            mask |= 1 << b;
        }
    }
    mask
}

impl<I> EqualizerSource<I>
where
    I: Source<Item = f32>,
{
    pub fn new(input: I, shared: Arc<EqualizerShared>, meter: LevelMeter) -> Self {
        let channels = input.channels().max(1).min(MAX_EQ_CHANNELS as u16);
        let sample_rate = input.sample_rate().max(1);
        let (enabled, gains, generation) = shared.load();
        let mut coeffs = [BiquadCoeffs::identity(); 5];
        for b in 0..5 {
            coeffs[b] = BiquadCoeffs::peaking(EQ_FREQUENCIES[b], gains[b], sample_rate as f32, 1.0);
        }
        Self {
            input,
            channels,
            sample_rate,
            current_channel: 0,
            filters: [[BiquadChannel::default(); MAX_EQ_CHANNELS]; 5],
            coeffs,
            cached_enabled: enabled,
            cached_gains: gains,
            cached_generation: generation,
            active_mask: active_band_mask(enabled, &gains),
            meter,
            peak: 0.0,
            metered: 0,
            shared,
        }
    }

    /// Backwards-compatible constructor for a fixed snapshot (used by tests
    /// that don't need live updates).
    #[allow(dead_code)]
    pub fn new_static(input: I, state: &EqualizerState, meter: LevelMeter) -> Self {
        Self::new(
            input,
            Arc::new(EqualizerShared::new(state.enabled, state.gains)),
            meter,
        )
    }

    #[inline]
    fn poll_params(&mut self) {
        let generation = self.shared.generation();
        if generation == self.cached_generation {
            return;
        }
        let (enabled, gains, generation) = self.shared.load();
        self.cached_generation = generation;
        self.cached_enabled = enabled;
        self.cached_gains = gains;
        for (b, &freq) in EQ_FREQUENCIES.iter().enumerate() {
            self.coeffs[b] = BiquadCoeffs::peaking(freq, gains[b], self.sample_rate as f32, 1.0);
        }
        self.active_mask = active_band_mask(enabled, &gains);
    }
}

impl<I> Source for EqualizerSource<I>
where
    I: Source<Item = f32>,
{
    #[inline]
    fn current_span_len(&self) -> Option<usize> {
        self.input.current_span_len()
    }

    #[inline]
    fn channels(&self) -> u16 {
        self.channels
    }

    #[inline]
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.input.total_duration()
    }

    #[inline]
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.current_channel = 0;
        for band in &mut self.filters {
            for ch in band.iter_mut() {
                *ch = BiquadChannel::default();
            }
        }
        self.input.try_seek(pos)
    }
}

impl<I> EqualizerSource<I> {
    /// Tracks the peak over a short window. The level jumps to a new peak at
    /// once and falls back gradually, so the meter follows transients without
    /// flickering between windows.
    #[inline]
    fn meter_sample(&mut self, sample: f32) {
        self.peak = self.peak.max(sample.abs());
        self.metered += 1;
        if self.metered >= METER_WINDOW {
            let previous = self.meter.level();
            let level = if self.peak > previous {
                self.peak
            } else {
                previous * 0.80 + self.peak * 0.20
            };
            self.meter.store(level.clamp(0.0, 1.0));
            self.peak = 0.0;
            self.metered = 0;
        }
    }
}

impl<I> Iterator for EqualizerSource<I>
where
    I: Source<Item = f32>,
{
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let sample = self.input.next()?;
        self.meter_sample(sample);

        // One generation load per audio frame; coefficients rebuild only when
        // the UI actually published new gains.
        if self.current_channel == 0 {
            self.poll_params();
            if self.active_mask == 0 {
                self.current_channel = (self.current_channel + 1) % (self.channels as usize);
                return Some(sample);
            }
        }

        let ch = self.current_channel;
        self.current_channel = (ch + 1) % (self.channels as usize);

        let mut out = sample;
        let mut mask = self.active_mask;
        while mask != 0 {
            let b = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            out = self.filters[b][ch].process(out, &self.coeffs[b]);
        }

        Some(out.clamp(-1.0, 1.0))
    }
}

const HEARTBEAT_TIMEOUT: Duration = Duration::from_millis(1750);
/// Bluetooth devices can take seconds to start pulling audio after opening.
const HEARTBEAT_STARTUP_GRACE: Duration = Duration::from_secs(5);
const DEFAULT_DEVICE_POLL: Duration = Duration::from_secs(1);
const OUTPUT_RETRY: Duration = Duration::from_millis(1500);
const OUTPUT_RETRY_MAX: Duration = Duration::from_secs(20);
/// An open that takes longer than this is abandoned to its thread and retried.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a new stream waits for the previous one to let go of the device.
const RELEASE_WAIT: Duration = Duration::from_secs(1);
/// A failed seek this close to the end is treated as reaching the end.
const END_SLACK: Duration = Duration::from_secs(1);
const HEARTBEAT_STRIDE: u32 = 256;

/// How long a lost or broken output is left closed before deciding whether its
/// device is really gone, so a brief dropout (a Bluetooth profile switch, a
/// driver reset) does not pause.
const UNPLUG_SETTLE: Duration = Duration::from_millis(1500);

/// Silent source whose counter shows the UI thread that the audio callback still runs.
struct Heartbeat {
    beats: Arc<AtomicU64>,
    channels: u16,
    sample_rate: u32,
    samples: u32,
}

impl Iterator for Heartbeat {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        self.samples += 1;
        if self.samples >= HEARTBEAT_STRIDE {
            self.samples = 0;
            self.beats.fetch_add(1, Ordering::Relaxed);
        }
        Some(0.0)
    }
}

impl Source for Heartbeat {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[derive(Clone, Copy, Debug)]
struct HeartbeatWatch {
    seen: u64,
    changed_at: Instant,
}

impl HeartbeatWatch {
    fn new(now: Instant) -> Self {
        Self {
            seen: 0,
            changed_at: now,
        }
    }

    fn observe(&mut self, beats: u64, now: Instant) -> Duration {
        if beats != self.seen {
            self.seen = beats;
            self.changed_at = now;
        }
        now.saturating_duration_since(self.changed_at)
    }

    fn has_beaten(&self) -> bool {
        self.seen != 0
    }
}

fn should_rebuild(
    failed: bool,
    heartbeat_age: Duration,
    has_beaten: bool,
    default_changed: bool,
) -> bool {
    let timeout = if has_beaten {
        HEARTBEAT_TIMEOUT
    } else {
        HEARTBEAT_STARTUP_GRACE
    };
    failed || heartbeat_age >= timeout || default_changed
}

/// What a poll does about the open output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutputStep {
    Keep,
    /// Another device became the default while this one is still there.
    Follow,
    /// Close it, wait `UNPLUG_SETTLE`, then see whether its device is gone.
    Settle,
}

/// `broken` is a failed or stalled stream. `present` says whether the stream's
/// device is still listed, `None` when that cannot be told.
fn output_step(broken: bool, default_changed: bool, present: Option<bool>) -> OutputStep {
    if broken || (default_changed && present == Some(false)) {
        OutputStep::Settle
    } else if default_changed {
        OutputStep::Follow
    } else {
        OutputStep::Keep
    }
}

/// Whether an output device of this name is still active; `None` when the
/// devices cannot be listed.
fn output_present(name: &str) -> Option<bool> {
    // ALSA only lists devices it can open, and its "default" never goes away;
    // the sound server moves the stream there.
    if cfg!(target_os = "linux") {
        return None;
    }
    // cpal's WASAPI `name()` panics when a device's property store can't be opened.
    crate::crash::catch_quietly(|| {
        let mut devices = cpal::default_host().output_devices().ok()?;
        Some(devices.any(|device| {
            crate::crash::catch_quietly(|| device.name().ok())
                .flatten()
                .is_some_and(|other| other == name)
        }))
    })
    .flatten()
}

/// What `poll` found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polled {
    Unchanged,
    Changed,
    /// The device in use is gone; playback is now paused.
    Unplugged,
}

/// An output closed while waiting to see whether its device is gone.
struct Lost {
    /// The device it played on; `None` when that is not known.
    device_name: Option<String>,
    since: Instant,
    released: mpsc::Receiver<()>,
}

#[derive(Clone, Copy, Debug)]
struct Throttle {
    base: Duration,
    interval: Duration,
    last: Option<Instant>,
}

impl Throttle {
    fn new(interval: Duration) -> Self {
        Self {
            base: interval,
            interval,
            last: None,
        }
    }

    fn ready(&mut self, now: Instant) -> bool {
        if self.last.is_some_and(|last| now < last + self.interval) {
            return false;
        }
        self.last = Some(now);
        true
    }

    fn back_off(&mut self, max: Duration) {
        self.interval = self.interval.saturating_mul(2).min(max);
    }

    fn reset(&mut self) {
        self.interval = self.base;
    }
}

fn playback_position(start: Duration, played: Duration, duration: Option<Duration>) -> Duration {
    let position = start.saturating_add(played);
    duration.map_or(position, |duration| position.min(duration))
}

/// `None` when the name could not be read, `Some(None)` when there is no output device.
fn default_output_name() -> Option<Option<String>> {
    // cpal's WASAPI `name()` panics when a device's property store can't be opened.
    crate::crash::catch_quietly(|| match cpal::default_host().default_output_device() {
        Some(device) => device.name().ok().map(Some),
        None => Some(None),
    })
    .flatten()
}

/// What the stream thread hands back; the `OutputStream` itself never leaves that thread.
struct Opened {
    mixer: Mixer,
    /// The default output device when this stream was opened.
    device_name: Option<String>,
    on_default: bool,
    failed: Arc<AtomicBool>,
    beats: Arc<AtomicU64>,
    keep_alive: mpsc::Sender<()>,
    released: mpsc::Receiver<()>,
}

/// Opens and later closes a stream on its own thread, so a hung driver can't freeze the UI.
fn spawn_output(previous: Option<mpsc::Receiver<()>>) -> mpsc::Receiver<Option<Opened>> {
    let (sender, receiver) = mpsc::channel();
    // A failed spawn drops `sender`, which reads as a failed open.
    let _ = std::thread::Builder::new()
        .name("audio-output".into())
        .spawn(move || {
            if let Some(previous) = previous {
                let _ = previous.recv_timeout(RELEASE_WAIT);
            }
            let failed = Arc::new(AtomicBool::new(false));
            let Some((mut stream, device_name, on_default)) =
                crate::crash::catch_quietly(|| open_stream(&failed)).flatten()
            else {
                let _ = sender.send(None);
                return;
            };
            stream.log_on_drop(false);
            let beats = Arc::new(AtomicU64::new(0));
            let config = *stream.config();
            stream.mixer().add(Heartbeat {
                beats: beats.clone(),
                channels: config.channel_count(),
                sample_rate: config.sample_rate(),
                samples: 0,
            });
            let (keep_alive, kept) = mpsc::channel();
            let (released_sender, released) = mpsc::channel();
            let opened = Opened {
                mixer: stream.mixer().clone(),
                device_name,
                on_default,
                failed,
                beats,
                keep_alive,
                released,
            };
            if sender.send(Some(opened)).is_ok() {
                let _ = kept.recv();
            }
            drop(stream);
            drop(released_sender);
        });
    receiver
}

fn open_stream(failed: &Arc<AtomicBool>) -> Option<(OutputStream, Option<String>, bool)> {
    let on_error = {
        let failed = failed.clone();
        // Runs on the audio thread; only a flag, the UI thread does the rest.
        move |error: cpal::StreamError| {
            if matches!(error, cpal::StreamError::DeviceNotAvailable) {
                failed.store(true, Ordering::Relaxed);
            }
        }
    };
    let open = |device: cpal::Device| {
        OutputStreamBuilder::from_device(device)
            .ok()?
            .with_error_callback(on_error.clone())
            .open_stream_or_fallback()
            .ok()
    };
    let host = cpal::default_host();
    let default = host.default_output_device();
    // A panic here only loses the name, which turns off default-change detection.
    let device_name = default
        .as_ref()
        .and_then(|device| crate::crash::catch_quietly(|| device.name().ok()).flatten());
    if let Some(stream) = default.and_then(open) {
        return Some((stream, device_name, true));
    }
    let stream = host.output_devices().ok()?.find_map(open)?;
    Some((stream, device_name, false))
}

struct Output {
    mixer: Mixer,
    sink: Sink,
    device_name: Option<String>,
    on_default: bool,
    failed: Arc<AtomicBool>,
    beats: Arc<AtomicU64>,
    watch: HeartbeatWatch,
    _keep_alive: mpsc::Sender<()>,
    released: mpsc::Receiver<()>,
}

impl Output {
    fn new(opened: Opened, now: Instant) -> Self {
        let sink = Sink::connect_new(&opened.mixer);
        sink.pause();
        Self {
            mixer: opened.mixer,
            sink,
            device_name: opened.device_name,
            on_default: opened.on_default,
            failed: opened.failed,
            beats: opened.beats,
            watch: HeartbeatWatch::new(now),
            _keep_alive: opened.keep_alive,
            released: opened.released,
        }
    }

    /// Lets the stream thread close the device; the receiver disconnects once it has.
    fn release(self) -> mpsc::Receiver<()> {
        self.released
    }
}

struct PendingOutput {
    opened: mpsc::Receiver<Option<Opened>>,
    started: Instant,
    /// Replacing a working output, or still starting the first one, so the UI
    /// need not report it as missing yet.
    replacing: bool,
}

/// Decodes `path` positioned at `at`; no decoder means `at` is the end of the track.
fn decode_at(
    path: &Path,
    at: Duration,
    duration: Option<Duration>,
) -> Result<(Option<Decoder<BufReader<File>>>, Duration)> {
    let mut decoder = decode_file(path)?;
    if at.is_zero() {
        return Ok((Some(decoder), at));
    }
    match decoder.try_seek(at) {
        Ok(()) => Ok((Some(decoder), at)),
        // Demuxers reject a seek at or past the last sample rather than ending.
        Err(_) if duration.is_some_and(|duration| at.saturating_add(END_SLACK) >= duration) => {
            Ok((None, at))
        }
        Err(error) => Err(anyhow!("{}: failed to seek: {error}", path.display())),
    }
}

/// Playback state lives here, not in the `Sink`, so it survives the output being rebuilt.
pub struct MediaPlayer {
    output: Option<Output>,
    pending: Option<PendingOutput>,
    lost: Option<Lost>,
    path: Option<PathBuf>,
    duration: Option<Duration>,
    volume: Cell<f32>,
    want_playing: Cell<bool>,
    /// Where the current source was seeked to; rodio counts from there.
    start: Duration,
    last_position: Duration,
    /// Counts loads and seeks, so the system media controls know when the
    /// position has jumped.
    position_epoch: u64,
    retry: Throttle,
    device_poll: Throttle,
    pub eq_state: Arc<std::sync::RwLock<EqualizerState>>,
    eq_shared: Arc<EqualizerShared>,
    meter: LevelMeter,
}

impl MediaPlayer {
    /// Opens the output in the background; the window never waits on a slow
    /// or absent device. Until it is up, `has_output` reports true so the UI
    /// doesn't flash "no audio device", and a track loaded in the meantime is
    /// restored onto the output the moment it arrives (see `poll`).
    pub fn new() -> Self {
        let mut player = Self::with_output(None);
        player.pending = Some(PendingOutput {
            opened: spawn_output(None),
            started: Instant::now(),
            replacing: true,
        });
        player
    }

    fn with_output(output: Option<Output>) -> Self {
        let now = Instant::now();
        let mut retry = Throttle::new(OUTPUT_RETRY);
        retry.ready(now);
        let mut device_poll = Throttle::new(DEFAULT_DEVICE_POLL);
        device_poll.ready(now);
        Self {
            output,
            pending: None,
            lost: None,
            path: None,
            duration: None,
            volume: Cell::new(1.0),
            want_playing: Cell::new(false),
            start: Duration::ZERO,
            last_position: Duration::ZERO,
            position_epoch: 0,
            retry,
            device_poll,
            eq_state: Arc::new(std::sync::RwLock::new(EqualizerState::default())),
            eq_shared: Arc::new(EqualizerShared::new(false, [0.0; 5])),
            meter: LevelMeter::default(),
        }
    }

    pub fn has_output(&self) -> bool {
        self.output.is_some()
            || self.lost.is_some()
            || self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.replacing)
    }

    fn start_open(&mut self, previous: Option<mpsc::Receiver<()>>, now: Instant) {
        self.pending = Some(PendingOutput {
            replacing: previous.is_some(),
            opened: spawn_output(previous),
            started: now,
        });
    }

    /// Pauses if the settled output's device turns out to be gone. Nothing
    /// ever resumes by itself.
    fn pause_if_unplugged(&self, present: Option<bool>) -> bool {
        let gone = present == Some(false);
        if gone {
            self.pause();
        }
        gone
    }

    /// Reopens a lost, stalled or no-longer-default output, pausing when its
    /// device has been unplugged or switched off.
    pub fn poll(&mut self) -> Polled {
        let now = Instant::now();
        if let Some(pending) = &self.pending {
            let opened = match pending.opened.try_recv() {
                Ok(opened) => opened,
                Err(mpsc::TryRecvError::Empty)
                    if now.saturating_duration_since(pending.started) < OPEN_TIMEOUT =>
                {
                    return Polled::Unchanged;
                }
                Err(_) => None,
            };
            self.pending = None;
            let Some(opened) = opened else {
                self.retry.back_off(OUTPUT_RETRY_MAX);
                return Polled::Changed;
            };
            self.output = Some(Output::new(opened, now));
            self.restore();
            return Polled::Changed;
        }
        if let Some(lost) = &self.lost {
            if now.saturating_duration_since(lost.since) < UNPLUG_SETTLE {
                return Polled::Unchanged;
            }
        }
        if let Some(lost) = self.lost.take() {
            let present = lost.device_name.as_deref().and_then(output_present);
            let gone = self.pause_if_unplugged(present);
            self.start_open(Some(lost.released), now);
            return if gone {
                Polled::Unplugged
            } else {
                Polled::Changed
            };
        }
        let health = self.output.as_mut().map(|output| {
            let age = output
                .watch
                .observe(output.beats.load(Ordering::Relaxed), now);
            (
                output.failed.load(Ordering::Relaxed),
                age,
                output.watch.has_beaten(),
                output.device_name.clone(),
                output.on_default,
            )
        });
        let Some((failed, age, has_beaten, opened_default, on_default)) = health else {
            if self.retry.ready(now) {
                self.start_open(None, now);
            }
            return Polled::Unchanged;
        };
        let healthy = !should_rebuild(failed, age, has_beaten, false);
        if healthy {
            self.last_position = self.position();
            if has_beaten {
                self.retry.reset();
            }
        }
        let new_default = (healthy && self.device_poll.ready(now))
            .then(default_output_name)
            .flatten()
            .filter(|name| *name != opened_default);
        // A stream opened on a fallback device is not on the one named.
        let device_name = opened_default.filter(|_| on_default);
        let present = (!healthy || new_default.is_some())
            .then(|| device_name.as_deref().and_then(output_present))
            .flatten();
        let step = output_step(!healthy, new_default.is_some(), present);
        // An unplugged device is dealt with at once; anything else is throttled.
        if step == OutputStep::Keep || (present != Some(false) && !self.retry.ready(now)) {
            return Polled::Unchanged;
        }
        // CoreAudio's default-output unit already follows the system default.
        if step == OutputStep::Follow && cfg!(target_os = "macos") && on_default {
            if let (Some(output), Some(name)) = (self.output.as_mut(), new_default) {
                output.device_name = name;
            }
            return Polled::Unchanged;
        }
        if !has_beaten {
            self.retry.back_off(OUTPUT_RETRY_MAX);
        }
        let Some(output) = self.output.take() else {
            return Polled::Unchanged;
        };
        if self.path.is_some() && !output.sink.empty() {
            self.last_position =
                playback_position(self.start, output.sink.get_pos(), self.duration);
        }
        let released = output.release();
        if step == OutputStep::Settle {
            self.lost = Some(Lost {
                device_name,
                since: now,
                released,
            });
        } else {
            self.start_open(Some(released), now);
        }
        Polled::Changed
    }

    fn publish_equalizer(&self) {
        let (enabled, gains) = self
            .eq_state
            .read()
            .map(|state| (state.enabled, state.gains))
            .unwrap_or((false, [0.0; 5]));
        self.eq_shared.store(enabled, gains);
    }

    /// A fresh sink never waits on the audio thread, unlike seeking or clearing a dead one.
    fn replace_sink(&mut self, decoder: Option<Decoder<BufReader<File>>>) {
        self.position_epoch += 1;
        let Some(output) = self.output.as_mut() else {
            return;
        };
        let sink = Sink::connect_new(&output.mixer);
        sink.pause();
        sink.set_volume(self.volume.get());
        if let Some(decoder) = decoder {
            sink.append(EqualizerSource::new(
                decoder,
                self.eq_shared.clone(),
                self.meter.clone(),
            ));
        }
        if self.want_playing.get() {
            sink.play();
        }
        output.sink.stop();
        output.sink = sink;
    }

    /// Puts the current track back at its last position on a new output.
    fn restore(&mut self) {
        let at = self.last_position;
        let (decoder, start) = match self.path.clone() {
            Some(path) => decode_at(&path, at, self.duration)
                .or_else(|_| decode_file(&path).map(|decoder| (Some(decoder), Duration::ZERO)))
                .unwrap_or((None, at)),
            None => (None, Duration::ZERO),
        };
        self.start = start;
        self.last_position = start;
        self.replace_sink(decoder);
    }

    pub fn load(&mut self, path: &Path) -> Result<()> {
        let decoder = decode_file(path)?;
        let duration = decoder
            .total_duration()
            .filter(|duration| !duration.is_zero())
            .or_else(|| {
                lofty::read_from_path(path)
                    .ok()
                    .map(|tagged| tagged.properties().duration())
                    .filter(|duration| !duration.is_zero())
            });
        self.path = Some(path.to_path_buf());
        self.duration = duration;
        self.want_playing.set(false);
        self.start = Duration::ZERO;
        self.last_position = Duration::ZERO;
        self.replace_sink(Some(decoder));
        Ok(())
    }

    /// Shared peak meter for the audio being played.
    pub fn meter(&self) -> LevelMeter {
        self.meter.clone()
    }

    pub fn play(&self) {
        self.want_playing.set(true);
        if let Some(output) = &self.output {
            output.sink.play();
        }
    }

    pub fn pause(&self) {
        self.want_playing.set(false);
        if let Some(output) = &self.output {
            output.sink.pause();
        }
    }

    #[allow(dead_code)]
    pub fn is_paused(&self) -> bool {
        !self.want_playing.get()
    }

    pub fn position(&self) -> Duration {
        if self.is_finished() {
            return self.duration.unwrap_or(self.last_position);
        }
        match &self.output {
            Some(output) if self.path.is_some() => {
                playback_position(self.start, output.sink.get_pos(), self.duration)
            }
            _ => self.last_position,
        }
    }

    pub fn position_epoch(&self) -> u64 {
        self.position_epoch
    }

    pub fn duration(&self) -> Option<Duration> {
        self.duration
    }

    pub fn is_finished(&self) -> bool {
        self.path.is_some()
            && self
                .output
                .as_ref()
                .is_some_and(|output| output.sink.empty())
    }

    /// Seeks a fresh decoder, since `Sink::try_seek` blocks forever on a dead stream.
    pub fn seek(&mut self, position: Duration) -> Result<()> {
        let Some(path) = self.path.clone() else {
            bail!("No active track to seek; load a track first");
        };
        let position = self
            .duration
            .map_or(position, |duration| position.min(duration));
        if self.output.is_none() {
            self.last_position = position;
            self.position_epoch += 1;
            return Ok(());
        }
        let (decoder, start) = decode_at(&path, position, self.duration)?;
        self.start = start;
        self.last_position = start;
        self.replace_sink(decoder);
        Ok(())
    }

    pub fn skip_forward(&mut self, offset: Duration) -> Result<()> {
        let current = self.position();
        let duration = self.duration.unwrap_or(current + offset);
        let target = (current + offset).min(duration);
        self.seek(target)
    }

    pub fn skip_backward(&mut self, offset: Duration) -> Result<()> {
        let target = self.position().saturating_sub(offset);
        self.seek(target)
    }

    pub fn set_equalizer_enabled(&self, enabled: bool) {
        if let Ok(mut state) = self.eq_state.write() {
            state.enabled = enabled;
        }
        let gains = self
            .eq_state
            .read()
            .map(|state| state.gains)
            .unwrap_or([0.0; 5]);
        self.eq_shared.store(enabled, gains);
    }

    pub fn set_equalizer_gains(&self, gains: [f32; 5]) {
        if let Ok(mut state) = self.eq_state.write() {
            state.gains = gains;
        }
        let enabled = self
            .eq_state
            .read()
            .map(|state| state.enabled)
            .unwrap_or(false);
        self.eq_shared.store(enabled, gains);
    }

    #[allow(dead_code)]
    pub fn set_equalizer_band(&self, band: usize, gain_db: f32) {
        if band < 5 {
            if let Ok(mut state) = self.eq_state.write() {
                state.gains[band] = gain_db.clamp(-12.0, 12.0);
            }
            self.publish_equalizer();
        }
    }

    #[allow(dead_code)]
    pub fn equalizer_state(&self) -> EqualizerState {
        self.eq_state.read().map(|s| s.clone()).unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn volume(&self) -> f32 {
        self.volume.get()
    }

    pub fn set_volume(&self, volume: f32) {
        if volume.is_finite() {
            let volume = volume.clamp(0.0, 1.0);
            self.volume.set(volume);
            if let Some(output) = &self.output {
                output.sink.set_volume(volume);
            }
        }
    }

    pub fn stop(&mut self) {
        self.path = None;
        self.duration = None;
        self.want_playing.set(false);
        self.start = Duration::ZERO;
        self.last_position = Duration::ZERO;
        self.replace_sink(None);
    }
}

fn decode_file(path: &Path) -> Result<Decoder<BufReader<File>>> {
    let file =
        File::open(path).with_context(|| format!("{}: failed to open audio", path.display()))?;
    if !file.metadata()?.is_file() {
        bail!("{}: expected a regular audio file", path.display());
    }
    Decoder::try_from(file).with_context(|| format!("{}: failed to decode audio", path.display()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn play_cache_files_are_previews_and_music_files_are_not() {
        let cache = discover_cache_folder().unwrap();
        assert!(is_discover_preview(&cache.join("Artist - Song.m4a")));
        assert!(!is_discover_preview(
            &cache.parent().unwrap().join("Artist - Song.m4a")
        ));
        assert!(!is_discover_preview(
            &default_music_folder()
                .unwrap_or_default()
                .join("Artist - Song.m4a")
        ));
    }

    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "noir-media-{}-{timestamp}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_wav(path: &Path) {
        let sample_rate = 8_000_u32;
        let data_size = sample_rate * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        bytes.resize(44 + data_size as usize, 0);
        fs::write(path, bytes).unwrap();
    }

    fn timestamp_tag(timestamp: &[u8]) -> Vec<u8> {
        let mut frames = Vec::new();
        for (id, value) in [
            (b"TIT2", b"\x03Tagged title".as_slice()),
            (b"TPE1", b"\x03Tagged artist".as_slice()),
            (b"TALB", b"\x03Tagged album".as_slice()),
            (b"TDRC", timestamp),
        ] {
            assert!(value.len() < 128);
            frames.extend_from_slice(id);
            frames.extend_from_slice(&[0, 0, 0, value.len() as u8, 0, 0]);
            frames.extend_from_slice(value);
        }
        assert!(frames.len() < 128);
        let mut bytes = b"ID3\x04\x00\x00\x00\x00\x00".to_vec();
        bytes.push(frames.len() as u8);
        bytes.extend_from_slice(&frames);
        bytes
    }

    fn write_tagged_mp3(path: &Path, timestamp: &[u8]) {
        let mut bytes = timestamp_tag(timestamp);
        for _ in 0..8 {
            let mut frame = [0_u8; 417];
            frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0xc0]);
            bytes.extend_from_slice(&frame);
        }
        fs::write(path, bytes).unwrap();
        let mut decoder = decode_file(path).unwrap();
        assert_eq!(decoder.sample_rate(), 44_100);
        assert_eq!(decoder.channels(), 1);
        assert_eq!(decoder.next(), Some(0.0));
    }

    #[test]
    fn download_filenames_are_portable_and_keep_unicode() {
        assert_eq!(audio_filename("Song", "Artist"), "Artist - Song");
        assert_eq!(audio_filename("CON", "LPT1"), "_LPT1 - _CON");
        assert_eq!(audio_filename("... ", " "), "track - track");
        assert_eq!(audio_filename("夜の歌", "Björk"), "Björk - 夜の歌");
        let name = audio_filename("../../bad: song?\u{0}\n", " A  B. ");
        assert!(!name
            .chars()
            .any(|c| c.is_control() || "\\/:*?\"<>|".contains(c)));
        assert!(!name.ends_with(['.', ' ']));
        assert!(
            audio_filename(&"夜".repeat(200), &"a".repeat(200))
                .chars()
                .count()
                <= 123
        );
    }

    #[test]
    fn publishing_never_overwrites_and_temporary_files_are_removed() {
        let temp = TempDir::new();
        let partial = TemporaryAudio(temp.0.join("audio.part"));
        fs::write(&partial.0, b"prepared bytes").unwrap();
        let first = publish_audio(&partial.0, &temp.0, "Artist - Song", "mp3").unwrap();
        let second = publish_audio(&partial.0, &temp.0, "Artist - Song", "mp3").unwrap();
        assert_eq!(first.file_name().unwrap(), "Artist - Song.mp3");
        assert_eq!(second.file_name().unwrap(), "Artist - Song (1).mp3");
        let partial_path = partial.0.clone();
        drop(partial);
        assert!(!partial_path.exists());
        assert_eq!(fs::read(first).unwrap(), b"prepared bytes");
        assert_eq!(fs::read(second).unwrap(), b"prepared bytes");
    }

    #[test]
    fn partial_cleanup_is_limited_to_the_jobs_own_files() {
        let temp = TempDir::new();
        let finished = temp.0.join("Artist - Song.m4a");
        fs::write(&finished, b"done").unwrap();
        let [mine, other] = [".noir-dl-1", ".noir-dl-2"].map(|name| {
            let folder = temp.0.join(name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("audio.webm"), b"half").unwrap();
            folder
        });

        drop(Scratch(mine.clone()));

        assert!(!mine.exists());
        assert!(other.join("audio.webm").exists());
        assert!(finished.exists());
    }

    #[test]
    fn malformed_timestamp_keeps_playable_mp3_and_other_metadata() {
        let temp = TempDir::new();
        let path = temp.0.join("timestamp.mp3");
        write_tagged_mp3(&path, b"\x03not-a-date");
        assert!(Probe::open(&path).unwrap().read().is_err());
        let result = scan_folder(&temp.0);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.tracks.len(), 1);
        let track = &result.tracks[0];
        assert_eq!(track.path, path);
        assert_eq!(track.title, "Tagged title");
        assert_eq!(track.artist, "Tagged artist");
        assert_eq!(track.album, "Tagged album");
        assert!(!track.duration.is_zero());
        assert!(track.artwork.is_none());
    }

    #[test]
    fn undecodable_timestamp_text_uses_audio_fallback() {
        let temp = TempDir::new();
        let path = temp.0.join("fallback.mp3");
        write_tagged_mp3(&path, b"\x03\xff");
        assert!(Probe::open(&path)
            .unwrap()
            .options(ParseOptions::new().parsing_mode(ParsingMode::Relaxed))
            .read()
            .is_err());
        let result = scan_folder(&temp.0);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.tracks.len(), 1);
        let track = &result.tracks[0];
        assert_eq!(track.path, path);
        assert_eq!(track.title, "fallback");
        assert_eq!(track.artist, "Unknown Artist");
        assert_eq!(track.album, "Unknown Album");
        assert!(!track.duration.is_zero());
        assert!(track.artwork.is_none());
    }

    #[test]
    fn malformed_timestamp_without_audio_is_rejected() {
        let temp = TempDir::new();
        for (name, timestamp) in [
            ("bad-date.mp3", b"\x03not-a-date".as_slice()),
            ("bad-text.mp3", b"\x03\xff".as_slice()),
        ] {
            fs::write(temp.0.join(name), timestamp_tag(timestamp)).unwrap();
        }
        let result = scan_folder(&temp.0);
        assert!(result.tracks.is_empty());
        assert_eq!(result.errors.len(), 2);
    }

    #[test]
    fn extensions_are_case_insensitive_and_limited_to_enabled_formats() {
        for extension in [
            "mp3", "FLAC", "Wav", "ogg", "oga", "m4a", "mp4", "aac", "aif", "aiff",
        ] {
            assert!(supported_extension(Path::new(&format!(
                "track.{extension}"
            ))));
        }
        for filename in [
            "track",
            "track.txt",
            "track.opus",
            "track.wma",
            "track.mp3.txt",
        ] {
            assert!(!supported_extension(Path::new(filename)));
        }
    }

    #[test]
    fn missing_folder_and_file_root_report_errors() {
        let temp = TempDir::new();
        let missing = scan_folder(&temp.0.join("missing"));
        assert!(missing.tracks.is_empty());
        assert_eq!(missing.errors.len(), 1);
        let path = temp.0.join("song.wav");
        write_wav(&path);
        let file_root = scan_folder(&path);
        assert!(file_root.tracks.is_empty());
        assert_eq!(file_root.errors.len(), 1);
    }

    #[test]
    fn empty_folder_has_no_errors() {
        let temp = TempDir::new();
        let result = scan_folder(&temp.0);
        assert!(result.tracks.is_empty());
        assert!(result.errors.is_empty());
    }

    #[test]
    fn invalid_audio_reports_errors_and_unsupported_files_are_ignored() {
        let temp = TempDir::new();
        fs::write(temp.0.join("broken.MP3"), b"not audio").unwrap();
        fs::write(temp.0.join("empty.flac"), []).unwrap();
        fs::write(temp.0.join("notes.txt"), b"not audio").unwrap();
        write_wav(&temp.0.join("valid.wav"));
        let result = scan_folder(&temp.0);
        assert_eq!(result.tracks.len(), 1);
        assert_eq!(result.errors.len(), 2);
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("broken.MP3")));
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("empty.flac")));
    }

    #[test]
    fn recursive_scan_uses_filename_fallback_and_deterministic_order() {
        let temp = TempDir::new();
        fs::create_dir(temp.0.join("nested")).unwrap();
        write_wav(&temp.0.join("Zulu.wav"));
        write_wav(&temp.0.join("nested").join("alpha.WAV"));
        write_wav(&temp.0.join("alpha.wav"));
        let result = scan_folder(&temp.0);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.tracks.len(), 3);
        assert_eq!(result.tracks[0].title, "alpha");
        assert_eq!(result.tracks[0].path, temp.0.join("alpha.wav"));
        assert_eq!(result.tracks[1].title, "alpha");
        assert_eq!(result.tracks[2].title, "Zulu");
        for track in &result.tracks {
            assert_eq!(track.artist, "Unknown Artist");
            assert_eq!(track.album, "Unknown Album");
            assert_eq!(track.duration, Duration::from_secs(1));
            assert!(track.artwork.is_none());
        }
        let again = scan_folder(&temp.0);
        assert_eq!(
            result
                .tracks
                .iter()
                .map(|track| &track.path)
                .collect::<Vec<_>>(),
            again
                .tracks
                .iter()
                .map(|track| &track.path)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn decoder_reads_real_samples_and_seeks_without_an_output_device() {
        let temp = TempDir::new();
        let path = temp.0.join("sound.wav");
        write_wav(&path);
        let mut decoder = decode_file(&path).unwrap();
        assert_eq!(decoder.total_duration(), Some(Duration::from_secs(1)));
        assert_eq!(decoder.next(), Some(0.0));
        decoder.try_seek(Duration::from_millis(500)).unwrap();
        assert_eq!(decoder.next(), Some(0.0));
    }

    #[test]
    fn decoder_rejects_missing_and_invalid_files() {
        let temp = TempDir::new();
        assert!(decode_file(&temp.0.join("missing.wav")).is_err());
        let path = temp.0.join("broken.mp3");
        fs::write(&path, b"not audio").unwrap();
        assert!(decode_file(&path).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn scan_does_not_follow_file_directory_or_root_symlinks() {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new();
        let outside = TempDir::new();
        write_wav(&outside.0.join("outside.wav"));
        symlink(&outside.0, temp.0.join("directory-link")).unwrap();
        symlink(outside.0.join("outside.wav"), temp.0.join("file-link.wav")).unwrap();
        symlink(&temp.0, temp.0.join("loop")).unwrap();
        let result = scan_folder(&temp.0);
        assert!(result.tracks.is_empty());
        assert!(result.errors.is_empty());
        let root = scan_folder(&temp.0.join("directory-link"));
        assert!(root.tracks.is_empty());
        assert_eq!(root.errors.len(), 1);
    }

    #[test]
    fn equalizer_coefficients_and_neutral_state() {
        let state = EqualizerState::default();
        assert!(!state.enabled);
        assert_eq!(state.gains, [0.0; 5]);

        let neutral = BiquadCoeffs::peaking(1000.0, 44100.0, 0.0, 1.0);
        let mut ch = BiquadChannel::default();
        assert_eq!(ch.process(0.5, &neutral), 0.5);

        let boost = BiquadCoeffs::peaking(1000.0, 44100.0, 6.0, 1.0);
        let out = ch.process(0.5, &boost);
        assert!(out.is_finite());
        assert_ne!(out, 0.0);
    }

    #[test]
    fn equalizer_source_processes_audio_and_seeks() {
        let temp = TempDir::new();
        let path = temp.0.join("eq_test.wav");
        write_wav(&path);
        let decoder = decode_file(&path).unwrap();

        let state = EqualizerState {
            enabled: true,
            gains: [6.0, 3.0, 0.0, -3.0, -6.0],
        };

        let mut eq_source = EqualizerSource::new_static(decoder, &state, LevelMeter::default());
        assert_eq!(eq_source.channels(), 1);
        assert_eq!(eq_source.sample_rate(), 8000);
        assert_eq!(eq_source.total_duration(), Some(Duration::from_secs(1)));

        let mut sample_count = 0;
        for _ in 0..100 {
            if let Some(s) = eq_source.next() {
                assert!(s.is_finite());
                sample_count += 1;
            }
        }
        assert_eq!(sample_count, 100);

        assert!(eq_source.try_seek(Duration::from_millis(200)).is_ok());
        let sample_after_seek = eq_source.next();
        assert!(sample_after_seek.is_some());
    }

    #[test]
    fn equalizer_presets_are_valid() {
        assert_eq!(EQ_FREQUENCIES.len(), 5);
        assert_eq!(EQ_FREQUENCIES, [60.0, 230.0, 910.0, 3600.0, 14000.0]);
        for (name, gains) in EQ_PRESETS {
            assert!(!name.is_empty());
            assert_eq!(gains.len(), 5);
            for &g in gains {
                assert!(
                    (-12.0..=12.0).contains(&g),
                    "Preset {name} gain out of bounds: {g}"
                );
            }
        }
    }

    #[test]
    fn multi_folder_scan_aggregates_and_deduplicates() {
        let temp1 = TempDir::new();
        let temp2 = TempDir::new();
        let path1 = temp1.0.join("track1.wav");
        let path2 = temp2.0.join("track2.wav");
        write_wav(&path1);
        write_wav(&path2);

        let (res, _) = scan_folders(
            &[temp1.0.clone(), temp2.0.clone(), temp1.0.clone()],
            &LibraryCache::default(),
        );
        assert_eq!(res.tracks.len(), 2);
        assert!(res.errors.is_empty());
    }

    #[test]
    fn parallel_work_keeps_input_order_and_runs_every_item_once() {
        let items: Vec<usize> = (0..1_000).collect();
        let visits: Vec<AtomicU64> = items.iter().map(|_| AtomicU64::new(0)).collect();

        let squares = map_parallel(&items, |item| {
            visits[*item].fetch_add(1, Ordering::Relaxed);
            item * item
        });

        assert_eq!(squares.len(), items.len());
        for (item, square) in items.iter().zip(&squares) {
            assert_eq!(*square, item * item, "results came back out of order");
        }
        for (item, visits) in visits.iter().enumerate() {
            assert_eq!(
                visits.load(Ordering::Relaxed),
                1,
                "item {item} was not run exactly once"
            );
        }
    }

    /// A cover is drawn at 158px at the largest, so what is kept has to be
    /// bounded regardless of what was embedded — the renderer holds every image
    /// it draws for the life of the process.
    #[test]
    fn covers_are_scaled_down_and_shared_across_an_album() {
        let embedded = encoded_artwork(900, 700);
        let original = embedded.len();
        let mut tracks: Vec<Track> = (0..4)
            .map(|index| track_with_artwork(index, Some(embedded.clone())))
            .collect();

        attach_covers(&mut tracks);

        for track in &tracks {
            let cover = track.artwork_image.as_ref().expect("cover was built");
            let size = cover.size(0);
            assert_eq!(size.width.0, COVER_EDGE as i32);
            let expected = (700.0 * f64::from(COVER_EDGE) / 900.0).round() as i32;
            assert_eq!(size.height.0, expected, "aspect ratio was not preserved");
            let kept = track.artwork.as_ref().expect("hero bytes were kept");
            assert!(
                kept.len() < original / 2,
                "hero bytes were not re-encoded smaller: {} of {original}",
                kept.len()
            );
            let hero = hero_image(kept).expect("hero decodes");
            assert!(hero.size(0).width.0 <= HERO_EDGE as i32);
        }

        let first = tracks[0].artwork_image.as_ref().unwrap();
        for track in &tracks[1..] {
            assert!(
                Arc::ptr_eq(first, track.artwork_image.as_ref().unwrap()),
                "an album decoded its cover more than once"
            );
        }
    }

    #[test]
    fn discover_thumbnails_are_bounded_and_garbage_is_refused() {
        let thumb = discover_thumb(&encoded_artwork(200, 150)).expect("thumbnail decodes");
        assert_eq!(thumb.size(0).width.0, DISCOVER_THUMB_EDGE as i32);
        assert_eq!(thumb.size(0).height.0, 72);
        let small = discover_thumb(&encoded_artwork(40, 40)).expect("small art decodes");
        assert_eq!(small.size(0).width.0, 40);
        assert!(discover_thumb(b"<html>not an image</html>").is_none());
        assert!(discover_thumb(&[]).is_none());
    }

    #[test]
    fn artwork_that_cannot_be_decoded_is_dropped() {
        let mut tracks = vec![track_with_artwork(0, Some(Arc::from(vec![1u8, 2, 3, 4])))];

        attach_covers(&mut tracks);

        assert!(tracks[0].artwork.is_none());
        assert!(tracks[0].artwork_image.is_none());
    }

    /// Noise rather than a gradient: real cover art is photographic, and a
    /// smooth synthetic image compresses so well that re-encoding it would
    /// legitimately grow it.
    #[test]
    fn abandoned_previews_are_swept_and_current_ones_are_kept() {
        let temp = TempDir::new();
        let leftover = temp.0.join("Some Song.mp3");
        fs::write(&leftover, b"audio").unwrap();
        let nested = temp.0.join("nested");
        fs::create_dir(&nested).unwrap();

        // A long time-to-live spares everything, including a preview written a
        // moment ago by another running copy of the app.
        assert_eq!(sweep_abandoned(&temp.0, Duration::from_secs(86_400)), 0);
        assert!(leftover.is_file());

        assert_eq!(sweep_abandoned(&temp.0, Duration::ZERO), 1);
        assert!(!leftover.exists());
        assert!(nested.is_dir(), "directories are not swept");
    }

    #[test]
    fn sweeping_a_folder_that_is_not_there_is_not_an_error() {
        let temp = TempDir::new();
        assert_eq!(sweep_abandoned(&temp.0.join("missing"), Duration::ZERO), 0);
    }

    #[test]
    fn discover_covers_are_embedded_as_the_front_cover_and_read_back() {
        use lofty::file::FileType;
        use lofty::picture::MimeType;

        let temp = TempDir::new();
        let art = encoded_artwork(64, 64);
        let mp3 = temp.0.join("song.mp3");
        write_tagged_mp3(&mp3, b"2024");
        let wav = temp.0.join("song.wav");
        write_wav(&wav);
        for (path, kind) in [(&mp3, FileType::Mpeg), (&wav, FileType::Wav)] {
            let picture = cover_picture(&art).expect("PNG art is accepted");
            write_discover_tags(path, kind, "Song", "Artist", Some(picture)).unwrap();

            let tagged = lofty::read_from_path(path).unwrap();
            let picture = tagged
                .tags()
                .iter()
                .flat_map(|tag| tag.pictures())
                .next()
                .expect("a picture is embedded");
            assert_eq!(picture.pic_type(), PictureType::CoverFront);
            assert_eq!(picture.mime_type(), Some(&MimeType::Png));
            assert_eq!(picture.data(), &art[..]);
            assert_eq!(embedded_cover(path).as_deref(), Some(&art[..]));

            let track = read_track(path).unwrap();
            assert_eq!(
                (track.title.as_str(), track.artist.as_str()),
                ("Song", "Artist")
            );
            assert!(
                track.artwork_image.is_some(),
                "{kind:?} track shows its cover"
            );
            assert!(track.artwork.is_some());
        }
    }

    fn faked(path: &Path, title: &str) -> Track {
        let metadata = fs::metadata(path).unwrap();
        let mut track = read_track_with_added(path, metadata.modified().ok(), false).unwrap();
        track.title = title.into();
        track.rebuild_search_key();
        track
    }

    #[test]
    fn cached_scan_rereads_only_changed_files_and_drops_removed_ones() {
        let temp = TempDir::new();
        let kept = temp.0.join("kept.wav");
        let edited = temp.0.join("edited.wav");
        let removed = temp.0.join("removed.wav");
        for path in [&kept, &edited, &removed] {
            write_wav(path);
        }
        // A cache whose titles differ from the files shows which were re-read.
        let mut cache = LibraryCache::default();
        for path in [&kept, &edited, &removed] {
            cache.insert(&faked(path, "cached"), fs::metadata(path).unwrap().len());
        }

        // Grow one file, and delete another.
        let mut bytes = fs::read(&edited).unwrap();
        bytes.extend_from_slice(&[0; 64]);
        fs::write(&edited, bytes).unwrap();
        fs::remove_file(&removed).unwrap();

        let (result, fresh) = scan_folders(std::slice::from_ref(&temp.0), &cache);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let title_of = |name: &str| {
            result
                .tracks
                .iter()
                .find(|track| track.path.ends_with(name))
                .map(|track| track.title.clone())
        };
        assert_eq!(title_of("kept.wav").as_deref(), Some("cached"));
        assert_eq!(title_of("edited.wav").as_deref(), Some("edited"));
        assert_eq!(title_of("removed.wav"), None);
        assert_eq!(result.tracks.len(), 2);
        assert!(!fresh.same_as(&cache));
        assert_eq!(fresh.len(), 2);
        assert!(result.tracks.iter().all(|track| track.artwork.is_none()));
    }

    #[test]
    fn unchanged_library_leaves_the_cache_identical() {
        let temp = TempDir::new();
        write_wav(&temp.0.join("a.wav"));
        let (_, first) = scan_folders(std::slice::from_ref(&temp.0), &LibraryCache::default());
        let (again, second) = scan_folders(std::slice::from_ref(&temp.0), &first);
        assert_eq!(again.tracks.len(), 1);
        assert!(first.same_as(&second));
    }

    #[test]
    fn covers_load_after_the_scan_and_are_shared_across_an_album() {
        let temp = TempDir::new();
        let art = encoded_artwork(64, 64);
        let mut paths = Vec::new();
        for name in ["one.wav", "two.wav", "none.wav"] {
            let path = temp.0.join(name);
            write_wav(&path);
            if name != "none.wav" {
                let picture = cover_picture(&art).unwrap();
                write_discover_tags(&path, lofty::file::FileType::Wav, "T", "A", Some(picture))
                    .unwrap();
            }
            paths.push(path);
        }
        let (scanned, _) = scan_folders(std::slice::from_ref(&temp.0), &LibraryCache::default());
        assert!(scanned.tracks.iter().all(|track| track.artwork.is_none()));

        let mut loader = CoverLoader::default();
        let first = loader.load(&paths[..1]);
        let rest = loader.load(&paths[1..]);
        let (image_one, _) = first[0].as_ref().expect("cover loads");
        let (image_two, _) = rest[0].as_ref().expect("cover loads in a later batch");
        assert!(Arc::ptr_eq(image_one, image_two));
        assert!(rest[1].is_none());
    }

    #[test]
    fn songs_without_usable_art_are_tagged_without_a_cover() {
        assert!(cover_picture(b"<html>not an image</html>").is_none());
        assert!(cover_picture(&[]).is_none());
        let temp = TempDir::new();
        let mp3 = temp.0.join("plain.mp3");
        write_tagged_mp3(&mp3, b"2024");
        write_discover_tags(&mp3, lofty::file::FileType::Mpeg, "Song", "Artist", None).unwrap();
        assert!(embedded_cover(&mp3).is_none());
        let track = read_track(&mp3).unwrap();
        assert_eq!(track.title, "Song");
        assert!(track.artwork_image.is_none());
    }

    fn encoded_artwork(width: u32, height: u32) -> Arc<[u8]> {
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let source = image::RgbaImage::from_fn(width, height, |_, _| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let bytes = seed.to_le_bytes();
            image::Rgba([bytes[0], bytes[1], bytes[2], u8::MAX])
        });
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                source.as_raw(),
                width,
                height,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        Arc::from(bytes)
    }

    fn track_with_artwork(index: usize, artwork: Option<Arc<[u8]>>) -> Track {
        Track {
            path: PathBuf::from(format!("track{index}.mp3")),
            title: format!("Track {index}"),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            duration: Duration::from_secs(1),
            artwork,
            artwork_image: None,
            year: None,
            added: None,
            search_key: Track::build_search_key("", "", ""),
        }
    }

    #[test]
    fn heartbeat_source_is_silent_and_beats_every_stride() {
        let beats = Arc::new(AtomicU64::new(0));
        let mut heartbeat = Heartbeat {
            beats: beats.clone(),
            channels: 2,
            sample_rate: 48_000,
            samples: 0,
        };
        let stride = HEARTBEAT_STRIDE as usize;
        assert!((0..stride * 3).all(|_| heartbeat.next() == Some(0.0)));
        assert_eq!(beats.load(Ordering::Relaxed), 3);
        assert_eq!(heartbeat.total_duration(), None);
    }

    #[test]
    fn heartbeat_age_resets_whenever_the_count_moves() {
        let start = Instant::now();
        let mut watch = HeartbeatWatch::new(start);
        assert!(!watch.has_beaten());
        assert_eq!(
            watch.observe(0, start + Duration::from_secs(1)),
            Duration::from_secs(1)
        );
        assert_eq!(
            watch.observe(4, start + Duration::from_secs(2)),
            Duration::ZERO
        );
        assert!(watch.has_beaten());
        assert_eq!(
            watch.observe(4, start + Duration::from_secs(5)),
            Duration::from_secs(3)
        );
        // A UI stall is not a dead stream: the count moved in the meantime.
        assert_eq!(
            watch.observe(9, start + Duration::from_secs(30)),
            Duration::ZERO
        );
    }

    #[test]
    fn rebuild_on_error_stale_heartbeat_or_new_default_device() {
        let fresh = Duration::from_millis(200);
        assert!(!should_rebuild(false, fresh, true, false));
        assert!(should_rebuild(true, fresh, true, false));
        assert!(should_rebuild(false, fresh, true, true));
        assert!(should_rebuild(false, HEARTBEAT_TIMEOUT, true, false));
        assert!(!should_rebuild(
            false,
            HEARTBEAT_TIMEOUT - Duration::from_millis(1),
            true,
            false
        ));
        // A stream still starting up gets the longer grace period.
        assert!(!should_rebuild(false, HEARTBEAT_TIMEOUT, false, false));
        assert!(should_rebuild(false, HEARTBEAT_STARTUP_GRACE, false, false));
    }

    #[test]
    fn only_a_removed_device_or_a_broken_stream_settles() {
        // Removed: the default moved because the device in use is gone.
        assert_eq!(output_step(false, true, Some(false)), OutputStep::Settle);
        // Switched in system settings, or a new device plugged in: the old one
        // is still there, so playback follows.
        assert_eq!(output_step(false, true, Some(true)), OutputStep::Follow);
        // Unknown never counts as removed.
        assert_eq!(output_step(false, true, None), OutputStep::Follow);
        assert_eq!(output_step(false, false, None), OutputStep::Keep);
        for present in [None, Some(true), Some(false)] {
            assert_eq!(output_step(true, false, present), OutputStep::Settle);
        }
    }

    #[test]
    fn unplugging_pauses_in_place_and_nothing_resumes() {
        let temp = TempDir::new();
        let path = temp.0.join("tone.wav");
        write_wav(&path);
        let mut player = MediaPlayer::with_output(None);
        // A song loaded while the output is away must not start on another.
        player.load(&path).unwrap();
        player.seek(Duration::from_millis(400)).unwrap();
        player.play();
        // A dropout the device survives keeps playing.
        assert!(!player.pause_if_unplugged(Some(true)));
        assert!(!player.pause_if_unplugged(None));
        assert!(!player.is_paused());
        assert!(player.pause_if_unplugged(Some(false)));
        assert!(player.is_paused());
        assert_eq!(player.position(), Duration::from_millis(400));
        // Already paused stays paused, also when the device comes back.
        assert!(player.pause_if_unplugged(Some(false)));
        assert!(!player.pause_if_unplugged(Some(true)));
        assert!(player.is_paused());
    }

    #[test]
    fn throttle_allows_one_attempt_per_interval() {
        let start = Instant::now();
        let mut throttle = Throttle::new(OUTPUT_RETRY);
        assert!(throttle.ready(start));
        assert!(!throttle.ready(start));
        assert!(!throttle.ready(start + OUTPUT_RETRY - Duration::from_millis(1)));
        assert!(throttle.ready(start + OUTPUT_RETRY));
        assert!(!throttle.ready(start + OUTPUT_RETRY + Duration::from_millis(250)));
        // Polled every 250 ms for 15 s, it lets through one attempt per interval.
        let mut throttle = Throttle::new(OUTPUT_RETRY);
        let attempts = (0..60)
            .filter(|tick| throttle.ready(start + Duration::from_millis(250) * *tick))
            .count();
        assert_eq!(attempts, 10);
    }

    #[test]
    fn failed_opens_back_off_until_capped_and_reset_on_success() {
        let start = Instant::now();
        let mut throttle = Throttle::new(OUTPUT_RETRY);
        assert!(throttle.ready(start));
        throttle.back_off(OUTPUT_RETRY_MAX);
        assert!(!throttle.ready(start + OUTPUT_RETRY));
        assert!(throttle.ready(start + OUTPUT_RETRY * 2));
        for _ in 0..10 {
            throttle.back_off(OUTPUT_RETRY_MAX);
        }
        assert_eq!(throttle.interval, OUTPUT_RETRY_MAX);
        throttle.reset();
        assert_eq!(throttle.interval, OUTPUT_RETRY);
    }

    #[test]
    fn seeking_to_the_end_finishes_instead_of_restarting() {
        let temp = TempDir::new();
        let path = temp.0.join("tone.wav");
        write_wav(&path);
        let total = Duration::from_secs(1);
        for at in [total, total + Duration::from_millis(500)] {
            let (decoder, start) = decode_at(&path, at, Some(total)).unwrap();
            assert_eq!(start, at);
            if let Some(mut decoder) = decoder {
                assert_eq!(decoder.next(), None, "a seek to {at:?} restarted the track");
            }
        }
        let (decoder, start) = decode_at(&path, Duration::from_millis(400), Some(total)).unwrap();
        assert_eq!(start, Duration::from_millis(400));
        assert!(decoder.is_some());
    }

    #[test]
    fn position_adds_the_seek_start_and_stops_at_the_end() {
        let total = Some(Duration::from_secs(10));
        assert_eq!(
            playback_position(Duration::from_secs(4), Duration::from_secs(2), total),
            Duration::from_secs(6)
        );
        assert_eq!(
            playback_position(Duration::from_secs(9), Duration::from_secs(5), total),
            Duration::from_secs(10)
        );
        assert_eq!(
            playback_position(Duration::from_secs(3), Duration::from_secs(1), None),
            Duration::from_secs(4)
        );
    }

    #[test]
    fn without_an_output_playback_state_is_kept_for_when_one_appears() {
        let temp = TempDir::new();
        let path = temp.0.join("tone.wav");
        write_wav(&path);
        let mut player = MediaPlayer::with_output(None);
        assert!(!player.has_output());
        assert!(player.seek(Duration::from_millis(100)).is_err());
        player.load(&path).unwrap();
        player.set_volume(0.4);
        player.play();
        assert!(!player.is_paused());
        assert!(!player.is_finished());
        assert_eq!(player.duration(), Some(Duration::from_secs(1)));
        player.seek(Duration::from_millis(600)).unwrap();
        assert_eq!(player.position(), Duration::from_millis(600));
        player.skip_forward(Duration::from_secs(5)).unwrap();
        assert_eq!(player.position(), Duration::from_secs(1));
        player.skip_backward(Duration::from_millis(300)).unwrap();
        assert_eq!(player.position(), Duration::from_millis(700));
        player.set_volume(f32::NAN);
        assert_eq!(player.volume(), 0.4);
        player.stop();
        assert_eq!(player.position(), Duration::ZERO);
        assert!(player.is_paused());
    }
    /// The whole Discover download through yt-dlp, with `NOIR_TOOLS_DIR` set
    /// to a scratch folder: `cargo test live_discover -- --ignored --nocapture`.
    #[test]
    #[ignore = "uses the network and YouTube"]
    fn live_discover_download_saves_a_tagged_playable_file() {
        use crate::ytdlp::AudioFormat;
        assert!(std::env::var_os("NOIR_TOOLS_DIR").is_some());
        let folder =
            std::env::temp_dir().join(format!("noir-live-discover-{}", std::process::id()));
        let source = crate::api::Track {
            name: "Numb".into(),
            artist: "Linkin Park".into(),
            ..Default::default()
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        for (format, extension) in [(AudioFormat::Original, "m4a"), (AudioFormat::Mp3, "mp3")] {
            let started = std::time::Instant::now();
            let mut prepared = prepare_discover_audio(
                &source,
                format,
                true,
                None,
                Some(&folder),
                &cancel,
                &|_| {},
            )
            .unwrap();
            eprintln!(
                "{format:?}: {} in {:?}, {:?}",
                prepared.track.path.display(),
                started.elapsed(),
                prepared.track.duration
            );
            assert_eq!(prepared.track.path.extension().unwrap(), extension);
            assert_eq!(prepared.track.title, "Numb");
            assert!(prepared.track.duration > Duration::from_secs(120));
            assert!(embedded_cover(&prepared.track.path).is_some());
            prepared.keep();
        }
        let leftovers: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        eprintln!("{leftovers:?}");
        assert!(leftovers.iter().all(|n| !n.starts_with('.')));
        let _ = fs::remove_dir_all(&folder);
    }
}
