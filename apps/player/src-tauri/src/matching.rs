//! Local matching (architecture.md §4, "Import, places and metadata"): a video's details from what sits beside it,
//! in this order: a Kodi `.nfo`, a small JSON sidecar, what yt-dlp wrote of a video it downloaded, folder art, then
//! the file name (`parse.rs`). Nothing goes online (TMDB is Phase 5, opt-in per place, D13). Read-only: nothing here
//! writes next to the files.

use regex::Regex;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Details found for one video, from one source.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Details {
    /// nfo, sidecar or ytdlp.
    pub source: &'static str,
    /// "tmdb:603", "imdb:tt0133093".
    pub external_id: Option<String>,
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub year: Option<u16>,
    pub overview: Option<String>,
    pub runtime_min: Option<u32>,
    pub genres: Vec<String>,
    pub rating: Option<f64>,
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        fn $name() -> &'static Regex {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| Regex::new($pat).unwrap())
        }
    };
}

re!(imdb_id, r"\btt\d{7,9}\b");
re!(tmdb_url, r"themoviedb\.org/(?:movie|tv)/(\d+)");

/// The text inside the first `<tag>…</tag>` (any attributes), with XML entities and CDATA undone.
fn tag(xml: &str, name: &str) -> Option<String> {
    tags(xml, name).into_iter().next()
}

fn tags(xml: &str, name: &str) -> Vec<String> {
    let re = Regex::new(&format!(r"(?is)<{name}(?:\s[^>]*)?>(.*?)</{name}>")).unwrap();
    re.captures_iter(xml).map(|c| unescape(c[1].trim())).filter(|s| !s.is_empty()).collect()
}

fn unescape(s: &str) -> String {
    let s = s.strip_prefix("<![CDATA[").and_then(|s| s.strip_suffix("]]>")).unwrap_or(s);
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&").trim().to_string()
}

/// A Kodi `.nfo`: XML with `<title>`, `<year>`, `<plot>`, `<uniqueid type="tmdb">`… Release groups' `.nfo` files are
/// text art with an IMDb or TMDB link: only the id is taken from those.
pub fn parse_nfo(text: &str) -> Option<Details> {
    let mut d = Details { source: "nfo", ..Default::default() };
    if text.contains("<movie") || text.contains("<episodedetails") || text.contains("<tvshow") {
        d.title = tag(text, "title");
        d.original_title = tag(text, "originaltitle").filter(|o| Some(o) != d.title.as_ref());
        d.year = tag(text, "year").and_then(|y| y.parse().ok()).or_else(|| tag(text, "premiered").and_then(|p| p.get(..4)?.parse().ok()));
        d.overview = tag(text, "plot").or_else(|| tag(text, "outline"));
        d.runtime_min = tag(text, "runtime").and_then(|r| r.parse().ok()).filter(|r| *r > 0);
        d.genres = tags(text, "genre");
        d.rating = tag(text, "rating").and_then(|r| r.parse().ok()).or_else(|| tag(text, "value").and_then(|r| r.parse().ok()));
        let re = Regex::new(r#"(?is)<uniqueid[^>]*type="(\w+)"[^>]*>(.*?)</uniqueid>"#).unwrap();
        let ids: Vec<(String, String)> = re.captures_iter(text).map(|c| (c[1].to_lowercase(), c[2].trim().to_string())).collect();
        d.external_id = ids
            .iter()
            .find(|(t, _)| t == "tmdb")
            .map(|(_, v)| format!("tmdb:{v}"))
            .or_else(|| tag(text, "tmdbid").map(|v| format!("tmdb:{v}")))
            .or_else(|| ids.iter().find(|(t, _)| t == "imdb").map(|(_, v)| format!("imdb:{v}")))
            .or_else(|| tag(text, "imdbid").map(|v| format!("imdb:{v}")));
    }
    if d.external_id.is_none() {
        d.external_id = tmdb_url().captures(text).map(|c| format!("tmdb:{}", &c[1])).or_else(|| imdb_id().find(text).map(|m| format!("imdb:{}", m.as_str())));
    }
    (d.title.is_some() || d.external_id.is_some()).then_some(d)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sidecar {
    title: Option<String>,
    original_title: Option<String>,
    year: Option<u16>,
    overview: Option<String>,
    runtime: Option<u32>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(alias = "tmdb_id", alias = "tmdb")]
    tmdb_id: Option<serde_json::Value>,
    #[serde(alias = "imdb_id", alias = "imdb")]
    imdb_id: Option<String>,
}

/// A small JSON sidecar (`Film.json`): `{ "title", "year", "tmdbId" | "imdbId", "overview", "genres" }`.
pub fn parse_sidecar(text: &str) -> Option<Details> {
    let s: Sidecar = serde_json::from_str(text).ok()?;
    let tmdb = s.tmdb_id.and_then(|v| match v {
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::String(t) if !t.is_empty() => Some(t),
        _ => None,
    });
    let d = Details {
        source: "sidecar",
        external_id: tmdb.map(|t| format!("tmdb:{t}")).or(s.imdb_id.map(|i| format!("imdb:{i}"))),
        title: s.title.filter(|t| !t.trim().is_empty()),
        original_title: s.original_title,
        year: s.year,
        overview: s.overview,
        runtime_min: s.runtime,
        genres: s.genres,
        rating: None,
    };
    (d.title.is_some() || d.external_id.is_some()).then_some(d)
}

fn read_text(p: &Path) -> Option<String> {
    let meta = std::fs::metadata(p).ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    Some(String::from_utf8_lossy(&std::fs::read(p).ok()?).into_owned())
}

/// The details beside a video: `<name>.nfo` (or a lone film's `movie.nfo`), else `<name>.json`.
pub fn details(video: &Path, lone_in_folder: bool) -> Option<Details> {
    let dir = video.parent()?;
    let stem = video.file_stem()?.to_string_lossy();
    let mut nfos = vec![dir.join(format!("{stem}.nfo"))];
    if lone_in_folder {
        nfos.push(dir.join("movie.nfo"));
    }
    nfos.iter()
        .find_map(|p| read_text(p).and_then(|t| parse_nfo(&t)))
        .or_else(|| read_text(&dir.join(format!("{stem}.json"))).and_then(|t| parse_sidecar(&t)))
}

/// What yt-dlp wrote of a video it downloaded, beside what `Details` holds: where it is from and who made it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Web {
    /// The channel, or whoever uploaded it.
    pub channel: Option<String>,
    /// The day it was put online: "2024-03-09".
    pub uploaded: Option<String>,
    /// The page it was downloaded from.
    pub url: Option<String>,
    /// The site, as yt-dlp names it: "Youtube", "Vimeo".
    pub site: Option<String>,
    /// A music video's artist and song, when the site says them.
    pub artist: Option<String>,
    pub track: Option<String>,
    pub categories: Vec<String>,
}

/// yt-dlp's `<name>.info.json` can be long (every format the site offers, sometimes the comments).
const WEB_FILE_MAX: u64 = 32 * 1024 * 1024;
/// A description is kept as the overview, up to this many characters.
const OVERVIEW_MAX: usize = 4000;

/// yt-dlp's `.info.json`: the title, the day it was uploaded (its year is the clip's), the description, and who and
/// where from. Nothing when it is not that kind of file.
pub fn parse_web(text: &str) -> Option<(Option<Details>, Web)> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let o = v.as_object()?;
    let word = |keys: &[&str]| keys.iter().find_map(|k| o.get(*k)?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from));
    // "20240309"
    let day = word(&["upload_date", "release_date"]).filter(|d| d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()));
    let web = Web {
        channel: word(&["channel", "uploader", "creator"]),
        uploaded: day.as_ref().map(|d| format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..])),
        url: word(&["webpage_url", "original_url"]).filter(|u| u.starts_with("https://") || u.starts_with("http://")),
        site: word(&["extractor_key", "extractor"]),
        artist: word(&["artist"]).or_else(|| o.get("artists")?.as_array()?.first()?.as_str().map(String::from)),
        track: word(&["track"]),
        categories: o.get("categories").and_then(|c| c.as_array()).map(|c| c.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
    };
    let title = word(&["title", "fulltitle"]);
    let details = title.map(|title| Details {
        source: "ytdlp",
        title: Some(title),
        year: day.as_ref().and_then(|d| d[..4].parse().ok()),
        overview: word(&["description"]).map(|d| d.chars().take(OVERVIEW_MAX).collect()),
        ..Default::default()
    });
    // A JSON file that is none of yt-dlp's says none of this.
    (details.is_some() || web != Web::default()).then_some((details, web))
}

/// Where yt-dlp's file of a video is, when it wrote one.
pub fn web_file(video: &Path) -> Option<PathBuf> {
    Some(video.parent()?.join(format!("{}.info.json", video.file_stem()?.to_string_lossy())))
}

/// What yt-dlp wrote beside a video. Nothing when there is no such file; one that can't be read says nothing, and is
/// still there (`Web::default()`).
pub fn web(video: &Path) -> Option<(Option<Details>, Web)> {
    let file = web_file(video)?;
    let meta = std::fs::metadata(&file).ok().filter(|m| m.is_file())?;
    let read = (meta.len() <= WEB_FILE_MAX).then(|| std::fs::read(&file).ok()).flatten().and_then(|b| parse_web(&String::from_utf8_lossy(&b)));
    Some(read.unwrap_or_default())
}

/// A series as a whole, from Kodi's `tvshow.nfo` in the show's folder.
pub fn show_details(show_dir: &Path) -> Option<Details> {
    let file = show_dir.join("tvshow.nfo");
    let meta = std::fs::metadata(&file).ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    parse_nfo(&String::from_utf8_lossy(&std::fs::read(&file).ok()?))
}

/// Picture files beside a video, Kodi's names first. A folder-wide name (`poster.jpg`, `folder.jpg`) counts only for a
/// film alone in its folder, or for an episode from its show's folder: a folder of loose films shares no poster.
#[derive(Debug, Default, PartialEq)]
pub struct Art {
    pub poster: Option<PathBuf>,
    pub backdrop: Option<PathBuf>,
}

/// `.webp` is what yt-dlp saves a video's thumbnail as, under the video's own name.
const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp"];

fn first_existing(dir: &Path, names: &[String]) -> Option<PathBuf> {
    let entries: Vec<(String, PathBuf)> = std::fs::read_dir(dir).ok()?.flatten().map(|e| (e.file_name().to_string_lossy().to_lowercase(), e.path())).collect();
    names.iter().find_map(|n| entries.iter().find(|(name, _)| name == n).map(|(_, p)| p.clone()))
}

fn named(bases: &[&str]) -> Vec<String> {
    bases.iter().flat_map(|b| IMAGE_EXTS.iter().map(move |e| format!("{b}.{e}"))).collect()
}

pub fn art(video: &Path, lone_in_folder: bool, show_dir: Option<&Path>) -> Art {
    let Some(dir) = video.parent() else { return Art::default() };
    let stem = video.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut poster_names = named(&[&format!("{stem}-poster"), &stem]);
    let mut backdrop_names = named(&[&format!("{stem}-fanart"), &format!("{stem}-backdrop")]);
    if lone_in_folder {
        poster_names.extend(named(&["poster", "folder", "cover", "movie"]));
        backdrop_names.extend(named(&["fanart", "backdrop", "background"]));
    }
    let mut art = Art { poster: first_existing(dir, &poster_names), backdrop: first_existing(dir, &backdrop_names) };
    if let Some(show) = show_dir {
        art.poster = art.poster.or_else(|| first_existing(show, &named(&["poster", "folder", "cover", "show"])));
        art.backdrop = art.backdrop.or_else(|| first_existing(show, &named(&["fanart", "backdrop", "background"])));
    }
    art
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_kodi_nfo() {
        let nfo = r#"<?xml version="1.0" encoding="UTF-8"?>
<movie>
  <title>Proxy War</title>
  <originaltitle>Jingi naki tatakai: Dairi senso</originaltitle>
  <year>1973</year>
  <plot><![CDATA[The third film of the Battles Without Honor & Humanity series.]]></plot>
  <runtime>102</runtime>
  <genre>Crime</genre><genre>Drama</genre>
  <ratings><rating name="imdb" default="true"><value>7.4</value></rating></ratings>
  <uniqueid type="imdb">tt0070225</uniqueid>
  <uniqueid type="tmdb" default="true">28010</uniqueid>
</movie>"#;
        let d = parse_nfo(nfo).unwrap();
        assert_eq!(d.title.as_deref(), Some("Proxy War"));
        assert_eq!(d.original_title.as_deref(), Some("Jingi naki tatakai: Dairi senso"));
        assert_eq!(d.year, Some(1973));
        assert_eq!(d.overview.as_deref(), Some("The third film of the Battles Without Honor & Humanity series."));
        assert_eq!(d.runtime_min, Some(102));
        assert_eq!(d.genres, vec!["Crime", "Drama"]);
        assert_eq!(d.rating, Some(7.4));
        assert_eq!(d.external_id.as_deref(), Some("tmdb:28010"));
    }

    #[test]
    fn takes_only_the_id_from_a_release_nfo() {
        let nfo = "  ▄▄▄ GROUP ▄▄▄\n  IMDB.....: https://www.imdb.com/title/tt0113277/\n  Size.....: 8.2 GB";
        let d = parse_nfo(nfo).unwrap();
        assert_eq!((d.title, d.external_id.as_deref()), (None, Some("imdb:tt0113277")));
        assert_eq!(parse_nfo("just some text"), None);
    }

    #[test]
    fn reads_a_json_sidecar() {
        let d = parse_sidecar(r#"{ "title": "Heat", "year": 1995, "tmdbId": 949, "genres": ["Crime"] }"#).unwrap();
        assert_eq!((d.title.as_deref(), d.year, d.external_id.as_deref()), (Some("Heat"), Some(1995), Some("tmdb:949")));
        assert_eq!(parse_sidecar(r#"{ "imdb_id": "tt0113277" }"#).unwrap().external_id.as_deref(), Some("imdb:tt0113277"));
        assert_eq!(parse_sidecar("[1, 2]"), None);
    }

    #[test]
    fn reads_what_yt_dlp_wrote_of_a_video() {
        // As yt-dlp writes it with --write-info-json, cut short: the fields it always has, among many others
        let text = r#"{"id": "a1B2c3D4e5F", "title": "A walk through the old town", "fulltitle": "A walk through the old town",
            "description": "Filmed in March.\n\nMusic: none.", "uploader": "Slow Walks", "uploader_id": "@slowwalks", "channel": "Slow Walks Channel",
            "channel_id": "UC0000000000000000000000", "upload_date": "20240309", "duration": 1260, "view_count": 4821,
            "webpage_url": "https://www.youtube.com/watch?v=a1B2c3D4e5F", "original_url": "https://youtu.be/a1B2c3D4e5F",
            "extractor": "youtube", "extractor_key": "Youtube", "categories": ["Travel & Events"], "tags": ["walk", "4k"],
            "thumbnail": "https://i.ytimg.com/vi/a1B2c3D4e5F/maxresdefault.webp", "formats": [{"format_id": "18", "ext": "mp4", "width": 640}],
            "ext": "mp4", "_type": "video", "epoch": 1710000000}"#;
        let (details, web) = parse_web(text).unwrap();
        let d = details.unwrap();
        assert_eq!((d.source, d.title.as_deref(), d.year, d.external_id), ("ytdlp", Some("A walk through the old town"), Some(2024), None));
        assert_eq!(d.overview.as_deref(), Some("Filmed in March.\n\nMusic: none."));
        let page = Some("https://www.youtube.com/watch?v=a1B2c3D4e5F");
        assert_eq!((web.channel.as_deref(), web.uploaded.as_deref(), web.url.as_deref(), web.site.as_deref()), (Some("Slow Walks Channel"), Some("2024-03-09"), page, Some("Youtube")));
        assert_eq!((web.artist, web.track, web.categories), (None, None, vec!["Travel & Events".to_string()]));

        // A music video: the site names the artist and the song; with no channel, whoever uploaded it
        let (_, music) = parse_web(r#"{"title": "Some Band - Song (Official Video)", "uploader": "SomeBandVEVO", "artists": ["Some Band", "A Guest"], "track": "Song", "categories": ["Music"], "release_date": "20191102"}"#).unwrap();
        assert_eq!((music.channel.as_deref(), music.artist.as_deref(), music.track.as_deref(), music.uploaded.as_deref()), (Some("SomeBandVEVO"), Some("Some Band"), Some("Song"), Some("2019-11-02")));
        assert_eq!(parse_web(r#"{"title": "x", "artist": "One Name"}"#).unwrap().1.artist.as_deref(), Some("One Name"));

        // What is wrong in it is left out, not guessed: a day that is none, a link that is no web page, a long text cut
        let long = "word ".repeat(2000);
        let (odd, web) = parse_web(&serde_json::json!({ "title": "  ", "fulltitle": "Odd", "upload_date": "2024", "webpage_url": "javascript:alert(1)", "description": long }).to_string()).unwrap();
        let odd = odd.unwrap();
        assert_eq!((odd.title.as_deref(), odd.year, odd.overview.unwrap().chars().count()), (Some("Odd"), None, 4000));
        assert_eq!((web.uploaded, web.url), (None, None));

        // A JSON file that is none of yt-dlp's, or no JSON at all, says nothing
        assert_eq!(parse_web(r#"{"name": "my-package", "version": "1.0.0", "private": true}"#), None);
        assert_eq!(parse_web("[1, 2]"), None);
        assert_eq!(parse_web("<html>"), None);
    }

    #[test]
    fn yt_dlps_file_is_found_by_the_videos_name_and_one_that_cant_be_read_is_still_there() {
        let root = std::env::temp_dir().join(format!("pmp-web-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for (name, text) in [("Talk [a1].info.json", r#"{"title": "Talk", "channel": "Slow Talks"}"#), ("Broken [b2].info.json", "{ not json"), ("Plain.json", r#"{"title": "A sidecar"}"#)] {
            std::fs::write(root.join(name), text).unwrap();
        }
        assert_eq!(web_file(&root.join("Talk [a1].mp4")).unwrap().file_name().unwrap(), "Talk [a1].info.json");
        let (details, said) = web(&root.join("Talk [a1].mp4")).unwrap();
        assert_eq!((details.unwrap().title.as_deref(), said.channel.as_deref()), (Some("Talk"), Some("Slow Talks")));
        // It is there and says nothing: still a downloaded video
        assert_eq!(web(&root.join("Broken [b2].mkv")), Some((None, Web::default())));
        // No such file: nothing, and a small sidecar is not taken for one
        assert_eq!(web(&root.join("Plain.mp4")), None);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn finds_art_beside_a_film_but_never_shares_a_loose_folder_poster() {
        let root = std::env::temp_dir().join(format!("pmp-art-{}", std::process::id()));
        let film = root.join("Heat (1995)");
        let loose = root.join("Loose");
        let show = root.join("Dark");
        let season = show.join("Season 1");
        for d in [&film, &loose, &season] {
            std::fs::create_dir_all(d).unwrap();
        }
        for f in [film.join("Heat.mkv"), film.join("Poster.JPG"), film.join("fanart.jpg"), loose.join("A.mkv"), loose.join("B.mkv"), loose.join("folder.jpg"), loose.join("b-poster.png"), season.join("Dark.S01E01.mkv"), show.join("poster.jpg")] {
            std::fs::write(f, b"x").unwrap();
        }
        let heat = art(&film.join("Heat.mkv"), true, None);
        assert_eq!(heat.poster.unwrap().file_name().unwrap(), "Poster.JPG");
        assert_eq!(heat.backdrop.unwrap().file_name().unwrap(), "fanart.jpg");
        assert_eq!(art(&loose.join("A.mkv"), false, None), Art::default());
        assert_eq!(art(&loose.join("B.mkv"), false, None).poster.unwrap().file_name().unwrap(), "b-poster.png");
        assert_eq!(art(&season.join("Dark.S01E01.mkv"), false, Some(&show)).poster.unwrap().file_name().unwrap(), "poster.jpg");
        std::fs::remove_dir_all(&root).ok();
    }
}
