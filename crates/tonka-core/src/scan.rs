//! The anchor scanner. One regex over every text file that is not ignored,
//! with no attempt to understand comment syntax. See ADR-0002.

use std::io;
use std::path::Path;
use std::sync::Mutex;

use grep_regex::RegexMatcher;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkMatch};
use ignore::{WalkBuilder, WalkState};
use regex::bytes::Regex;

use crate::id::Id;
use crate::items::FILE_NAME;

/// The anchor regex from ADR-0002. Changing it changes what counts as an
/// anchor in other people's code.
pub const ANCHOR_PATTERN: &str = r"\b(TODO|FIXME|HACK)\(([a-z][a-z0-9]*-[0-9a-hjkmnp-tv-z]{4})\)";

/// Comment closers stripped from the end of an anchor's text.
const COMMENT_CLOSERS: &[&str] = &["*/", "-->"];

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

#[derive(Debug, Default)]
pub struct Scan {
    /// Sorted by path, line and column.
    pub anchors: Vec<Anchor>,
    /// Files or folders that could not be read. The scan goes on without them.
    pub warnings: Vec<String>,
}

/// Scans every file under `root` that `.gitignore` and `.ignore` don't
/// exclude, including hidden files, skipping `.git`, binary files and the
/// `TONKA` directory.
pub fn scan(root: &Path) -> Scan {
    run_walker(WalkBuilder::new(root), root)
}

/// Scans only the given paths, relative to `root`. Used by `lint --changed`
/// so a one-file change doesn't walk the whole repository.
pub fn scan_paths(root: &Path, paths: &[String]) -> Scan {
    let items_prefix = format!("{FILE_NAME}/");
    let mut paths = paths.iter().filter(|path| {
        !path.is_empty() && path.as_str() != FILE_NAME && !path.starts_with(items_prefix.as_str())
    });
    let Some(first) = paths.next() else {
        return Scan::default();
    };
    let mut builder = WalkBuilder::new(root.join(first.as_str()));
    for path in paths {
        builder.add(root.join(path.as_str()));
    }
    run_walker(builder, root)
}

fn run_walker(mut builder: WalkBuilder, root: &Path) -> Scan {
    builder
        .hidden(false)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git" && entry.file_name() != FILE_NAME);
    let matcher = RegexMatcher::new(ANCHOR_PATTERN).expect("the anchor pattern is valid");
    let regex = Regex::new(ANCHOR_PATTERN).expect("the anchor pattern is valid");
    let anchors = Mutex::new(Vec::new());
    let warnings = Mutex::new(Vec::new());

    builder.build_parallel().run(|| {
        let matcher = matcher.clone();
        let regex = regex.clone();
        let anchors = &anchors;
        let warnings = &warnings;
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
                binary: false,
            };
            match searcher.search_path(&matcher, entry.path(), &mut sink) {
                Ok(()) if !sink.binary && !sink.found.is_empty() => {
                    anchors.lock().unwrap().extend(sink.found);
                }
                Ok(()) => {}
                Err(err) => warnings.lock().unwrap().push(format!("{path}: {err}")),
            }
            WalkState::Continue
        })
    });

    let mut anchors = anchors.into_inner().unwrap();
    anchors.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    let mut warnings = warnings.into_inner().unwrap();
    warnings.sort();
    Scan { anchors, warnings }
}

struct Collector<'a> {
    regex: &'a Regex,
    path: &'a str,
    found: Vec<Anchor>,
    binary: bool,
}

impl Sink for Collector<'_> {
    type Error = io::Error;

    fn matched(&mut self, _: &Searcher, line: &SinkMatch<'_>) -> Result<bool, io::Error> {
        let bytes = line.bytes();
        let line_number = line.line_number().unwrap_or(0);
        let matches: Vec<_> = self.regex.captures_iter(bytes).collect();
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
            let id = Id::parse(&String::from_utf8_lossy(&caps[2]))
                .expect("the anchor pattern only matches valid IDs");
            self.found.push(Anchor {
                path: self.path.to_owned(),
                line: line_number,
                column,
                kind,
                id,
                text: anchor_text(&bytes[whole.end()..text_end]),
            });
        }
        Ok(true)
    }

    fn binary_data(&mut self, _: &Searcher, _: u64) -> Result<bool, io::Error> {
        self.binary = true;
        Ok(false)
    }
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

fn relative_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
