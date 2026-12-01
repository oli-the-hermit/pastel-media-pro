//! Where the faces of a picture are, so a banner that shows only a strip of it keeps the heads in view. Found once per
//! picture, when it is first shown large, and kept (`image_focus`).
//!
//! Faces are found by SeetaFace's detector (`rustface`, with its model, both BSD-2). It knows photographs: in a drawn
//! picture, or one with nobody looking out of it, skin tells roughly where people are; with neither, nothing is said
//! and the page shows the upper part.

use crate::art;
use crate::db::Db;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// seeta_fd_frontal_v1.0, from the `rustface` crate (BSD-2, see the notices).
const MODEL: &[u8] = include_bytes!("../face-model/seeta_fd_frontal_v1.0.bin");

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    pub x: f64,
    pub y: f64,
}

/// A face or some other part that matters: its middle and its size, as parts of the picture.
#[derive(Clone, Copy, Debug)]
struct Part {
    x: f64,
    top: f64,
    height: f64,
    weight: f64,
}

/// What to keep in view. The place is both where in the picture and where in the banner: `y` is at most the middle of
/// the heads, and near their top, since cutting a chin is better than cutting a head.
fn focus(parts: &[Part]) -> Option<Focus> {
    let most = parts.iter().map(|p| p.weight).fold(0.0, f64::max);
    // Small faces in the background don't count beside a large one.
    let kept: Vec<&Part> = parts.iter().filter(|p| p.weight >= most * 0.3).collect();
    if kept.is_empty() {
        return None;
    }
    let total: f64 = kept.iter().map(|p| p.weight).sum();
    let x = kept.iter().map(|p| p.x * p.weight).sum::<f64>() / total;
    // Hair is above the face that is found.
    let top = kept.iter().map(|p| p.top - p.height * 0.35).fold(1.0, f64::min).max(0.0);
    let bottom = kept.iter().map(|p| p.top + p.height).fold(0.0, f64::max).min(1.0);
    let y = (top * 1.3).min((top + bottom) / 2.0);
    Some(Focus { x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 0.6) })
}

fn faces(picture: &image::RgbImage) -> Vec<Part> {
    let Ok(model) = rustface::read_model(std::io::Cursor::new(MODEL)) else { return vec![] };
    let mut detector = rustface::create_detector_with_model(model);
    detector.set_min_face_size(24);
    detector.set_score_thresh(3.0);
    detector.set_pyramid_scale_factor(0.8);
    detector.set_slide_window_step(4, 4);
    let gray = image::imageops::grayscale(picture);
    let (w, h) = (gray.width() as f64, gray.height() as f64);
    detector
        .detect(&rustface::ImageData::new(&gray, gray.width(), gray.height()))
        .into_iter()
        .map(|f| {
            let b = f.bbox();
            let (width, height) = (b.width() as f64 / w, b.height() as f64 / h);
            Part { x: b.x() as f64 / w + width / 2.0, top: b.y() as f64 / h, height, weight: width * height }
        })
        .collect()
}

/// Roughly where people are, by the colour of skin: the rows it fills, from where a tenth of it is above.
fn skin(picture: &image::RgbImage) -> Option<Part> {
    let small = image::imageops::thumbnail(picture, 160, 90);
    let (mut rows, mut columns, mut found) = (vec![0u32; 90], vec![0u32; 160], 0u32);
    for (x, y, p) in small.enumerate_pixels() {
        let [r, g, b] = p.0.map(i32::from);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        if r > 110 && g > 60 && b > 40 && most - least > 20 && r > g && g >= b && r - g > 12 && r - g < 90 {
            rows[y as usize] += 1;
            columns[x as usize] += 1;
            found += 1;
        }
    }
    let part = f64::from(found) / (160.0 * 90.0);
    // A little of it may be anything; a lot of it is sand, wood or a sunset.
    if !(0.01..0.22).contains(&part) {
        return None;
    }
    let at = |counts: &[u32], share: f64| {
        let mut sum = 0;
        counts.iter().position(|n| {
            sum += n;
            f64::from(sum) >= f64::from(found) * share
        })
    };
    let (top, bottom, middle) = (at(&rows, 0.1)? as f64 / 90.0, at(&rows, 0.6)? as f64 / 90.0, at(&columns, 0.5)? as f64 / 160.0);
    Some(Part { x: middle, top, height: (bottom - top).max(0.05), weight: 1.0 })
}

/// What of a picture must stay in view.
pub fn find(bytes: &[u8]) -> Option<Focus> {
    let picture = image::load_from_memory(bytes).ok()?.thumbnail(720, 720).to_rgb8();
    let people = faces(&picture);
    if people.is_empty() {
        // Sand and wood have the same colours: a guess only ever moves within the upper part.
        return focus(&skin(&picture).into_iter().collect::<Vec<_>>()).map(|f| Focus { y: f.y.clamp(0.06, 0.32), ..f });
    }
    focus(&people)
}

fn kept(conn: &Connection, hash: &str) -> Option<Option<Focus>> {
    conn.query_row("SELECT x, y FROM image_focus WHERE hash = ?1", [hash], |r| Ok((r.get::<_, Option<f64>>(0)?, r.get::<_, Option<f64>>(1)?)))
        .optional()
        .ok()?
        .map(|(x, y)| x.zip(y).map(|(x, y)| Focus { x, y }))
}

/// One picture at a time.
static WORKING: Mutex<()> = Mutex::new(());

/// What of these pictures must stay in view: those that were looked at before at once, the others a moment later.
#[tauri::command]
pub async fn image_focus(app: AppHandle, hashes: Vec<String>) -> Result<HashMap<String, Focus>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let conn = app.state::<Db>().another()?;
        let mut out = HashMap::new();
        for hash in hashes {
            let found = match kept(&conn, &hash) {
                Some(known) => known,
                None => {
                    let _one = WORKING.lock().unwrap_or_else(|e| e.into_inner());
                    match kept(&conn, &hash) {
                        Some(known) => known,
                        None => {
                            // One whose file isn't there yet is looked at another time.
                            let Some((bytes, _)) = art::answer(&app, &hash) else { continue };
                            let found = find(&bytes);
                            let _ = conn.execute("INSERT OR REPLACE INTO image_focus(hash, x, y) VALUES (?1, ?2, ?3)", params![hash, found.map(|f| f.x), found.map(|f| f.y)]);
                            found
                        }
                    }
                }
            };
            if let Some(f) = found {
                out.insert(hash, f);
            }
        }
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(x: f64, top: f64, height: f64, weight: f64) -> Part {
        Part { x, top, height, weight }
    }

    #[test]
    fn heads_stay_in_view_whatever_strip_is_shown() {
        assert_eq!(focus(&[]), None);
        for heads in [vec![part(0.3, 0.02, 0.3, 0.05)], vec![part(0.5, 0.4, 0.2, 0.02)], vec![part(0.2, 0.3, 0.1, 0.02), part(0.8, 0.1, 0.1, 0.02)], vec![part(0.5, 0.6, 0.15, 0.02)]] {
            let f = focus(&heads).unwrap();
            for shown in [0.35, 0.5, 0.8] {
                // The strip a banner shows with the picture placed there
                let start = f.y * (1.0 - shown);
                let top = heads.iter().map(|h| h.top).fold(1.0, f64::min);
                assert!(start <= top + 1e-9, "{heads:?} cut above at {start} in a strip of {shown}");
                if heads.len() == 1 && heads[0].height < shown * 0.6 {
                    assert!(start + shown > top + heads[0].height * 0.5, "{heads:?} cut below in a strip of {shown}");
                }
            }
        }
        // A face in the background counts for nothing beside a large one
        assert!((focus(&[part(0.2, 0.3, 0.3, 0.09), part(0.9, 0.0, 0.05, 0.002)]).unwrap().x - 0.2).abs() < 1e-9);
    }

    #[test]
    fn a_picture_with_nobody_says_nothing() {
        let sky = image::RgbImage::from_fn(640, 360, |_, y| image::Rgb([60, 100 + (y / 4) as u8, 200]));
        let mut bytes = vec![];
        image::DynamicImage::from(sky.clone()).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        assert_eq!(find(&bytes), None);
        assert_eq!(find(b"not a picture"), None);
        // A drawn head, high and to the left
        let mut drawn = sky;
        for y in 40..110 {
            for x in 120..190 {
                drawn.put_pixel(x, y, image::Rgb([235, 190, 160]));
            }
        }
        let p = skin(&drawn).unwrap();
        assert!((p.x - 0.24).abs() < 0.03 && (p.top - 0.12).abs() < 0.04, "{p:?}");
    }

    /// A photograph, when the crate's own is here (it is in cargo's copy of it, not in this repository).
    #[test]
    fn faces_are_found_in_a_photograph() {
        let home = std::env::var("CARGO_HOME").map(std::path::PathBuf::from).or_else(|_| std::env::var("USERPROFILE").map(|h| std::path::Path::new(&h).join(".cargo")));
        let Some(photo) = home.ok().and_then(|h| std::fs::read_dir(h.join("registry/src")).ok()).and_then(|d| d.flatten().map(|e| e.path().join("rustface-0.1.7/test.png")).find(|p| p.is_file())) else {
            return;
        };
        let picture = image::open(photo).unwrap().thumbnail(720, 720).to_rgb8();
        let found = faces(&picture);
        assert!(!found.is_empty());
        assert!(found.iter().all(|f| (0.0..=1.0).contains(&f.x) && f.height < 0.8), "{found:?}");
    }
}
