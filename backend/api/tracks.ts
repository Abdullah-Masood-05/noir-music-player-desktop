/**
 * GET /api/tracks          → Apple Music's top songs (US), else Deezer's chart
 * GET /api/tracks?q=<text> → Deezer track search
 *
 * Both are free and need no key. The answer keeps the shape every version of
 * the app already reads — `tracks.track[]` for the chart,
 * `results.trackmatches.track[]` for a search — trimmed to the fields the app
 * uses, so installed copies work without an update.
 */

import { fail, fetchJson, json } from "../lib/upstream.js";
import { searchQuery } from "../lib/validate.js";

/** Charts move slowly; a search for the same words keeps its answer for hours. */
const CHART_CACHE_SECONDS = 60 * 30;
const SEARCH_CACHE_SECONDS = 60 * 60 * 6;
const LIMIT = 30;
const TIMEOUT_MS = 15_000;

const CHART_URL = `https://rss.marketingtools.apple.com/api/v2/us/music/most-played/${LIMIT}/songs.json`;
const CHART_FALLBACK_URL = `https://api.deezer.com/chart/0/tracks?limit=${LIMIT}`;

type Song = { name: string; artist: string };

/** Older apps open this link for a song; it is a real page for most songs. */
function songPage({ name, artist }: Song): string {
  const part = (text: string) => encodeURIComponent(text).replace(/%20/g, "+");
  return `https://www.last.fm/music/${part(artist)}/_/${part(name)}`;
}

function text(value: unknown): string | null {
  return typeof value === "string" && value.trim() !== "" ? value.trim() : null;
}

/** Apple's feed: `feed.results[]` with `name` and `artistName`. */
function chartSongs(body: Record<string, unknown>): Song[] | null {
  const results = (body.feed as Record<string, unknown> | undefined)?.results;
  if (!Array.isArray(results)) {
    return null;
  }
  return results.flatMap((entry: Record<string, unknown>) => {
    const name = text(entry?.name);
    const artist = text(entry?.artistName);
    return name && artist ? [{ name, artist }] : [];
  });
}

/** Deezer's search: `data[]` with `title` and `artist.name`. */
function searchSongs(body: Record<string, unknown>): Song[] | null {
  if (!Array.isArray(body.data)) {
    return null;
  }
  return body.data.flatMap((entry: Record<string, unknown>) => {
    const name = text(entry?.title);
    const artist = text((entry?.artist as Record<string, unknown> | undefined)?.name);
    return name && artist ? [{ name, artist }] : [];
  });
}

/** The songs at `url`, or `null` when the service fails or answers oddly. */
async function load(
  url: string,
  read: (body: Record<string, unknown>) => Song[] | null,
): Promise<Song[] | null> {
  const upstream = await fetchJson(url, {}, TIMEOUT_MS);
  // Deezer reports its own errors, such as a rate limit, with a 200.
  if (!upstream.ok || upstream.status !== 200 || "error" in upstream.body) {
    return null;
  }
  const songs = read(upstream.body);
  return songs && songs.length > 0 ? songs : null;
}

export async function GET(request: Request): Promise<Response> {
  const raw = new URL(request.url).searchParams.get("q");
  const searching = raw !== null && raw.trim() !== "";
  const query = searching ? searchQuery(raw) : null;
  if (searching && query === null) {
    return fail(400, "That search is too long or contains characters it can't use.");
  }

  const songs =
    query === null
      ? ((await load(CHART_URL, chartSongs)) ?? (await load(CHART_FALLBACK_URL, searchSongs)))
      : await load(
          `https://api.deezer.com/search/track?${new URLSearchParams({
            q: query,
            limit: String(LIMIT),
          })}`,
          searchSongs,
        );
  if (songs === null || songs.length === 0) {
    return fail(502, "Couldn't load songs right now. Try again in a moment.");
  }

  if (query === null) {
    // The chart's artist is an object with a `name`, as Last.fm's was.
    const track = songs.map((song) => ({
      name: song.name,
      artist: { name: song.artist },
      url: songPage(song),
    }));
    return json({ tracks: { track } }, CHART_CACHE_SECONDS);
  }
  const track = songs.map((song) => ({
    name: song.name,
    artist: song.artist,
    url: songPage(song),
  }));
  return json({ results: { trackmatches: { track } } }, SEARCH_CACHE_SECONDS);
}
