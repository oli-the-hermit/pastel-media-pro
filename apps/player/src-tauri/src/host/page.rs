//! The page's own files (the web build), from its folder and from nowhere else.

use std::path::Path;

/// A file of the page, by the path it was asked for; nothing for anything that is not a file inside `root`.
pub fn read(root: &Path, asked: &str) -> Option<(Vec<u8>, &'static str)> {
    let name = decoded(asked.strip_prefix('/')?)?;
    let name = if name.is_empty() { "index.html" } else { name.as_str() };
    if !name.split('/').all(plain) {
        return None;
    }
    // The real places are compared too, so a link inside the folder does not lead out of it.
    let root = root.canonicalize().ok()?;
    let file = root.join(name).canonicalize().ok()?;
    if !file.starts_with(&root) || !file.is_file() {
        return None;
    }
    let mime = type_of(&file);
    Some((std::fs::read(file).ok()?, mime))
}

/// Whether one step of a path is a plain name: not a way up, and nothing Windows reads as more than a name (a drive,
/// a stream of a file, a backslash).
fn plain(step: &str) -> bool {
    !step.is_empty() && step != "." && step != ".." && !step.chars().any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c))
}

/// A path without its percent signs; nothing when it can't be read.
pub fn decoded(text: &str) -> Option<String> {
    let (mut out, mut bytes) = (vec![], text.bytes());
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'%' => {
                let mut digit = || Some(char::from(bytes.next()?).to_digit(16)? as u8);
                digit()? * 16 + digit()?
            }
            b => b,
        });
    }
    String::from_utf8(out).ok()
}

fn type_of(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("txt") => "text/plain; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_signs_are_read_or_the_path_is_refused() {
        assert_eq!(decoded("a%20b%C3%A9").as_deref(), Some("a bé"));
        for bad in ["%", "%2", "%zz", "%ff", "%+1"] {
            assert_eq!(decoded(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_plain_names_are_steps_of_a_path() {
        assert!(plain("index-B1x_2.js") && plain("licence texts.txt"));
        for bad in ["", ".", "..", "C:", "index.html::$DATA", r"..\secret.txt", "a\0b"] {
            assert!(!plain(bad), "{bad:?}");
        }
    }
}
