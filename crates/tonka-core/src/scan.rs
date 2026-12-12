//! The anchor scanner. One regex over every text file that is not ignored,
//! with no attempt to understand comment syntax. See ADR-0002.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use grep_regex::RegexMatcher;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkMatch};
use ignore::{WalkBuilder, WalkState};
use regex::bytes::Regex;

use crate::id::{self, Id};
use crate::items::FILE_NAME;

/// The anchor regex from ADR-0002. Changing it changes what counts as an
/// anchor in other people's code.
pub const ANCHOR_PATTERN: &str = r"\b(TODO|FIXME|HACK)\(([a-z][a-z0-9]*-[0-9a-hjkmnp-tv-z]{4})\)";

/// The same shape as `ANCHOR_PATTERN` but with any ASCII alphanumeric suffix.
/// `Id::parse` separates valid anchors from potential typos in this single pass.
const LOOKALIKE_PATTERN: &str = r"\b(TODO|FIXME|HACK)\(([a-z][a-z0-9]*-[0-9A-Za-z]{4})\)";

/// Comment closers stripped from the end of an anchor's text.
const COMMENT_CLOSERS: &[&str] = &["*/", "-->"];

/// The lookalike pattern compiled once, for single-line scans.
static LOOKALIKE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(LOOKALIKE_PATTERN).expect("the anchor pattern is valid"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    /// Path relative to the scan root, always with `/` separators.
    pub path: String,
    /// 1-based line number.
    pub line: u64,
    /// 1-based character column where the marker starts.
    pub column: u64,
    /// `TODO`, `FIXME` or `HACK`.
    pub kind: String,
    pub id: Id,
    /// What follows the marker on the same line, without the leading `:` and
    /// without a trailing comment closer.
    pub text: String,
}

/// An anchor-shaped ID with exactly one character the ID alphabet forbids,
/// such as `TODO(auth-7f3i)`. It may be a typo of an open item; `lint` decides
/// that by looking for a single matching open ID in the same area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MalformedAnchor {
    /// Path relative to the scan root, always with `/` separators.
    pub path: String,
    /// 1-based line number.
    pub line: u64,
    /// 1-based character column where the marker starts.
    pub column: u64,
    /// `TODO`, `FIXME` or `HACK`.
    pub kind: String,
    /// The text between the parentheses, which is not a valid ID.
    pub id: String,
    /// What follows the marker on the same line, without the leading `:` and
    /// without a trailing comment closer.
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Scan {
    /// Sorted by path, line and column.
    pub anchors: Vec<Anchor>,
    /// Anchor-shaped IDs with one character outside the alphabet, sorted by
    /// path, line and column. Most are unrelated labels, not typos.
    pub malformed: Vec<MalformedAnchor>,
    /// Files or folders that could not be read. The scan goes on without them.
    pub warnings: Vec<String>,
    /// Every file the scanner read, sorted, including the ones with no anchor.
    /// `review` uses it to apply the same ignore rules to removed anchors.
    pub files: Vec<String>,
}

/// Scans every file under `root` that `.gitignore` and `.ignore` don't
/// exclude, including hidden files, skipping `.git`, binary files and the
/// `TONKA` directory.
pub fn scan(root: &Path) -> Scan {
    run_walker(root, walker(root, None, true))
}

/// Scans only the given paths, relative to `root`. Used by `lint --changed`
/// so a one-file change doesn't walk the whole repository.
///
/// The walk starts at `root` and is pruned to the targets' ancestors. Adding
/// the files as walk roots would search them even when `.gitignore`, `.ignore`
/// or a `TONKA` directory excludes them, because the walker only applies
/// ignore rules below its roots. Starting at `root` keeps the same exclusions
/// as a full scan, nested ignore files included, without reading unrelated
/// directories.
pub fn scan_paths(root: &Path, paths: &[String]) -> Scan {
    scan_selected(root, paths, true)
}

/// A temporary copy of HEAD must not inherit exclusions from its parent
/// directory or the local user's global Git configuration.
pub(crate) fn scan_snapshot(root: &Path, paths: &[String]) -> Scan {
    scan_selected(root, paths, false)
}

fn scan_selected(root: &Path, paths: &[String], local_ignores: bool) -> Scan {
    let items_prefix = format!("{FILE_NAME}/");
    let targets: HashSet<PathBuf> = paths
        .iter()
        .filter(|path| {
            !path.is_empty()
                && path.as_str() != FILE_NAME
                && !path.starts_with(items_prefix.as_str())
        })
        .map(|path| root.join(path))
        .collect();
    if targets.is_empty() {
        return Scan::default();
    }

    run_walker(root, walker(root, Some(targets), local_ignores))
}

pub(crate) fn walker(
    root: &Path,
    targets: Option<HashSet<PathBuf>>,
    local_ignores: bool,
) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .parents(local_ignores)
        .git_global(local_ignores)
        .require_git(false);
    let mut ancestors = HashSet::new();
    let all = targets.is_none();
    let targets = targets.unwrap_or_default();
    for target in &targets {
        for dir in target.ancestors().skip(1) {
            if dir == root || !ancestors.insert(dir.to_path_buf()) {
                break;
            }
        }
    }
    let directories: HashSet<_> = targets
        .iter()
        .filter(|path| path.is_dir())
        .cloned()
        .collect();
    builder.filter_entry(move |entry| {
        if entry.file_name() == ".git" || entry.file_name() == FILE_NAME {
            return false;
        }
        let path = entry.path();
        all || entry.depth() == 0
            || targets.contains(path)
            || ancestors.contains(path)
            || (!directories.is_empty() && path.ancestors().any(|dir| directories.contains(dir)))
    });
    builder
}

fn run_walker(root: &Path, builder: WalkBuilder) -> Scan {
    let matcher = RegexMatcher::new(LOOKALIKE_PATTERN).expect("the anchor pattern is valid");
    let regex = &*LOOKALIKE;
    let anchors = Mutex::new(Vec::new());
    let malformed = Mutex::new(Vec::new());
    let warnings = Mutex::new(Vec::new());
    let files = Mutex::new(Vec::new());

    builder.build_parallel().run(|| {
        let matcher = matcher.clone();
        let regex = regex.clone();
        let anchors = &anchors;
        let malformed = &malformed;
        let warnings = &warnings;
        let files = &files;
        let mut searcher = SearcherBuilder::new()
            .binary_detection(BinaryDetection::quit(0))
            .line_number(true)
            .build();
        Box::new(move |entry| {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    warnings.lock().unwrap().push(err.to_string());
                    return WalkState::Continue;
                }
            };
            let is_file = entry.file_type().is_some_and(|t| t.is_file());
            if !is_file || entry.file_name() == FILE_NAME {
                return WalkState::Continue;
            }
            let path = relative_path(root, entry.path());
            let mut sink = Collector {
                regex: &regex,
                path: &path,
                found: Vec::new(),
                malformed: Vec::new(),
                binary: false,
            };
            match searcher.search_path(&matcher, entry.path(), &mut sink) {
                Ok(()) if !sink.binary => {
                    files.lock().unwrap().push(path.clone());
                    if !sink.found.is_empty() {
                        anchors.lock().unwrap().extend(sink.found);
                    }
                    if !sink.malformed.is_empty() {
                        malformed.lock().unwrap().extend(sink.malformed);
                    }
                }
                Ok(()) => {}
                Err(err) => warnings.lock().unwrap().push(format!("{path}: {err}")),
            }
            WalkState::Continue
        })
    });

    let mut anchors = anchors.into_inner().unwrap();
    anchors.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    let mut malformed = malformed.into_inner().unwrap();
    malformed.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    let mut warnings = warnings.into_inner().unwrap();
    warnings.sort();
    let mut files = files.into_inner().unwrap();
    files.sort();
    Scan {
        anchors,
        malformed,
        warnings,
        files,
    }
}

struct Collector<'a> {
    regex: &'a Regex,
    path: &'a str,
    found: Vec<Anchor>,
    malformed: Vec<MalformedAnchor>,
    binary: bool,
}

impl Sink for Collector<'_> {
    type Error = io::Error;

    fn matched(&mut self, _: &Searcher, line: &SinkMatch<'_>) -> Result<bool, io::Error> {
        let line_number = line.line_number().unwrap_or(0);
        let (anchors, malformed) = line_anchors(self.path, line_number, line.bytes(), self.regex);
        self.found.extend(anchors);
        self.malformed.extend(malformed);
        Ok(true)
    }

    fn binary_data(&mut self, _: &Searcher, _: u64) -> Result<bool, io::Error> {
        self.binary = true;
        Ok(false)
    }
}

/// The valid anchors and the malformed anchors on one line. The walker and
/// `anchors_in_line` share it so columns and text stay identical.
fn line_anchors(
    path: &str,
    line: u64,
    bytes: &[u8],
    regex: &Regex,
) -> (Vec<Anchor>, Vec<MalformedAnchor>) {
    let matches: Vec<_> = regex.captures_iter(bytes).collect();
    let mut found = Vec::new();
    let mut malformed = Vec::new();
    for (i, caps) in matches.iter().enumerate() {
        let whole = caps.get(0).expect("group 0 always exists");
        let column = String::from_utf8_lossy(&bytes[..whole.start()])
            .chars()
            .count() as u64
            + 1;
        // The text runs until the next anchor on the same line, if any.
        let text_end = matches
            .get(i + 1)
            .and_then(|next| next.get(0))
            .map_or(bytes.len(), |next| next.start());
        // Both groups only match ASCII, so they are valid UTF-8.
        let kind = String::from_utf8_lossy(&caps[1]).into_owned();
        let raw_id = String::from_utf8_lossy(&caps[2]);
        let text = anchor_text(&bytes[whole.end()..text_end]);
        match Id::parse(&raw_id) {
            Some(id) => found.push(Anchor {
                path: path.to_owned(),
                line,
                column,
                kind,
                id,
                text,
            }),
            None if typo_position(&raw_id).is_some() => malformed.push(MalformedAnchor {
                path: path.to_owned(),
                line,
                column,
                kind,
                id: raw_id.into_owned(),
                text,
            }),
            None => {}
        }
    }
    (found, malformed)
}

/// The valid anchors on one line of `path`, with the same columns, kinds and
/// text `scan` would report. Used by `review` on the lines a diff removed.
pub fn anchors_in_line(path: &str, line: u64, text: &str) -> Vec<Anchor> {
    line_anchors(path, line, text.as_bytes(), &LOOKALIKE).0
}

fn anchor_text(rest: &[u8]) -> String {
    let text = String::from_utf8_lossy(rest);
    let mut text = text.trim();
    text = text.strip_prefix(':').unwrap_or(text).trim_start();
    for closer in COMMENT_CLOSERS {
        if let Some(stripped) = text.strip_suffix(closer) {
            text = stripped.trim_end();
            break;
        }
    }
    text.to_owned()
}

/// Byte offset in the full ID of the sole invalid suffix character, if any.
pub(crate) fn typo_position(s: &str) -> Option<usize> {
    let (area, suffix) = s.split_once('-')?;
    if !id::is_area(area)
        || suffix.len() != id::SUFFIX_LEN
        || !suffix.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    let mut invalid = suffix
        .bytes()
        .enumerate()
        .filter(|(_, b)| !id::ALPHABET.contains(b));
    let (index, _) = invalid.next()?;
    invalid.next().is_none().then_some(area.len() + 1 + index)
}

pub(crate) fn relative_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn snapshot_keeps_nested_ignores_but_skips_parent_rules() {
        let parent = tempfile::tempdir().unwrap();
        let root = parent.path().join("repo");
        let src = root.join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(parent.path().join(".ignore"), "local.rs\n").unwrap();
        fs::write(src.join(".ignore"), "ignored.rs\n").unwrap();
        for name in ["local.rs", "ignored.rs", "other.rs"] {
            fs::write(src.join(name), "fn main() {}").unwrap();
        }
        let paths = ["src/local.rs".to_owned(), "src/ignored.rs".to_owned()];
        assert!(scan_paths(&root, &paths).files.is_empty());
        assert_eq!(scan_snapshot(&root, &paths).files, ["src/local.rs"]);
    }
}
