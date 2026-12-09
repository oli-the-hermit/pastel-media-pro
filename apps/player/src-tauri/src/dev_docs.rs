//! Debug builds only: the project's own notes, read live from disk for the "Project status" page of the test build.
//! The notes live in a folder outside the app (by default `<repo>/documentation`, which git ignores); the page reads
//! `status.json` (the status board, roadmap and Gantt), `index.json` (optional groups for the notes) and the Markdown
//! files under it. Nothing here writes, and nothing outside the folder can be read.
//!
//! The folder: `PASTEL_DOCS_DIR` if set, else `documentation/` two folders up from this crate, fixed at compile time.

use serde::Serialize;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

/// The commands this module adds; `lib.rs` sends these to its own handler.
pub const COMMANDS: &[&str] = &["dev_docs_list", "dev_docs_read", "dev_docs_status"];

/// The files that may be read besides `*.md`.
const DATA_FILES: &[&str] = &["status.json", "index.json"];

/// Notes larger than this are not read whole (a pasted log, say).
const MOST_BYTES: u64 = 4 * 1024 * 1024;

/// The notes' folder.
pub fn folder() -> PathBuf {
    match std::env::var_os("PASTEL_DOCS_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("..").join("documentation"),
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DocEntry {
    /// The path under the folder, with `/` between parts: `review-2026-12-08/README.md`.
    pub name: String,
    /// The file's first heading, else its name.
    pub title: String,
    /// Seconds since 1970.
    pub modified: u64,
    pub size: u64,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DocList {
    /// The folder, as the app sees it (shown on the page when it is empty).
    pub folder: String,
    /// Whether the folder is there at all.
    pub found: bool,
    pub docs: Vec<DocEntry>,
    /// `index.json`, when there is one and it parses.
    pub index: Option<Value>,
}

/// The `title` of a note: its first `#` heading.
pub fn title_of(text: &str, name: &str) -> String {
    let mut fenced = false;
    for line in text.lines().take(200) {
        let t = line.trim_start();
        if t.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            let heading = t[hashes..].trim().trim_end_matches('#').trim();
            if !heading.is_empty() {
                return heading.to_string();
            }
        }
    }
    name.rsplit('/').next().unwrap_or(name).trim_end_matches(".md").to_string()
}

/// Whether `name` is one the page may ask for: a relative path of plain parts to a `.md` file, or one of the data
/// files at the top. Returns the path under `root`.
pub fn resolve(root: &Path, name: &str) -> Result<PathBuf, String> {
    let refused = || format!("{name} isn't a note this page may read");
    if name.is_empty() || name.len() > 512 || name.contains('\0') || name.contains(':') || name.starts_with('/') || name.starts_with('\\') {
        return Err(refused());
    }
    let relative = Path::new(name);
    if relative.is_absolute() || relative.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(refused());
    }
    let is_md = name.to_ascii_lowercase().ends_with(".md");
    if !is_md && !DATA_FILES.contains(&name) {
        return Err(refused());
    }
    let path = root.join(relative);
    // A link inside the folder that points out of it is refused too.
    if let (Ok(real_root), Ok(real)) = (root.canonicalize(), path.canonicalize()) {
        if !real.starts_with(&real_root) {
            return Err(refused());
        }
    }
    Ok(path)
}

fn seconds(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// Every `*.md` under the folder, newest first.
pub fn list(root: &Path) -> DocList {
    let found = root.is_dir();
    let mut docs = Vec::new();
    if found {
        for entry in WalkDir::new(root).max_depth(6).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(relative) = entry.path().strip_prefix(root) else { continue };
            let name = relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            if !name.to_ascii_lowercase().ends_with(".md") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let head = read_head(entry.path());
            docs.push(DocEntry { title: title_of(&head, &name), name, modified: seconds(&meta), size: meta.len() });
        }
    }
    docs.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    let index = std::fs::read_to_string(root.join("index.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
    DocList { folder: root.to_string_lossy().into_owned(), found, docs, index }
}

/// The start of a file, enough for its first heading.
fn read_head(path: &Path) -> String {
    use std::io::Read;
    let mut bytes = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(16 * 1024).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// One note's text; `None` when it isn't there.
pub fn read(root: &Path, name: &str) -> Result<Option<String>, String> {
    let path = resolve(root, name)?;
    let Ok(meta) = std::fs::metadata(&path) else { return Ok(None) };
    if !meta.is_file() {
        return Ok(None);
    }
    if meta.len() > MOST_BYTES {
        return Err(format!("{name} is too large to show ({} bytes)", meta.len()));
    }
    std::fs::read(&path).map(|b| Some(String::from_utf8_lossy(&b).into_owned())).map_err(|e| e.to_string())
}

/// `status.json`, parsed; `None` when it isn't there.
pub fn status(root: &Path) -> Result<Option<Value>, String> {
    match read(root, "status.json")? {
        Some(text) => serde_json::from_str(&text).map(Some).map_err(|e| format!("status.json: {e}")),
        None => Ok(None),
    }
}

#[tauri::command]
pub async fn dev_docs_list() -> Result<DocList, String> {
    Ok(list(&folder()))
}

#[tauri::command]
pub async fn dev_docs_read(name: String) -> Result<Option<String>, String> {
    read(&folder(), &name)
}

#[tauri::command]
pub async fn dev_docs_status() -> Result<Option<Value>, String> {
    status(&folder())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pastel-dev-docs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        dir
    }

    #[test]
    fn refuses_paths_out_of_the_folder() {
        let root = scratch("refuse");
        for bad in ["../secret.md", "sub/../../x.md", "/etc/passwd.md", "\\x.md", "C:/x.md", "C:\\x.md", "notes.txt", "sub/status.json", "", "./a.md", "a\0.md"] {
            assert!(resolve(&root, bad).is_err(), "{bad:?} should be refused");
        }
        for good in ["a.md", "sub/b.md", "status.json", "index.json", "Upper.MD"] {
            assert!(resolve(&root, good).is_ok(), "{good:?} should be allowed");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lists_reads_and_titles() {
        let root = scratch("list");
        std::fs::write(root.join("a.md"), "```\n# not this\n```\n\n# First note\ntext").unwrap();
        std::fs::write(root.join("sub").join("b.md"), "no heading").unwrap();
        std::fs::write(root.join("skip.txt"), "x").unwrap();
        std::fs::write(root.join("status.json"), "{\"headline\":\"Hi\"}").unwrap();
        let listed = list(&root);
        assert!(listed.found);
        let mut names: Vec<_> = listed.docs.iter().map(|d| (d.name.as_str(), d.title.as_str())).collect();
        names.sort();
        assert_eq!(names, vec![("a.md", "First note"), ("sub/b.md", "b")]);
        assert_eq!(read(&root, "sub/b.md").unwrap().as_deref(), Some("no heading"));
        assert_eq!(read(&root, "missing.md").unwrap(), None);
        assert_eq!(status(&root).unwrap().unwrap()["headline"], "Hi");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_folder_is_empty_not_an_error() {
        let root = std::env::temp_dir().join("pastel-dev-docs-not-there-at-all");
        let listed = list(&root);
        assert!(!listed.found && listed.docs.is_empty() && listed.index.is_none());
        assert_eq!(status(&root).unwrap(), None);
    }
}
