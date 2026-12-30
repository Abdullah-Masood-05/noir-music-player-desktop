# Changelog

Release notes are scoped to the version in `Cargo.toml`. A section here does not establish that its artifacts have been built, tested or published.

## [2.7.4]

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> If Windows says it blocked the app to protect you, Smart App Control is on:
> open Windows Security → App & browser control → Smart App Control settings,
> choose Off, then run the installer again. See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for every fix: getting past SmartScreen, turning off Smart App Control,
> restoring a file Windows Security removed, and adding exclusions for Noir
> Player's folders.

Version 2.7.4 stops updates from bringing back shortcuts you changed, and suggests a VPN when a download is blocked.

### Improvements

- **Downloads**: When a download fails for a reason a different connection might
  get around, the message now suggests trying a VPN.
- **ARM Downloads**: Releases now include builds for Windows on ARM and Linux on
  ARM.

### Fixes

- **Shortcuts**: On Windows, updating with the setup no longer puts the desktop
  or Start menu shortcut back if you renamed, moved or deleted it.

## [2.7.3]

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> If Windows says it blocked the app to protect you, Smart App Control is on:
> open Windows Security → App & browser control → Smart App Control settings,
> choose Off, then run the installer again. See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for every fix: getting past SmartScreen, turning off Smart App Control,
> restoring a file Windows Security removed, and adding exclusions for Noir
> Player's folders.

Version 2.7.3 adds control from your headphones and media keys, and pauses when your headphones disconnect.

### Improvements

- **Headphone Buttons and Media Keys**: Play, pause and skip from Bluetooth or
  wired headphones, keyboard media keys and your system's own media controls,
  even while Noir Player is minimised. Some computers don't pass on the button
  of headphones plugged into the audio jack.
- **Now Playing**: Your system's media controls show the song, artist and cover.
- **Pause on Disconnect**: On Windows and macOS, the song pauses when the
  headphones you're listening on are unplugged or switched off, instead of
  moving to the speakers. Press Play to carry on from the same spot. Some
  computers can't tell when the audio jack is unplugged.

## [2.7.2]

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> If Windows says it blocked the app to protect you, Smart App Control is on:
> open Windows Security → App & browser control → Smart App Control settings,
> choose Off, then run the installer again. See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for every fix: getting past SmartScreen, turning off Smart App Control,
> restoring a file Windows Security removed, and adding exclusions for Noir
> Player's folders.

Version 2.7.2 gives the menus a new look, adds sorting by recently played, and is clearer when YouTube refuses your connection.

### Improvements

- **New Menus**: The Library filter and sort menus, the song menu and the
  playlist list in "Add to playlist" share one look in the app's red-tinted
  colours, with an icon on every row. The current choice is red with a check
  mark, and removing a song from a playlist is set apart from the rest.
- **Folder Filter**: Each folder shows how many songs it holds, and long folder
  names no longer push the count out of view. Folders with the same name show
  where each one is.
- **Escape Closes Menus**: Escape now closes the Library filter and sort menus.
- **Sort by Recently Played**: Songs you played last come first, followed by the
  rest in title order. "A to Z" and "Z to A" are now "Title (A–Z)" and
  "Title (Z–A)", and "Recently Added" is now "Date Added".

### Fixes

- **When YouTube Refuses Your Connection**: Discover now says so in plain
  words and suggests what to try, without the technical text. It no longer
  tries other uploads or searches again after a refusal, and waits a minute
  before asking YouTube again. Songs already on your computer still play.
- **Garbled Characters on Windows**: Apostrophes, accents and non-Latin names
  reported by the downloader now come through correctly.

## [2.7.1]

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> If Windows says it blocked the app to protect you, Smart App Control is on:
> open Windows Security → App & browser control → Smart App Control settings,
> choose Off, then run the installer again. See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for every fix: getting past SmartScreen, turning off Smart App Control,
> restoring a file Windows Security removed, and adding exclusions for Noir
> Player's folders.

Version 2.7.1 lets you cancel a Discover song from its row, and gives buttons and search a new look.

### Improvements

- **Cancel in Discover**: A song that is loading or downloading now has a
  Cancel button on its row. Cancelling stops the work, clears the unfinished
  files and leaves whatever you're playing alone.
- **New Buttons**: Discover's buttons are now rounded pills with icons, and
  Play fills red. In a narrow window they shrink to icons. Buttons for
  playlists and error messages match.
- **Search and Filters**: The Library toolbar and the other page search boxes
  are now rounded to match the buttons, with a red edge while you type. The
  folder filter and sort menus have icons, the filter stays highlighted while
  a folder is chosen, and in a narrow window the toolbar rearranges to fit.

## [2.7.0]

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> If Windows says it blocked the app to protect you, Smart App Control is on:
> open Windows Security → App & browser control → Smart App Control settings,
> choose Off, then run the installer again. See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for every fix: getting past SmartScreen, turning off Smart App Control,
> restoring a file Windows Security removed, and adding exclusions for Noir
> Player's folders.

Version 2.7.0 adds synced lyrics that find themselves and smoother scrolling in song lists.

### Highlights & New Features

- **Synced Lyrics**: The lyrics panel on the Now Playing page finds lyrics
  for the song you're playing and follows along. The current line is
  highlighted and the panel scrolls to keep it in view. Click a line to jump
  to it, or scroll away and it waits a few seconds before following again.
- **Where Lyrics Come From**: A `.lrc` or `.txt` file next to the song comes
  first, then the lyrics saved in the file's tags, then LRCLIB and YouTube
  Music. The panel says which one it used. Lyrics you've found are kept on
  your computer, so they show up instantly the next time.
- **Fix the Timing**: Lyrics that run early or late can be moved half a second
  at a time. Noir Player remembers the adjustment for that song.
- **Search Again**: If the lyrics are for the wrong song, or missing, search
  LRCLIB yourself, pick the right entry, and Noir Player keeps your choice. You
  can also mark a song as having no lyrics.
- **Online Lyrics Setting**: **Settings > Playback > Online Lyrics** turns the
  lookup on LRCLIB and YouTube Music off. It sends the song's title, artist, album
  (when it has one) and duration, and nothing else. Lyrics beside the file and in its tags are
  always read.
- **Better Matching**: Titles like "03 - Artist - Song (Official Video).mp3"
  are tidied before searching.

### Improvements

- **Smoother Scrolling in Long Lists**: The mouse wheel now eases through
  Favorites, Recently Played, All Songs, playlists and the Up Next queue the
  same way it does everywhere else, instead of jumping a notch at a time.
- **Scrollable Recently Played Shelf**: The Home shelf now holds your last 20
  songs. Scroll the mouse wheel over it to move through them, and a trackpad
  swipe works too. At either end the wheel carries on scrolling the page.

## [2.6.2]

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> If Windows says it blocked the app to protect you, Smart App Control is on:
> open Windows Security → App & browser control → Smart App Control settings,
> choose Off, then run the installer again. See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for every fix: getting past SmartScreen, turning off Smart App Control,
> restoring a file Windows Security removed, and adding exclusions for Noir
> Player's folders.

Version 2.6.2 gives the window a title bar that matches the app.

### Improvements

- **Matching Title Bar on Windows 11**: The bar at the top of the window is a
  deep red that blends with the app instead of Windows' grey, and a soft light
  tint in the light theme. It changes along with the theme. Older versions of
  Windows keep their usual title bar.
- **Trending and Search Work Again**: Trending now shows Apple Music's top
  songs, and search uses Deezer when YouTube Music can't be reached. Both are
  free and need nothing set up. This also fixed Discover in earlier versions
  without an update.

## [2.6.1]

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> If Windows says it blocked the app to protect you, Smart App Control is on:
> open Windows Security → App & browser control → Smart App Control settings,
> choose Off, then run the installer again. See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for every fix: getting past SmartScreen, turning off Smart App Control,
> restoring a file Windows Security removed, and adding exclusions for Noir
> Player's folders.

Version 2.6.1 fixes clearing a Discover search.

### Fixes

- **Clearing Search Shows Trending Again**: Pressing ✕ in the Discover search
  box, or deleting the text, brings back the trending songs, as when you first
  open Discover. Before, the old search results stayed on screen.
- The message shown while searching no longer mentions Last.fm, since search
  now uses YouTube Music.

## [2.6.0]

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> If Windows says it blocked the app to protect you, Smart App Control is on:
> open Windows Security → App & browser control → Smart App Control settings,
> choose Off, then run the installer again. See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for every fix: getting past SmartScreen, turning off Smart App Control,
> restoring a file Windows Security removed, and adding exclusions for Noir
> Player's folders.

Version 2.6.0 makes Discover search find the songs you mean.

### Improvements

- **Search Like YouTube Music**: Discover search now lists songs in the order
  YouTube Music ranks them, so the popular song comes first. Searching
  "enemy" puts Imagine Dragons at the top.
- **Faster Play and Download From Search**: A song you pick from search plays
  and downloads that exact song, without searching for it a second time.
- **Song Covers in Search**: Search results show each song's cover, and
  **Open on YouTube** takes you to the song.
- Trending still comes from Last.fm, and search uses Last.fm when YouTube
  Music can't be reached.

## [2.5.1]

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> If Windows says it blocked the app to protect you, Smart App Control is on:
> open Windows Security → App & browser control → Smart App Control settings,
> choose Off, then run the installer again. See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for every fix: getting past SmartScreen, turning off Smart App Control,
> restoring a file Windows Security removed, and adding exclusions for Noir
> Player's folders.

Version 2.5.1 makes Noir Player open faster.

### Improvements

- **Faster Start**: Your library shows up as soon as the window opens. Noir
  Player remembers your songs between launches and only re-reads the files
  that changed. The first launch after updating builds this list once.
- **Covers Load Behind the Scenes**: The song list no longer waits for every
  cover. Covers fill in right after, starting with the songs at the top.

## [2.5.0]

Version 2.5.0 finds and downloads Discover songs right on your computer.

### Improvements

- **More Reliable Discover Downloads**: Finding and downloading a song happens
  on your computer, so it works more steadily and has no daily limits. The
  first time, Noir Player fetches the small helper it needs and keeps it up to
  date.
- **Official Audio First**: Discover looks on YouTube Music first, so you get
  the song's official audio.
- **Original Quality, or MP3**: Songs are saved as M4A in their original
  quality. Settings, then Discover lets you choose MP3 instead for older players
  and car stereos.
- **Covers and Tags Inside the File**: Every download carries its title,
  artist and cover art.
- **Plain-Language Messages**: When a song can't be downloaded, Discover says
  what happened in everyday words.

### If Windows Blocks Noir Player

> [!CAUTION]
> **Windows may stop Noir Player from running.** Noir Player isn't
> code-signed, so SmartScreen or Smart App Control can block the installer,
> and Windows Security can delete the app or the yt-dlp helper Discover needs.
> See
> [If Windows blocks Noir Player](https://github.com/Abdullah-Masood-05/noir-music-player-desktop#if-windows-blocks-noir-player)
> for how to get past SmartScreen, turn off Smart App Control, restore a file
> Windows Security removed, and add exclusions for Noir Player's folders.

## [2.4.4]

Version 2.4.4 keeps Discover covers with your songs and makes the keyboard
shortcuts work right away.

### Improvements

- **Covers Stay With Discover Songs**: A song you play from Discover shows its
  cover in the player bar and the full player, and a song you download keeps
  its cover inside the file, so it shows in your library and in other apps.
- **The Noir Player Logo in the Sidebar**: The sidebar shows the Noir Player
  logo.

### Fixes

- **Shortcuts Work After Clicking a Button**: Space and the arrow keys control
  playback straight after you click Play in Discover, without opening the
  full player first.
- **Typing in Settings Search**: The search box in Settings takes typing.

## [2.4.3]

Version 2.4.3 keeps the music playing when you unplug headphones and shows
covers in Discover.

### Fixes

- **Sound Follows Your Headphones**: Unplugging headphones or a hands-free
  headset, or switching the output device, moves playback to the speakers or
  the new device within a couple of seconds. The song carries on from the same
  spot with the same volume and equalizer. If no output device is available,
  Noir Player says so and starts playing again as soon as one appears.
- **No More Freezes After Losing a Device**: Seeking or skipping right after an
  output device disappears no longer freezes the window.

### Improvements

- **Covers in Discover**: Discover songs show their album covers.
- **Crash Reports**: If Noir Player ever crashes, it writes the details to
  `crash.log` in `%LOCALAPPDATA%
oir-player`, so the problem can be found.

## [2.4.2]

Version 2.4.2 keeps long playlists and the queue smooth, and makes the
scrollbar easier to reach.

### Improvements

- **Long Playlists and Queues Stay Smooth**: The playlist page and the Up Next
  queue only draw the songs you can see, like the main song lists, so a
  playlist or queue with thousands of songs scrolls without stalling.
- **Scrollbars Appear When You Point at Them**: Moving the mouse over the edge
  of a list shows its scrollbar again after it fades out, so you can grab it
  without scrolling first.

### Fixes

- **Escape Closes the Update Dialog First**: With the update dialog open over
  Settings, Escape closes the dialog before Settings.

## [2.4.1]

Version 2.4.1 is a small maintenance release with no changes to how Noir
Player works. It installs over 2.4.0 without an administrator prompt,
whichever installer you used.

## [2.4.0]

Version 2.4.0 installs updates on Windows without administrator prompts.

### Which Windows Download?

- **`setup.exe` for almost everyone**: it installs Noir Player for your
  account only, without an administrator prompt.
- **`.msi` for shared PCs**: it installs for every account on the PC, in
  Program Files, so Windows asks for administrator permission once, when you
  install it.
- Either way, updates install without an administrator prompt. Your library,
  playlists and settings are kept apart from the app, so switching between
  the two keeps them.

### Highlights & New Features

- **Updates Without Administrator Prompts**: Updates install just for you,
  whichever installer you used, with no administrator prompt and no question
  first. On an all-users copy, the update goes into your user folder, and the
  Start menu entry you already use opens the newer copy. The copy in Program
  Files stays as it is, so other accounts on the PC keep working.
- **Update for All Users, If You Want It**: To upgrade the copy in Program
  Files for everyone instead, turn on **Update for all users (needs
  administrator approval)** in Settings. Windows then asks for administrator
  approval on each update.
- **See How Noir Player Is Installed**: Settings shows whether this copy is
  installed just for you or for all users.

### Fixes

- **The Update Dialog Stays Open**: The update dialog closes only with its
  own buttons. Clicking outside it does nothing, and Escape doesn't hide a
  download that is in progress; use **Cancel** to stop it.
- **Dialogs Block the Song List Behind Them**: With Settings, the Equalizer,
  the update dialog or a song's menu open, moving the mouse over the dimmed
  background doesn't light up the songs underneath.

## [2.3.3]

Version 2.3.3 gives the repeat button three modes.

### Fixes

- **Repeat Off, All and One**: The repeat button cycles through three modes.
  With repeat off, playback stops when the song ends. Repeat all plays the
  next song and starts the queue over after the last one. Repeat one, shown
  with a "1" on the button, plays the same song again and again. Next and
  Previous still change songs in every mode.

## [2.3.2]

Version 2.3.2 makes Noir Player start on more Windows PCs.

### Fixes

- **Starts Without the Visual C++ Redistributable**: Noir Player now starts on
  Windows PCs that don't have the Microsoft Visual C++ Redistributable
  installed. Previously some of them showed "VCRUNTIME140.dll was not found".
  There is nothing extra to install.

## [2.3.1]

Version 2.3.1 remembers your shuffle and repeat settings.

### Fixes

- **Shuffle and Repeat Are Remembered**: Shuffle and Repeat stay the way you
  left them when you close and reopen Noir Player. Both start off.

## [2.3.0]

Version 2.3.0 makes the miniplayer and the player screen easier to control.

### Highlights & New Features

- **Click the Miniplayer to Open the Player**: Click anywhere on the bar along
  the bottom of the window to open the full player screen. Its buttons, the
  waveforms and the sliders keep doing their own jobs.
- **Draggable Progress and Volume Bars**: Drag the progress bar and the volume
  bar on both the miniplayer and the player screen, and keep dragging even
  when the pointer leaves the bar. Volume changes as you drag; the song jumps
  to the new position when you let go.
- **Escape Returns Home**: Press Escape on the player screen to go back to
  your library. Open menus and dialogs still close first.

## [2.2.1]

Version 2.2.1 fixes how the updater compares versions and installs updates on Linux.

### Fixes

- **Release Candidates**: The updater ignored suffixes such as `-rc1`, so a
  release candidate and its final release looked like the same version and
  the final release was never offered. Versions now follow semver ordering:
  a release candidate comes before its release, and build metadata is
  ignored.
- **Linux Updates Install Themselves**: The updater used to open the
  downloaded package and leave the rest to you. It now installs it with your
  package manager (`apt-get`, `dnf` or `pacman`) after asking for your
  password, then reopens Noir Player. AppImage, Flatpak and Snap copies,
  which update through their own channels, still open the package and say
  why.
- **Quiet Background Checks**: A failed update check at launch no longer
  shows an error in Settings. Only a check you start with Check Now reports
  failures.

## [2.2.0]

### Discover Through Noir Player's Server

Version 2.2.0 gives Discover a server of its own and lets you bring your own
API keys.

### Highlights & New Features

- **Noir Player's Server**: Trending, search and song lookups in Discover are
  served by Noir Player's own server. Searches other people have already made
  come back from its cache, so they are quick.
- **Your Own API Keys**: Settings has a Discover section where you can enter a
  Last.fm, YouTube Data API or RapidAPI key of your own. Any service you give a
  key is called directly, on your own quota; the rest go through Noir Player's
  server. Keys are masked, with a button to show them.

## [2.1.2]

### Fixes

- **Single Instance**: Opening the app from a shortcut while it was already
  running used to open a second window onto the same library, fighting the
  first one for the audio device. The running instance is now brought to
  the foreground instead, and restored if it was minimized.
- **Update Notifier**: Fixed release highlights box collapsing to zero height
  in the update modal and improved release notes formatting.
- **Windows CI Tests**: Fixed flaky installer preference test on Windows runners.

## [2.1.1]

### Performance: Artwork Memory and Scan Speed

Version 2.1.1 fixes memory that grew as you played and never came back
down, and puts library scanning on every core. No part of the interface
changes.

### Highlights & New Features

- **Artwork No Longer Accumulates**: Memory grew by roughly a megabyte for
  every song played whose cover had not been shown before, and stayed there.
  Cover art was handed to the renderer still encoded, which decodes it into
  a cache that is never emptied — so every cover ever drawn stayed in memory
  uncompressed, at whatever size it happened to be embedded at. Nothing in
  the interface draws a cover larger than the 276px now-playing artwork, so
  none of that size was ever used. Covers are now decoded and scaled once
  when the library is scanned, and the large one behind Now Playing is built
  a single track at a time and released when the song changes. An 84-track
  library that could reach 33MB of artwork now holds 3MB and stays there.
- **Scanning Uses Every Core**: Reading tags and preparing covers is
  per-file work that ran on one thread. It now runs on all of them, taking
  work from a shared queue so one large file cannot hold up the rest.
  Scanning an 84-track library went from 5.6 seconds to 1.2 on sixteen
  cores. Covers are prepared once per album rather than once per track.

### Fixes

- A rescan left the graphics memory for the previous library's covers
  allocated. Those are now released once the new library is in place.
- Cover art small enough to already fit was re-encoded larger than it
  arrived. The smaller of the two is now kept.
- Cover art with transparency is no longer flattened onto black, and cover
  art carrying an orientation tag is no longer drawn on its side.

## [2.1.0]

### Performance: Large Libraries and Idle CPU

Version 2.1.0 is a performance pass through the render and audio paths. It
changes no user-facing feature except that song lists in large libraries now
scroll without building rows off screen; everything else is the same
interface running with less work behind it.

### Highlights & New Features

- **Virtualized Song Lists**: All Songs, Favourites, Recently Played, search
  results and an album or artist's detail page now build only the rows the
  viewport can show, instead of every row in the list on every render. A
  50,000-song library previously built 50,000 rows per frame regardless of
  how many were visible. The library home page keeps its greeting and shelf
  as a single scrolling document with a 200-row preview, since virtualizing a
  mix of hero, shelf and list content is not practical; "See all" opens the
  full, virtualized list.
- **Idle CPU**: The app used to re-render four times a second whether or not
  anything had changed. It now does that only while something is actually
  playing, downloading or updating.
- **Cached Artwork and Search Keys**: Each track now carries a decoded image
  and a lowercased search key built once when the library is scanned, rather
  than rebuilding both on every frame and every keystroke.
- **Lock-Free Equalizer**: The audio thread no longer takes a lock to read
  the equalizer's gains on every sample. Settings publish through a
  generation counter instead, removing a wait from the audio callback that
  could, in principle, cause an audible dropout.
- **Faster Scans**: Multi-folder scans reuse the file stat the scan already
  did, reserve their result buffers once, and share one copy of artwork
  bytes across every track from the same album instead of duplicating it per
  track.

### Fixes

- Favourite, playlist and queue lookups scanned the whole library per lookup;
  they now go through an index built once per change.
- The virtualized lists now keep their scroll position and draw the same
  scrollbar as every other list in the app.

### Downloads

- Windows (x64 MSI): `noir-player-2.1.0-windows-x64.msi`
- Windows (x64 Setup): `noir-player-2.1.0-windows-x64-setup.exe`
- macOS (Apple Silicon): `noir-player-2.1.0-macos-arm64.dmg`
- Linux (Debian & Ubuntu): `noir-player-2.1.0-linux-x64.deb`
- Linux (Fedora & RHEL): `noir-player-2.1.0-linux-x64.rpm`
- Linux (Arch): `noir-player-2.1.0-linux-x64.pkg.tar.zst`
- Verify any asset with the matching `.sha256` file or `SHA256SUMS`

## [2.0.3]

### Clearing the Play History

Version 2.0.3 lets you forget what you have played.

### Highlights & New Features

- **Clear History**: A "Clear history" action sits beside the Recently Played
  heading, both on the shelf on the library home and on the Recently Played
  page itself. It drops the saved list of played songs; the songs, favourites
  and playlists are untouched.

### Fixes

- "Resume on Startup" did nothing. The preference was saved and read back by
  the settings row, but nothing acted on it. The song played most recently is
  now re-opened and queued, paused at the start, once the library has been
  scanned and only when nothing else is already playing.

### Downloads

- Windows (x64 MSI): `noir-player-2.0.3-windows-x64.msi`
- Windows (x64 Setup): `noir-player-2.0.3-windows-x64-setup.exe`
- macOS (Apple Silicon): `noir-player-2.0.3-macos-arm64.dmg`
- Linux (Debian & Ubuntu): `noir-player-2.0.3-linux-x64.deb`
- Linux (Fedora & RHEL): `noir-player-2.0.3-linux-x64.rpm`
- Linux (Arch): `noir-player-2.0.3-linux-x64.pkg.tar.zst`
- Verify any asset with the matching `.sha256` file or `SHA256SUMS`

## [2.0.2]

### A Waveform That Follows the Music

Version 2.0.2 makes the waveform strips move with what is playing, and
fixes the Linux package so it installs on Fedora.

### Highlights & New Features

- **Animated Waveform**: The strips in the greeting banner, the player bar,
  the now playing page and the playing row now ripple on a shared clock, so
  every strip in the window moves together.
- **Audio Reactive Bars**: The audio path carries a peak meter that the bars
  read each frame, so they rise and fall with the track rather than holding a
  fixed shape. A paused player draws a still waveform and schedules no frames,
  and the animation honours the system reduce motion setting.
- **Discover Works Out of the Box**: Release builds carry the service keys, so
  Discover searches and downloads without an `.env` beside the application. A
  key set in the environment still takes precedence. Keys compiled into a
  published binary can be read by anyone who has it.

### Fixes

- The RPM listed Arch package names, so installing it on Fedora failed with
  "nothing provides wayland". Its libraries are now required by soname, which
  every RPM distribution advertises.
- The macOS application had no icon. The logo is 700x688, which matches none
  of the sizes an icns accepts, so the bundler packed no icon and the check
  skipped itself because it only ran when an icon was declared. The icon set
  is now built at the sizes icns takes, and a bundle without an icon fails the
  release instead of shipping.

### Downloads

- Windows (x64 MSI): `noir-player-2.0.2-windows-x64.msi`
- Windows (x64 Setup): `noir-player-2.0.2-windows-x64-setup.exe`
- macOS (Apple Silicon): `noir-player-2.0.2-macos-arm64.dmg`
- Linux (Debian & Ubuntu): `noir-player-2.0.2-linux-x64.deb`
- Linux (Fedora & RHEL): `noir-player-2.0.2-linux-x64.rpm`
- Linux (Arch): `noir-player-2.0.2-linux-x64.pkg.tar.zst`
- Verify any asset with the matching `.sha256` file or `SHA256SUMS`

## [2.0.1]

### Updates Installed From Inside the App

Version 2.0.1 finishes the update flow. Where earlier builds detected a new
release and sent you to GitHub, the app now downloads the installer for your
platform, verifies it, and installs it on restart.

### Highlights & New Features

- **Download and Install In App**: The update dialog downloads the installer
  for the running platform with a progress bar and a cancel action, then
  offers "Restart and install". Windows and macOS install and reopen on their
  own; Linux packages need root, so the verified download is handed to the
  system package installer.
- **Checksum Verification**: Every download is checked against the SHA256 the
  release publishes, and a file whose digest does not match is deleted rather
  than run.
- **Matches How the App Was Installed**: On Windows a per machine install in
  Program Files is upgraded by Windows Installer, while a per user install
  takes the NSIS setup. Earlier builds always took the setup, which placed a
  second copy elsewhere and left the shortcut opening the old version.
- **Install Log**: The installer's exit code is written beside the download,
  so a failed install leaves a trace instead of quietly reopening the old
  build.

### Fixes

- The installer is launched with a plain absolute path. The extended-length
  `\\?\` form that `canonicalize` produces cannot be parsed by `cmd`, so the
  installer never started and the app simply reopened at its old version.
- The install helper runs with a hidden console instead of detached, because
  `start` needs a console to hand the installer to.
- A build running from the cargo target directory does not install at all,
  and says so. Installing there registered the build directory as the app's
  install location, which a later MSI then inherited through the registry key
  the NSIS installer writes, putting a second install in the build folder.
- Windows Installer is told where the app lives instead of reading that
  registry key, so an upgrade stays in the directory the app runs from.
- On macOS the replacement bundle is staged and swapped in only after the copy
  succeeds, so a failed update can no longer leave no app at all.
- The greeting card uses a smaller corner radius, and the media and sort
  pickers take the search field's background and border so the header reads as
  one row of controls. Opening a picker slides its panel down.

### Downloads

- Windows (x64 MSI): `noir-player-2.0.1-windows-x64.msi`
- Windows (x64 Setup): `noir-player-2.0.1-windows-x64-setup.exe`
- macOS (Apple Silicon): `noir-player-2.0.1-macos-arm64.dmg`
- Linux (Debian & Ubuntu): `noir-player-2.0.1-linux-x64.deb`
- Linux (Fedora & RHEL): `noir-player-2.0.1-linux-x64.rpm`
- Linux (Arch): `noir-player-2.0.1-linux-x64.pkg.tar.zst`
- Verify any asset with the matching `.sha256` file or `SHA256SUMS`

## [2.0.0]

### Desktop Shell, Letter-Grouped Songs, Up Next Queue & Now Playing Page

Version 2.0.0 is a major milestone release that completely transforms Noir Player into a modern, 3-column desktop music experience with alphabetical letter headings, an Up Next queue rail, a persistent full-width transport bar, a dedicated full-window Now Playing screen with dual waveforms, and embedded lyrics support.

### Highlights & New Features

- **3-Column Desktop Layout**:
  - **Left Navigation Rail**: Quick access to Library, Favorites, Albums, Artists, Folders, Playlists, Discover, Recently Played, and Settings pinned at the bottom.
  - **Center Main View**: Expansive content view with dynamic greeting hero banner, statistics (songs, albums, artists), recently played shelf, and rich song tables.
  - **Right "Up Next" Queue Rail**: Dockable queue rail displaying upcoming songs with remove and clear actions, smoothly collapsible to a slim reopen strip.
  - **Bottom Transport Bar**: Full-width persistent player bar with large artwork, track metadata, interactive click-to-seek scrubber with elapsed/remaining times, volume slider, and toggles for lyrics, equalizer, and queue.
- **Alphabetical Song Grouping & Letter Headings**:
  - Songs are sorted A to Z by default, grouped under small letter section headings (`#`, `A`–`Z`) with track counts for each section.
  - Titles starting with digits or symbols are neatly filed under a leading `#` section.
  - Comprehensive sort picker supporting: A to Z, Z to A, Artist, Album, Duration, and Recently Added (based on file modified time).
  - Media folder picker in the header to filter songs by individual scan folders.
- **Full-Window "Now Playing" Page**:
  - Centered high-resolution album artwork between two dynamic crimson audio waveforms.
  - Quick 5-second skip backward (`-5s`) and forward (`+5s`) controls.
  - Embedded lyrics panel read directly from file tags on demand.
  - Floating "Up Next" preview card and bottom action bar with liked, queue, lyrics, equalizer, and song menu buttons.
- **Recently Played Shelf**:
  - Horizontal shelf of recently played tracks with artwork cards and a "See all" shortcut that opens the full history page.
  - Play history persists across application restarts in `playlists.json`.
- **Enhanced Media Metadata**:
  - Scanner now extracts release year tags and file modification times.
  - Song table displays "Artist • Album (Year)" and duration.
- **Upgraded Playlists & Discover**:
  - Both pages adopt the modern desktop header shell and consistent styling.
  - Playlists reuse the sorted song table with alphabetical letter headings.

### Downloads

- Windows (x64 MSI): `noir-player-2.0.0-windows-x64.msi`
- Windows (x64 Setup): `noir-player-2.0.0-windows-x64-setup.exe`
- macOS (Apple Silicon): `noir-player-2.0.0-macos-arm64.dmg`
- Linux (Debian & Ubuntu): `noir-player-2.0.0-linux-x64.deb`
- Linux (Fedora & RHEL): `noir-player-2.0.0-linux-x64.rpm`
- Linux (Arch): `noir-player-2.0.0-linux-x64.pkg.tar.zst`
- Verify any asset with the matching `.sha256` file or `SHA256SUMS`

## [1.2.1]

### Automatic & Manual Update Checks, Settings Toggle & Update Modal

Version 1.2.1 introduces automatic update checking on application launch, a configurable toggle and manual check action in Settings, and an in-app Update Modal dialog for notifying users of new releases.

### Highlights & New Features

- **Automatic Update Checking on Launch**: Automatically queries GitHub Releases in the background 3 seconds after startup without blocking the UI or audio playback.
- **Configurable Settings Toggle**: Users can enable or disable automatic update checks at any time under Settings > About (and All). The preference is persisted in `playlists.json`.
- **Manual "Check Now" Action**: Added a Software Update row in Settings showing real-time status (Up to date, Checking, Update Available, or Error) with a manual "Check Now" button.
- **In-App Update Modal**: When a newer version is detected, a dialog presents the new version and its release highlights, with "Download update" and "Later" buttons.
- **Download, Verify and Install in the App**: The update dialog downloads the installer for the running platform with a progress bar, checks it against the SHA256 published with the release, and deletes it if the digest does not match. "Restart and install" then hands the verified file to a helper that waits for the app to close, installs it and starts the new build. On Windows that is the NSIS setup run silently or the MSI through msiexec; on macOS the app bundle is replaced from the disk image; Linux packages need root, so the download is passed to the system package installer.
- **Semver Release Detection**: Intelligent semantic version parsing and comparison ignoring pre-release metadata and tags.

### Downloads

- Windows (x64 MSI): `noir-player-1.2.1-windows-x64.msi`
- Windows (x64 Setup): `noir-player-1.2.1-windows-x64-setup.exe`
- macOS (Apple Silicon): `noir-player-1.2.1-macos-arm64.dmg`
- Linux (Debian & Ubuntu): `noir-player-1.2.1-linux-x64.deb`
- Linux (Fedora & RHEL): `noir-player-1.2.1-linux-x64.rpm`
- Linux (Arch): `noir-player-1.2.1-linux-x64.pkg.tar.zst`
- Verify any asset with the matching `.sha256` file or `SHA256SUMS`

## [1.2.0]

### Multi-folder Library, Equalizer, Light Theme & Installers

Version 1.2.0 brings major enhancements across audio, library organization, themes, user controls, and distribution packaging.

### Highlights & New Features

- **Multi-Folder Library Management**: Add and manage multiple folders to scan for music. Automatically scans all configured folders recursively and consolidates them into a unified, deduplicated library.
- **Configurable Download Folder**: Choose custom storage locations for discovered songs downloaded from Last.fm / YouTube services, with sensible default fallbacks.
- **5-Band Graphic Equalizer**: Built-in 5-band audio equalizer with custom gain controls and presets (Flat, Bass Boost, Treble Boost, Vocal Boost, Rock, Electronic). Accessible via `Ctrl+E` or header quick action.
- **Adaptive Red & White Light Theme**: Introduced a light theme matching the mobile NoirPlayer app with elegant white cards, clean `#FAFAFA` background, `#1A1A1A` charcoal typography, and crimson accents.
- **Vibrant Dark Theme Top Glow**: Restored the rich red aura wash at the top of Library, Discover, Playlists, and Player screens.
- **Global Keyboard Shortcuts & In-App Sound Control**:
  - `P` or `Space` — Play / Pause current track
  - `Left Arrow` / `Right Arrow` — Seek backward / forward by configured interval (default 10s)
  - `Shift + Left Arrow` / `Shift + Right Arrow` — Previous / Next track
  - `Up Arrow` / `Down Arrow` — Increase / decrease volume (±5%) with real-time in-app sound HUD indicator
  - `Ctrl+,` (`Cmd+,`) — Open / close Settings modal
  - `Ctrl+E` (`Cmd+E`) — Open / close 5-Band Graphic Equalizer
  - `Escape` — Dismiss open dialogs and overlays
- **Fluid Modal Transitions & Scroll Isolation**: Smooth backdrop and dialog animations with scroll wheel containment preventing background songs from scrolling behind open modals.
- **Rich Settings & About View**: Integrated quick category navigation, customizable seek intervals, theme switching, download and folder pickers, and app version details.
- **Robust Storage & Backward Compatibility**: Removed strict unknown-field constraints on `playlists.json` to allow seamless forward and backward schema evolution across updates.
- **Windows Installers**: Added WiX MSI (`noir-player-1.2.0-windows-x64.msi`) and NSIS setup (`noir-player-1.2.0-windows-x64-setup.exe`) generation support via `cargo installer`.

### Downloads

- Windows (x64 MSI): `noir-player-1.2.0-windows-x64.msi`
- Windows (x64 Setup): `noir-player-1.2.0-windows-x64-setup.exe`
- macOS (Apple Silicon): `noir-player-1.2.0-macos-arm64.dmg`
- Linux (Debian & Ubuntu): `noir-player-1.2.0-linux-x64.deb`
- Linux (Fedora & RHEL): `noir-player-1.2.0-linux-x64.rpm`
- Linux (Arch): `noir-player-1.2.0-linux-x64.pkg.tar.zst`
- Verify any asset with the matching `.sha256` file or `SHA256SUMS`

## [1.1.3]

### First desktop release

This is the first documented desktop release. Version 1.1.3 follows the current Cargo manifest; no earlier desktop release history is asserted.

### Downloads

- Windows (x86_64): `noir-player-1.1.3-windows-x64.zip`, containing `noir_player.exe`
- macOS (Apple Silicon): `noir-player-1.1.3-macos-arm64.dmg`
- Linux (Debian and Ubuntu): `noir-player-1.1.3-linux-x64.deb`
- Linux (Fedora and RHEL): `noir-player-1.1.3-linux-x64.rpm`
- Linux (Arch): `noir-player-1.1.3-linux-x64.pkg.tar.zst`
- Verify any asset with the matching `.sha256` file or the combined `SHA256SUMS`

Packages are unsigned. Windows may show a SmartScreen warning and macOS Gatekeeper will ask before the first launch.

### What it includes

- Native GPUI Kit interface with Library, Player, Playlists and Discover views.
- Recursive scanning of the system Music folder, metadata and embedded artwork, title/artist/album search, and album and artist collections.
- Local audio playback with seeking, volume, previous/next, shuffle and repeat-all.
- Playlists and favourites persisted as local file paths in `noir-player/playlists.json` under the platform's local data directory.
- Last.fm charts and track search using a user-supplied API key.
- Discover audio preparation through YouTube search and the RapidAPI audio service, with progress, cancellation, bounded retries and transfer limits. Play downloads to a temporary cache before playback rather than streaming. Download saves tagged audio to Music.
- PNG-derived Windows executable resources and platform bundle icons, with the GPUI application identity `app.noirplayer.desktop`.
- Three-platform CI definitions for formatting, typechecking, build, unit tests and Clippy, without API credentials.
- Tag and manual release workflow definitions for Windows x64 ZIP, macOS arm64 application archive and Ubuntu 24.04 x64 Debian package, with artifact checksums and draft-only GitHub release creation.

### Limitations and verification status

- Linux and macOS builds and runtime behavior are unverified until their runners and manual package smoke tests pass. Workflow configuration alone is not a successful test result.
- Release packages are unsigned; macOS notarization and automatic updates are not configured.
- Library scanning is limited to the system Music folder. Linked directories and Windows reparse points are skipped. File extensions do not guarantee codec compatibility.
- Saved playlists refer to paths and do not track moved files. Playback state is not restored after restarting.
- Discover requires personal API credentials and provider access. Quotas, charges, incorrect video matches and service failures remain possible. CI does not test live API integration.
- Downloads require a writable hard-link-capable filesystem and reject linked destination components. Transfer and validation limits can reject large or slow-to-decode audio.
- Prepared cache files are cleaned up during normal ownership teardown, but interrupted processes can leave files behind.
- Review Cargo maintainer, repository and platform metadata before public release. The draft workflow does not replace manual installation, icon, audio and launch checks.
