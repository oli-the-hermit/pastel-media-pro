# Third-party software

Pastel Media Pro is MIT-licensed ([LICENSE](../LICENSE)). This page lists what it ships from others,
under which licence, and what that asks of us. The full notices the app shows in **Account → About**
are generated from the dependency trees:

```bash
npm run notices          # rewrites apps/player/public/licenses/
node scripts/release/notices.ts --check   # run by npm run desktop:build: fails when they are out of date
```

`apps/player/public/licenses/third-party-notices.txt` lists every npm package the interface bundles
and every Rust crate the executable links (dev and build tools left out), each with its licence and
licence files; identical licence texts are written once. `LGPL-2.1.txt` is the FSF's text, verbatim.

## What ships

| Component | Licence | How it ships | What we do |
|---|---|---|---|
| **libmpv** (mpv's library) | LGPL-2.1-or-later (built with `-Dgpl=false`) | `libmpv-2.dll`, a separate file beside the app, loaded at run time | Notice and LGPL text in About; source pointers below; the DLL can be replaced by the user |
| **FFmpeg** (inside libmpv) | LGPL-2.1-or-later (no `--enable-gpl`) | Inside `libmpv-2.dll` | As above. Patent-encumbered codecs (H.264, HEVC, AAC…) are decoded; patent licences are the user's matter in their country |
| Other libraries inside `libmpv-2.dll` (libass, libplacebo, FreeType, HarfBuzz, FriBidi, dav1d, libvpx, LuaJIT, libbluray…) | Their own (LGPL, BSD, MIT, ISC, zlib, FTL…) | Inside `libmpv-2.dll` | **Not yet verified one by one**: the list comes from mpv-winbuild's build scripts for this build (plan R2) |
| Tauri, its plugins, and the other Rust crates (among them `ureq` with `rustls` for the online lookups, and `keyring` for your keys) | MIT / Apache-2.0 (mostly dual), Unicode-3.0, Zlib, BSD-3-Clause, ISC, MPL-2.0 (unmodified, source on crates.io); the generated notices list each one | Linked into the executable | Notices (generated) |
| React, React DOM, scheduler, `@tauri-apps/api` | MIT / Apache-2.0 OR MIT | Bundled into the interface | Notices (generated) |
| Pastel Studio design system (`@pastel-studio/react`, `desktop`, `tokens`) | MIT | Bundled into the interface | Notices (generated) |
| Geist (the font, through `@fontsource-variable/geist`) | OFL-1.1 | Bundled into the interface | Notices (generated) |
| WebView2 | Microsoft's runtime, part of Windows 11 | The installer embeds Microsoft's bootstrapper, which installs it if missing | Nothing to bundle |

No GPL component ships. The installer refuses to build with any `libmpv-2.dll` other than the pinned
LGPL build (`lib/libmpv.json`, checked by `scripts/release/check-libmpv.ts`).

## Online services (off until you switch them on)

The app asks nothing of the internet by itself. Every request below is made by the app's own code (Rust), never by
the interface, and only after the switch named here.

| Service | Switched on by | What is sent | What comes back, and where it is kept | Their terms |
|---|---|---|---|---|
| **TMDB** (The Movie Database) | Saving your own API key or read access token in Settings → Online. Each library folder then has its own switch | A film's or series' title and year, or a TMDB / IMDb id found in a `.nfo` or sidecar beside the video; your key | Names, descriptions, genres, TMDB's score, episode names, posters, backdrops and episode pictures, kept in the app's data folder on your computer | Free for non-commercial use with attribution. Their logo (the file from their "Logos & attribution" page, unchanged, `apps/player/public/tmdb.svg`) and a line that TMDB has not endorsed, certified or otherwise approved the app are in About. Nothing of theirs may be kept for longer than six months. The app asks again every 30 days (7 for a running series) and fetches a picture again once it is 150 days old; whatever could not be renewed in time (TMDB off, no key, a folder switched off, no connection) is removed at 180 days, words and pictures alike, files included. Checked when the library first opens and once a day after. Only the TMDB number a title was matched with is kept, so it comes back when TMDB can be asked |
| **OMDb** | Saving an OMDb key in Settings → Online (optional; only asked for titles TMDB matched) | An IMDb id; your key | The IMDb rating, shown in place of TMDB's score | Free key: 1,000 requests a day; content under CC BY-NC 4.0 |
| **MusicBrainz** and the **Cover Art Archive** | "Look for missing album covers" in Settings → Online (off by default; no key) | An album's artist and title, for an album with no cover in its files or folder, when a page first shows it | The album's front cover (500 px) and its year, kept in the app's data folder | MusicBrainz asks for one request a second at most and a user agent naming the app; the app sends `PastelMediaPro/<version>` with this repository's address, nothing about you |

- "Open its page", on a video downloaded with yt-dlp, hands the address yt-dlp wrote beside that video to your own
  browser (through `tauri-plugin-opener`). The app itself asks nothing of that site, and only an `http` or `https`
  address kept for that file can be opened this way.
- Your keys are kept in Windows' credential manager, not in the app's files, and never appear in a log or an error.
- Short videos with no year in their name (clips, home videos) are never looked up, and a folder you switch off is
  never asked about.
- The pictures and texts these services return belong to their owners. They are kept only on your computer and are
  removed by Clear cache (Settings → Library) or with the app's data.

## libmpv: the build we ship

- mpv `v0.41.0-1224-g6a262d11f`, built with `-Dgpl=false`; FFmpeg `N-127696-g8b3525e71`, without
  `--enable-gpl`; read from the running DLL in spike S1.
- From [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild): the archive
  `mpv-dev-lgpl-x86_64-20261019-git-6a262d11f6.7z`, sha256
  `95420b393fd86dc39853d5df6b03bed318720c501a089930231058558ec40bf2`.
- `libmpv-2.dll`: 101,356,544 bytes, sha256
  `f454227e5b608966230605bdaaecc9b19e8d735b7b5cf8777ec0985d3bb09dfe`.

To build an installer, extract `libmpv-2.dll` from that archive into `lib/` (it is git-ignored).

### Source code (LGPL)

- mpv: <https://github.com/mpv-player/mpv>, commit `6a262d11f`.
- FFmpeg: <https://github.com/FFmpeg/FFmpeg>, commit `8b3525e71`.
- The build scripts that produced this DLL: <https://github.com/zhongfly/mpv-winbuild>.

The LGPL asks that whoever distributes the binary also gives access to its corresponding source.
Pointing at upstream repositories is the usual practice but not the strongest form of it: attaching
the exact source archives to each GitHub release next to the installer removes any doubt. A build we
control in CI (plan R2, the shared `tools/binaries/` manifest) is the long-term answer.

### Replacing the DLL

The app loads `libmpv-2.dll` at run time from beside its executable (`engine.rs`), with no import
library, so a user may replace it with their own build of a compatible libmpv (client API 2.x).
