//! `tonka adopt`: give plain TODOs an ID.
//!
//! Reads every text file under a target that the scanner would read, finds
//! the `TODO` markers that are not already anchors, and plans one item per
//! marker. The plan is read-only; only `--write` rewrites the source files and
//! creates the item files.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use ignore::WalkBuilder;

use crate::git::Git;
use crate::history::ItemsHistory;
use crate::id::{self, Id};
use crate::items::{FILE_NAME, Item};
use crate::workspace::Workspace;
use crate::{Error, Result, atomic, comment};

/// Context lines before and after each change in a unified diff.
const CONTEXT: usize = 3;

/// Comment closers stripped from the end of an adopted title.
const COMMENT_CLOSERS: &[&str] = &["*/", "-->"];

const UTF8_BOM: &[u8] = &[0xef, 0xbb, 0xbf];
const UTF16LE_BOM: &[u8] = &[0xff, 0xfe];
const UTF16BE_BOM: &[u8] = &[0xfe, 0xff];

#[derive(Clone, Debug)]
pub struct Options<'a> {
    /// File or directory relative to the workspace root. `None` is the whole
    /// repository.
    pub path: Option<&'a str>,
    /// Area for every new item. `None` derives one per file path.
    pub area: Option<&'a str>,
    /// Rewrite the source files and create the item files.
    pub write: bool,
    /// Match `TODO` anywhere as text, instead of only inside comments.
    pub text: bool,
}

#[derive(Clone, Debug)]
pub struct Report {
    /// The requested mode, not proof that anything was written.
    pub write: bool,
    /// Sorted by path, then line.
    pub items: Vec<AdoptedItem>,
    /// One diff per changed file, sorted by path. Present in both modes.
    pub files: Vec<FileDiff>,
    /// Binary files skipped within the requested scope, in path order.
    pub binaries: Vec<String>,
    /// Files the scan or the decoder could not read.
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct AdoptedItem {
    pub id: Id,
    pub area: String,
    pub title: String,
    /// Relative to the workspace root, with `/` separators.
    pub path: String,
    /// 1-based line number.
    pub line: u64,
}

#[derive(Clone, Debug)]
pub struct FileDiff {
    /// Relative to the workspace root, with `/` separators.
    pub path: String,
    /// A unified diff with three context lines, without a trailing blank line.
    pub diff: String,
}

/// Adopts the plain TODOs under `options.path`, or reports what it would do.
pub fn run(workspace: &Workspace, git: &dyn Git, options: Options<'_>) -> Result<Report> {
    if let Some(area) = options.area
        && !id::is_area(area)
    {
        return Err(id::invalid_area(area));
    }
    if let Some(path) = options.path {
        validate_target(workspace.root(), path)?;
    }

    // One scan and one history read for every ID generated in this run.
    let scan = workspace.scan();
    // A read failure hides files from the scanner, so it can hide anchors and
    // make the plan incomplete. A binary or badly encoded file is a skip the
    // scanner also makes; it only keeps that file out of the plan.
    if options.write && !scan.warnings.is_empty() {
        return Err(Error::invalid(format!(
            "cannot write, the scan reported warnings:\n  {}",
            scan.warnings.join("\n  ")
        )));
    }
    let mut warnings = scan.warnings;
    let mut binaries = Vec::new();
    let mut taken: HashSet<String> = workspace
        .load_items()?
        .map(|items| {
            items
                .stored()
                .map(|stored| stored.item.id.to_string())
                .collect()
        })
        .unwrap_or_default();
    taken.extend(scan.anchors.into_iter().map(|anchor| anchor.id.to_string()));
    taken.extend(
        ItemsHistory::read(git, None)?
            .ever_added()
            .into_iter()
            .map(|id| id.to_string()),
    );

    let fallback_area = fallback_area(workspace.root());
    let (paths, walk_warnings) = walk_files(workspace.root(), options.path);
    if options.write && !walk_warnings.is_empty() {
        return Err(Error::invalid(format!(
            "cannot read adoption targets:\n  {}",
            walk_warnings.join("\n  ")
        )));
    }
    warnings.extend(walk_warnings);

    let mut planned_files = Vec::new();
    let mut adopted = Vec::new();
    let mut new_items = Vec::new();
    let mut unsupported = Vec::new();

    for path in paths {
        let absolute = workspace.root().join(&path);
        let bytes = match fs::read(&absolute) {
            Ok(bytes) => bytes,
            Err(err) if options.write => return Err(Error::io(&absolute, err)),
            Err(err) => {
                warnings.push(format!("{path}: {err}"));
                continue;
            }
        };
        let source = match SourceFile::from_bytes(bytes) {
            Ok(source) => source,
            Err(DecodeError::Binary) => {
                binaries.push(path);
                continue;
            }
            Err(DecodeError::Invalid(encoding)) => {
                warnings.push(format!("{path}: not valid {encoding}"));
                continue;
            }
        };
        // Most files have no marker at all: skip the lexer for them.
        if !source.text.contains("TODO") {
            continue;
        }
        let syntax = comment::syntax_for(&path);
        if syntax.is_none() && !options.text {
            if has_plain_todo(&source.text) {
                unsupported.push(path.clone());
            }
            continue;
        }
        let spans = if options.text {
            None
        } else {
            syntax.map(|syntax| comment::spans(&source.text, syntax))
        };
        let todos = plain_todos(&source.text, &path, spans.as_deref());
        if todos.is_empty() {
            continue;
        }
        let area = match options.area {
            Some(area) => area.to_owned(),
            None => path_area(&path).unwrap_or_else(|| fallback_area.clone()),
        };

        let mut ids = Vec::with_capacity(todos.len());
        for _ in &todos {
            let id = Id::generate(&area, |candidate| taken.contains(candidate))?;
            taken.insert(id.to_string());
            ids.push(id);
        }
        for (todo, id) in todos.iter().zip(&ids) {
            let item = Item::new(id.clone(), &todo.title, &[], None)?;
            adopted.push(AdoptedItem {
                id: id.clone(),
                area: area.clone(),
                title: item.title.clone(),
                path: path.clone(),
                line: todo.line,
            });
            new_items.push(item);
        }
        planned_files.push(build_planned_file(path, absolute, source, &todos, &ids));
    }

    if !unsupported.is_empty() {
        unsupported.sort();
        warnings.push(unsupported_warning(&unsupported));
    }

    // Stable, so several TODOs on one line keep their column order.
    adopted.sort_by(|a, b| (a.path.as_str(), a.line).cmp(&(b.path.as_str(), b.line)));
    warnings.sort();

    if options.write && !new_items.is_empty() {
        workspace.write_items(&new_items)?;
        write_sources(workspace, &planned_files, &new_items)?;
    }

    let files = planned_files
        .iter()
        .map(|file| FileDiff {
            path: file.path.clone(),
            diff: file.diff.clone(),
        })
        .collect();

    Ok(Report {
        write: options.write,
        items: adopted,
        files,
        binaries,
        warnings,
    })
}

/// Whether the text has a `TODO` that `adopt` would consider: one that is not
/// already an anchor or a parenthesized note.
fn has_plain_todo(text: &str) -> bool {
    text.split_inclusive('\n').any(|segment| {
        let (content, _) = split_line_ending(segment);
        todo_markers(content)
            .into_iter()
            .any(|offset| !content[offset + 4..].starts_with('('))
    })
}

/// One warning for the files `adopt` could not read, naming a few of them.
fn unsupported_warning(paths: &[String]) -> String {
    let mut sample: Vec<&str> = paths.iter().take(3).map(String::as_str).collect();
    if paths.len() > 3 {
        sample.push("...");
    }
    let (count, verb) = if paths.len() == 1 {
        ("1 file".to_owned(), "was")
    } else {
        (format!("{} files", paths.len()), "were")
    };
    format!(
        "{count} with plain TODOs in a format adopt does not read {verb} skipped: {}; \
         pass --text to scan them as text",
        sample.join(", ")
    )
}

/// Rejects a target outside the root or one that does not exist. The CLI does
/// this too, for a better message; the core keeps the same guarantee.
fn validate_target(root: &Path, path: &str) -> Result<()> {
    let target = Path::new(path);
    if target.is_absolute()
        || target
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(Error::invalid("path is outside the repository"));
    }
    if !root.join(target).exists() {
        return Err(Error::invalid(format!("path {path:?} does not exist")));
    }
    Ok(())
}

/// The area for a file path: the first non-container folder above it.
fn path_area(path: &str) -> Option<String> {
    let parent = Path::new(path).parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    id::derive_area(parent)
}

/// The repository folder name, normalized, then `misc`.
fn fallback_area(root: &Path) -> String {
    root.file_name()
        .and_then(|name| id::normalize_area(&name.to_string_lossy()))
        .unwrap_or_else(|| "misc".to_owned())
}

/// Every file the scanner would read under the target, relative to the root,
/// sorted. A file target keeps its ancestors so ignore rules still apply.
fn walk_files(root: &Path, target: Option<&str>) -> (Vec<String>, Vec<String>) {
    let target_path = target.map(|path| root.join(path));
    let target_is_dir = target_path.as_deref().is_some_and(Path::is_dir);
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .require_git(false)
        .filter_entry(move |entry| {
            let name = entry.file_name();
            if name == ".git" || name == FILE_NAME {
                return false;
            }
            let Some(target) = &target_path else {
                return true;
            };
            let path = entry.path();
            if target_is_dir {
                path.starts_with(target) || target.starts_with(path)
            } else {
                target.starts_with(path)
            }
        });

    let mut files = Vec::new();
    let mut warnings = Vec::new();
    for entry in builder.build() {
        match entry {
            Ok(entry) => {
                if entry.file_type().is_some_and(|kind| kind.is_file()) {
                    files.push(relative_path(root, entry.path()));
                }
            }
            Err(err) => warnings.push(err.to_string()),
        }
    }
    files.sort();
    (files, warnings)
}

fn relative_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// One file's bytes, decoded exactly once.
struct SourceFile {
    encoding: Encoding,
    bytes: Vec<u8>,
    text: String,
}

impl SourceFile {
    fn from_bytes(bytes: Vec<u8>) -> std::result::Result<SourceFile, DecodeError> {
        let (encoding, text) = decode(&bytes)?;
        Ok(SourceFile {
            encoding,
            bytes,
            text,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Encoding::Utf8 => text.as_bytes().to_vec(),
            Encoding::Utf8Bom => {
                let mut bytes = UTF8_BOM.to_vec();
                bytes.extend_from_slice(text.as_bytes());
                bytes
            }
            Encoding::Utf16Le => encode_utf16(text, UTF16LE_BOM, u16::to_le_bytes),
            Encoding::Utf16Be => encode_utf16(text, UTF16BE_BOM, u16::to_be_bytes),
        }
    }
}

fn encode_utf16(text: &str, bom: &[u8], to_bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(bom.len() + text.len() * 2);
    bytes.extend_from_slice(bom);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&to_bytes(unit));
    }
    bytes
}

#[derive(Debug, PartialEq, Eq)]
enum DecodeError {
    Binary,
    Invalid(&'static str),
}

fn decode(bytes: &[u8]) -> std::result::Result<(Encoding, String), DecodeError> {
    if let Some(rest) = bytes.strip_prefix(UTF8_BOM) {
        if rest.contains(&0) {
            return Err(DecodeError::Binary);
        }
        let text = std::str::from_utf8(rest).map_err(|_| DecodeError::Invalid("UTF-8"))?;
        return Ok((Encoding::Utf8Bom, text.to_owned()));
    }
    if let Some(rest) = bytes.strip_prefix(UTF16LE_BOM) {
        return decode_utf16(rest, Encoding::Utf16Le, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(UTF16BE_BOM) {
        return decode_utf16(rest, Encoding::Utf16Be, u16::from_be_bytes);
    }
    if bytes.contains(&0) {
        return Err(DecodeError::Binary);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| DecodeError::Invalid("UTF-8"))?;
    Ok((Encoding::Utf8, text.to_owned()))
}

fn decode_utf16(
    bytes: &[u8],
    encoding: Encoding,
    from_bytes: fn([u8; 2]) -> u16,
) -> std::result::Result<(Encoding, String), DecodeError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(DecodeError::Invalid("UTF-16"));
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| from_bytes(*pair))
        .collect();
    let text = String::from_utf16(&units).map_err(|_| DecodeError::Invalid("UTF-16"))?;
    if text.contains('\0') {
        return Err(DecodeError::Binary);
    }
    Ok((encoding, text))
}

/// One `TODO` to adopt, before it has an ID.
struct Todo {
    line: u64,
    line_index: usize,
    /// Byte offset of the marker in the decoded line.
    offset: usize,
    title: String,
}

/// The plain TODOs in a decoded file. Anchors and parenthesized notes are
/// skipped; every other uppercase `TODO` is one. With `spans`, only the ones
/// inside a comment count, so a string, a regex or an identifier is left alone.
fn plain_todos(text: &str, path: &str, spans: Option<&[comment::Span]>) -> Vec<Todo> {
    let mut todos = Vec::new();
    let mut line_start = 0;
    for (line_index, segment) in text.split_inclusive('\n').enumerate() {
        let (content, _) = split_line_ending(segment);
        let markers = todo_markers(content);
        for (index, &offset) in markers.iter().enumerate() {
            if content[offset + 4..].starts_with('(') {
                continue;
            }
            if let Some(spans) = spans
                && comment::kind_at(spans, line_start + offset) != Some(comment::Kind::Comment)
            {
                continue;
            }
            let end = markers.get(index + 1).copied().unwrap_or(content.len());
            let line = line_index as u64 + 1;
            let title = title_from(&content[offset + 4..end])
                .unwrap_or_else(|| format!("TODO at {path}:{line}"));
            todos.push(Todo {
                line,
                line_index,
                offset,
                title,
            });
        }
        line_start += segment.len();
    }
    todos
}

/// Byte offsets of every uppercase `TODO` with a word boundary, including the
/// ones followed by `(`: a later marker still ends the text of an earlier one.
fn todo_markers(line: &str) -> Vec<usize> {
    let mut markers = Vec::new();
    for (offset, _) in line.match_indices("TODO") {
        let before_ok = line[..offset]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c));
        let after = line[offset + 4..].chars().next();
        if before_ok && after.is_none_or(|c| !is_word_char(c)) {
            markers.push(offset);
        }
    }
    markers
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Splits a line from `split_inclusive('\n')` into its content and ending.
fn split_line_ending(segment: &str) -> (&str, &str) {
    if let Some(content) = segment.strip_suffix("\r\n") {
        (content, "\r\n")
    } else if let Some(content) = segment.strip_suffix('\n') {
        (content, "\n")
    } else {
        (segment, "")
    }
}

/// The text after a marker, cleaned up for the item title. `None` when
/// nothing is left.
fn title_from(text: &str) -> Option<String> {
    let mut text = text.trim();
    if let Some(rest) = text.strip_prefix(':') {
        text = rest.trim_start();
    }
    for closer in COMMENT_CLOSERS {
        if let Some(stripped) = text.strip_suffix(closer) {
            text = stripped.trim_end();
            break;
        }
    }
    // A standalone pipe separates the description in an item file.
    let title = text
        .split_whitespace()
        .map(|word| if word == "|" { "-" } else { word })
        .collect::<Vec<_>>()
        .join(" ");
    (!title.is_empty()).then_some(title)
}

struct PlannedFile {
    path: String,
    absolute: PathBuf,
    original: Vec<u8>,
    new_bytes: Vec<u8>,
    diff: String,
}

/// Applies every ID to its line and keeps all the other bytes, line endings
/// included.
fn build_planned_file(
    path: String,
    absolute: PathBuf,
    source: SourceFile,
    todos: &[Todo],
    ids: &[Id],
) -> PlannedFile {
    let SourceFile {
        encoding,
        bytes,
        text,
    } = source;
    let mut old_lines = Vec::new();
    let mut new_lines = Vec::new();
    let mut new_text = String::with_capacity(text.len() + todos.len() * 10);
    let mut next_todo = 0;

    for (line_index, segment) in text.split_inclusive('\n').enumerate() {
        let (content, ending) = split_line_ending(segment);
        let start = next_todo;
        while next_todo < todos.len() && todos[next_todo].line_index == line_index {
            next_todo += 1;
        }
        let line_todos = &todos[start..next_todo];
        old_lines.push(content.to_owned());
        if line_todos.is_empty() {
            new_lines.push(content.to_owned());
            new_text.push_str(segment);
            continue;
        }

        let mut new_content = String::with_capacity(content.len() + line_todos.len() * 10);
        let mut last = 0;
        for (index, todo) in line_todos.iter().enumerate() {
            let id = &ids[start + index];
            new_content.push_str(&content[last..todo.offset + 4]);
            new_content.push('(');
            new_content.push_str(id.as_str());
            new_content.push(')');
            last = todo.offset + 4;
        }
        new_content.push_str(&content[last..]);
        new_lines.push(new_content.clone());
        new_text.push_str(&new_content);
        new_text.push_str(ending);
    }

    let new_bytes = encoding.encode(&new_text);
    let diff = unified_diff(&path, &old_lines, &new_lines);
    PlannedFile {
        path,
        absolute,
        original: bytes,
        new_bytes,
        diff,
    }
}

/// Writes the item files, then the source files. Any failure after the item
/// files exist puts back the sources this run wrote and removes the item files
/// it created. Nothing is ever restored or removed blindly: a file that no
/// longer holds the bytes this run wrote is someone else's and is kept.
fn write_sources(workspace: &Workspace, files: &[PlannedFile], items: &[Item]) -> Result<()> {
    let mut written: Vec<&PlannedFile> = Vec::new();
    let mut failure = None;
    for file in files {
        // Re-read right before replacing, so an edit made during the scan is
        // never lost.
        match atomic::replace_if_unchanged(&file.absolute, Some(&file.original), &file.new_bytes) {
            Ok(()) => written.push(file),
            Err(atomic::ReplaceError::Changed) => {
                failure = Some(Error::invalid(format!(
                    "{} changed during adopt, review the file and retry",
                    file.path
                )));
                break;
            }
            Err(atomic::ReplaceError::Io(err)) => {
                failure = Some(Error::io(Path::new(&file.path), err));
                break;
            }
        }
    }
    let Some(err) = failure else {
        return Ok(());
    };

    let (kept, mut problems) = restore_sources(&written);
    problems.extend(remove_items(workspace, items));

    if problems.is_empty() && kept.is_empty() {
        return Err(err);
    }
    let mut message = err.to_string();
    if !kept.is_empty() {
        message.push_str(&format!(
            "; kept later changes in {}: their anchors now point at removed items, \
             review the files and run adopt again",
            kept.join(", ")
        ));
    }
    if !problems.is_empty() {
        message.push_str(&format!("; rollback failed: {}", problems.join("; ")));
    }
    Err(Error::invalid(message))
}

/// Puts back the sources this run wrote, newest first. Returns the paths that
/// were kept because someone edited them after the write, and the problems
/// that stopped a restore.
fn restore_sources(written: &[&PlannedFile]) -> (Vec<String>, Vec<String>) {
    let mut kept = Vec::new();
    let mut problems = Vec::new();
    for file in written.iter().rev() {
        match fs::read(&file.absolute) {
            // Still exactly what this run wrote: safe to undo.
            Ok(current) if current == file.new_bytes => {
                if let Err(err) = atomic::replace(&file.absolute, &file.original) {
                    problems.push(format!("could not restore {}: {err}", file.path));
                }
            }
            // Already back to the original, nothing to do.
            Ok(current) if current == file.original => {}
            // Someone edited it after adopt wrote it. Keep their work.
            Ok(_) => kept.push(file.path.clone()),
            Err(err) => problems.push(format!(
                "could not check {} while restoring: {err}",
                file.path
            )),
        }
    }
    (kept, problems)
}

/// Removes the item files this run created, but only while they still hold
/// the line this run wrote.
fn remove_items(workspace: &Workspace, items: &[Item]) -> Vec<String> {
    let mut problems = Vec::new();
    for item in items {
        let path = workspace.item_path(&item.id);
        let name = format!("{FILE_NAME}/{}", item.id);
        let expected = item.file_bytes();
        match fs::read(&path) {
            Ok(current) if current == expected => {
                if let Err(err) = fs::remove_file(&path) {
                    problems.push(format!("could not remove {name}: {err}"));
                }
            }
            Ok(_) => problems.push(format!("kept {name}: it changed after adopt wrote it")),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => problems.push(format!("could not check {name}: {err}")),
        }
    }
    problems
}
/// A unified diff of two versions with the same number of lines. Only
/// substitutions are expected; changed runs print every `-` line before the
/// matching `+` lines.
fn unified_diff(path: &str, old: &[String], new: &[String]) -> String {
    debug_assert_eq!(old.len(), new.len());
    let changed: Vec<usize> = old
        .iter()
        .zip(new)
        .enumerate()
        .filter(|(_, (before, after))| before != after)
        .map(|(index, _)| index)
        .collect();
    let mut diff = format!("--- a/{path}\n+++ b/{path}\n");
    if changed.is_empty() {
        return diff;
    }

    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for &line in &changed {
        match hunks.last_mut() {
            Some((_, end)) if line - *end <= CONTEXT * 2 => *end = line + 1,
            _ => hunks.push((line, line + 1)),
        }
    }

    for (first, last) in hunks {
        let start = first.saturating_sub(CONTEXT);
        let end = (last + CONTEXT).min(old.len());
        diff.push_str(&hunk_header(start + 1, end - start));
        let mut index = start;
        while index < end {
            if old[index] == new[index] {
                push_diff_line(&mut diff, ' ', &old[index]);
                index += 1;
                continue;
            }
            let run = index;
            while index < end && old[index] != new[index] {
                index += 1;
            }
            for line in &old[run..index] {
                push_diff_line(&mut diff, '-', line);
            }
            for line in &new[run..index] {
                push_diff_line(&mut diff, '+', line);
            }
        }
    }
    diff
}

/// Both ranges are equal because only substitutions are diffed. A count of
/// one is omitted, as `git diff` does.
fn hunk_header(start: usize, count: usize) -> String {
    if count == 1 {
        format!("@@ -{start} +{start} @@\n")
    } else {
        format!("@@ -{start},{count} +{start},{count} @@\n")
    }
}

fn push_diff_line(out: &mut String, prefix: char, line: &str) {
    out.push(prefix);
    out.push_str(line.strip_suffix('\r').unwrap_or(line));
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeGit;

    /// Builds an anchor without writing the literal pattern in this source,
    /// so the repository's own scanner does not treat the fixture as work.
    fn marker(kind: &str, id: &str, text: &str) -> String {
        format!("{kind}({id}){text}")
    }

    fn workspace(files: &[(&str, Vec<u8>)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("TONKA")).unwrap();
        fs::write(dir.path().join("TONKA/README"), "# tonka 2\n").unwrap();
        for (path, bytes) in files {
            let path = dir.path().join(path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, bytes).unwrap();
        }
        dir
    }

    fn run_on(dir: &Path, options: Options<'_>) -> Result<Report> {
        run(&Workspace::new(dir), &FakeGit::default(), options)
    }

    fn strings(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_owned()).collect()
    }

    #[test]
    fn encodings_round_trip_with_their_bom_and_surrogates() {
        let sample = "first\r\nsecond 😀\r\n";
        for encoding in [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
        ] {
            let bytes = encoding.encode(sample);
            let (decoded, text) = decode(&bytes).unwrap();
            assert_eq!(decoded, encoding);
            assert_eq!(text, sample);
            assert_eq!(decoded.encode(&text), bytes);
        }
        assert_eq!(&Encoding::Utf8.encode("t")[..], b"t");
        assert_eq!(&Encoding::Utf8Bom.encode("t")[..3], UTF8_BOM);
        assert_eq!(&Encoding::Utf16Le.encode("t")[..2], UTF16LE_BOM);
        assert_eq!(&Encoding::Utf16Be.encode("t")[..2], UTF16BE_BOM);
    }

    #[test]
    fn rejects_binary_files_and_invalid_text() {
        assert_eq!(decode(b"abc\0def").unwrap_err(), DecodeError::Binary);
        assert_eq!(
            decode(&[0x80, 0x81]).unwrap_err(),
            DecodeError::Invalid("UTF-8")
        );
        assert_eq!(
            decode(b"\xff\xfe\x00").unwrap_err(),
            DecodeError::Invalid("UTF-16")
        );
        // An unpaired high surrogate is not valid UTF-16.
        assert_eq!(
            decode(b"\xff\xfe\x00\xd8").unwrap_err(),
            DecodeError::Invalid("UTF-16")
        );
    }

    #[test]
    fn titles_drop_the_colon_closers_and_the_description_separator() {
        assert_eq!(
            title_from(": validate challenge */").as_deref(),
            Some("validate challenge")
        );
        assert_eq!(
            title_from(": remove the old flag -->").as_deref(),
            Some("remove the old flag")
        );
        assert_eq!(title_from(": a | b").as_deref(), Some("a - b"));
        assert_eq!(
            title_from("  spaced   out  ").as_deref(),
            Some("spaced out")
        );
        assert_eq!(title_from("   ").as_deref(), None);
        assert_eq!(title_from(": */").as_deref(), None);
    }

    #[test]
    fn finds_plain_todos_and_skips_anchors_and_parenthesized_notes() {
        let anchor = marker("TODO", "auth-7f3k", ": anchored");
        let malformed = marker("TODO", "auth-7f3i", ": typo");
        let note = marker("TODO", "note", ": note");
        let line = format!("// TODO: first {anchor} TODO: second {malformed} {note} TODO: third");
        let todos = plain_todos(&line, "src/a.ts", None);
        let titles: Vec<_> = todos.iter().map(|todo| todo.title.as_str()).collect();
        assert_eq!(titles, ["first", "second", "third"]);
        assert_eq!(
            todos.iter().map(|todo| todo.line).collect::<Vec<_>>(),
            [1, 1, 1]
        );
        let offsets: Vec<_> = todos.iter().map(|todo| todo.offset).collect();
        assert!(offsets.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn ignores_lowercase_todos_and_embedded_words() {
        let todos = plain_todos(
            "todo: no\nTODOS no\nxTODO no\n_TODO no\nTODO yes\n",
            "a",
            None,
        );
        assert_eq!(todos.len(), 1);
        assert_eq!(todos[0].title, "yes");
        assert_eq!(todos[0].line, 5);
    }

    #[test]
    fn keeps_several_todos_per_line_and_their_line_numbers() {
        let todos = plain_todos("TODO one TODO two\nTODO three\n", "a", None);
        let rows: Vec<_> = todos
            .iter()
            .map(|todo| (todo.line, todo.title.as_str()))
            .collect();
        assert_eq!(rows, [(1, "one"), (1, "two"), (2, "three")]);
        assert_eq!(todos[1].offset, 9);
    }

    #[test]
    fn diff_has_three_context_lines_and_groups_a_changed_run() {
        let old = strings(&[
            "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        ]);
        let new = strings(&[
            "one", "two", "three", "FOUR", "FIVE", "six", "seven", "eight", "nine", "ten",
        ]);
        assert_eq!(
            unified_diff("src/a.ts", &old, &new),
            "--- a/src/a.ts\n\
             +++ b/src/a.ts\n\
             @@ -1,8 +1,8 @@\n\
             \x20one\n\
             \x20two\n\
             \x20three\n\
             -four\n\
             -five\n\
             +FOUR\n\
             +FIVE\n\
             \x20six\n\
             \x20seven\n\
             \x20eight\n"
        );
    }

    #[test]
    fn diff_counts_one_line_hunks_without_a_comma() {
        let old = strings(&["one", "two", "three", "four", "five"]);
        let new = strings(&["one", "two", "THREE", "four", "five"]);
        assert_eq!(
            unified_diff("a.ts", &old, &new),
            "--- a/a.ts\n+++ b/a.ts\n@@ -1,5 +1,5 @@\n one\n two\n-three\n+THREE\n four\n five\n"
        );

        let old = strings(&["one"]);
        let new = strings(&["ONE"]);
        assert_eq!(
            unified_diff("a.ts", &old, &new),
            "--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-one\n+ONE\n"
        );
    }

    #[test]
    fn diff_strips_a_carriage_return_but_not_the_file() {
        let old = vec!["// TODO: old\r".to_owned(), "context".to_owned()];
        let new = vec!["// TODO(id): old\r".to_owned(), "context".to_owned()];
        let diff = unified_diff("a.ts", &old, &new);
        assert!(!diff.contains('\r'), "{diff:?}");
    }

    #[test]
    fn dry_run_shows_the_plan_and_leaves_everything_alone() {
        let dir = workspace(&[(
            "auth/src/main.rs",
            b"// TODO: validate challenge\n// context\n".to_vec(),
        )]);
        let workspace = Workspace::new(dir.path());

        let report = run_on(
            dir.path(),
            Options {
                path: None,
                area: Some("auth"),
                write: false,
                text: false,
            },
        )
        .unwrap();

        assert!(!report.write);
        assert_eq!(report.items.len(), 1);
        let item = &report.items[0];
        assert_eq!(item.area, "auth");
        assert_eq!(item.title, "validate challenge");
        assert_eq!(item.path, "auth/src/main.rs");
        assert_eq!(item.line, 1);
        assert!(item.id.as_str().starts_with("auth-"));
        assert_eq!(report.files.len(), 1);
        assert!(
            report.files[0]
                .diff
                .contains("-// TODO: validate challenge")
        );
        assert!(
            report.files[0]
                .diff
                .contains(&format!("+// TODO({}): validate challenge", item.id))
        );
        assert_eq!(
            fs::read(dir.path().join("auth/src/main.rs")).unwrap(),
            b"// TODO: validate challenge\n// context\n"
        );
        assert!(!workspace.item_path(&item.id).exists());
    }

    #[test]
    fn write_creates_the_items_and_the_second_run_finds_nothing() {
        let dir = workspace(&[(
            "auth/src/main.rs",
            b"// TODO: validate challenge\n// context\n".to_vec(),
        )]);
        let workspace = Workspace::new(dir.path());
        let options = Options {
            path: None,
            area: Some("auth"),
            write: true,
            text: false,
        };

        let report = run(&workspace, &FakeGit::default(), options.clone()).unwrap();
        assert!(report.write);
        assert_eq!(report.items.len(), 1);
        let item = &report.items[0];
        assert_eq!(
            fs::read_to_string(dir.path().join("auth/src/main.rs")).unwrap(),
            format!("// TODO({}): validate challenge\n// context\n", item.id)
        );
        assert_eq!(
            fs::read_to_string(workspace.item_path(&item.id)).unwrap(),
            format!("{}  validate challenge\n", item.id)
        );
        // The diff is part of the report in both modes.
        assert_eq!(report.files.len(), 1);

        let second = run(&workspace, &FakeGit::default(), options).unwrap();
        assert!(second.items.is_empty());
        assert!(second.files.is_empty());
        assert_eq!(
            fs::read_to_string(dir.path().join("auth/src/main.rs")).unwrap(),
            format!("// TODO({}): validate challenge\n// context\n", item.id)
        );
        assert_eq!(fs::read_dir(workspace.items_path()).unwrap().count(), 2);
    }

    #[test]
    fn existing_anchors_and_other_markers_are_left_alone() {
        let anchor = marker("TODO", "auth-7f3k", ": anchored");
        let malformed = marker("TODO", "auth-7f3i", ": typo");
        let note = marker("TODO", "note", ": note");
        let content =
            format!("// {anchor}\n// {malformed}\n// {note}\n// FIXME: no\n// HACK: no\n");
        let dir = workspace(&[("src/a.rs", content.clone().into_bytes())]);
        fs::write(dir.path().join("TONKA/auth-7f3k"), "auth-7f3k  Anchored\n").unwrap();

        let report = run_on(
            dir.path(),
            Options {
                path: None,
                area: None,
                write: true,
                text: false,
            },
        )
        .unwrap();

        assert!(report.items.is_empty());
        assert!(report.files.is_empty());
        assert_eq!(
            fs::read_to_string(dir.path().join("src/a.rs")).unwrap(),
            content
        );
    }

    #[test]
    fn a_write_with_nothing_to_adopt_creates_no_items_directory() {
        let dir = tempfile::tempdir().unwrap();
        let content = format!("// {}\n", marker("TODO", "auth-7f3k", ": anchored"));
        fs::write(dir.path().join("notes.md"), content).unwrap();

        let report = run_on(
            dir.path(),
            Options {
                path: None,
                area: None,
                write: true,
                text: false,
            },
        )
        .unwrap();

        assert!(report.items.is_empty());
        assert!(report.files.is_empty());
        assert!(!dir.path().join("TONKA").exists());
    }

    #[test]
    fn derives_an_area_per_path_and_accepts_an_override() {
        let dir = workspace(&[
            (
                "packages/auth/src/login.ts",
                b"// TODO: challenge\n".to_vec(),
            ),
            (
                "packages/billing/src/invoice.ts",
                b"// TODO: totals\n".to_vec(),
            ),
            ("README.md", b"<!-- TODO: root note -->\n".to_vec()),
        ]);
        let repo_area =
            id::normalize_area(&dir.path().file_name().unwrap().to_string_lossy()).unwrap();

        let report = run_on(
            dir.path(),
            Options {
                path: None,
                area: None,
                write: false,
                text: false,
            },
        )
        .unwrap();
        let rows: Vec<_> = report
            .items
            .iter()
            .map(|item| (item.path.as_str(), item.area.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("README.md", repo_area.as_str()),
                ("packages/auth/src/login.ts", "auth"),
                ("packages/billing/src/invoice.ts", "billing"),
            ]
        );

        let report = run_on(
            dir.path(),
            Options {
                path: None,
                area: Some("billing"),
                write: false,
                text: false,
            },
        )
        .unwrap();
        assert!(
            report
                .items
                .iter()
                .all(|item| item.area == "billing" && item.id.as_str().starts_with("billing-"))
        );
    }

    #[test]
    fn a_path_target_limits_the_walk_to_that_file_or_directory() {
        let dir = workspace(&[
            ("src/a.rs", b"// TODO: a\n".to_vec()),
            ("src/b.rs", b"// TODO: b\n".to_vec()),
            ("other/c.rs", b"// TODO: c\n".to_vec()),
        ]);

        let directory = run_on(
            dir.path(),
            Options {
                path: Some("src"),
                area: Some("auth"),
                write: false,
                text: false,
            },
        )
        .unwrap();
        assert_eq!(
            directory
                .items
                .iter()
                .map(|item| item.path.as_str())
                .collect::<Vec<_>>(),
            ["src/a.rs", "src/b.rs"]
        );

        let file = run_on(
            dir.path(),
            Options {
                path: Some("src/b.rs"),
                area: Some("auth"),
                write: false,
                text: false,
            },
        )
        .unwrap();
        assert_eq!(file.items.len(), 1);
        assert_eq!(file.items[0].path, "src/b.rs");
    }

    #[test]
    fn ignored_files_are_not_adopted() {
        let dir = workspace(&[
            (".ignore", b"ignored/\n".to_vec()),
            ("ignored/a.rs", b"// TODO: hidden\n".to_vec()),
            ("src/b.rs", b"// TODO: visible\n".to_vec()),
        ]);

        let report = run_on(
            dir.path(),
            Options {
                path: None,
                area: Some("auth"),
                write: false,
                text: false,
            },
        )
        .unwrap();
        assert_eq!(
            report
                .items
                .iter()
                .map(|item| item.path.as_str())
                .collect::<Vec<_>>(),
            ["src/b.rs"]
        );
    }

    #[test]
    fn crlf_and_utf16_survive_the_rewrite() {
        for encoding in [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
        ] {
            let original = "// TODO: fix the flag\r\n// TODO: second\r\n";
            let dir = workspace(&[("src/a.rs", encoding.encode(original))]);
            let workspace = Workspace::new(dir.path());

            let report = run_on(
                dir.path(),
                Options {
                    path: None,
                    area: Some("auth"),
                    write: true,
                    text: false,
                },
            )
            .unwrap();
            let ids: Vec<_> = report
                .items
                .iter()
                .map(|item| item.id.to_string())
                .collect();
            assert_eq!(ids.len(), 2);
            assert!(!report.files[0].diff.contains('\r'));

            let bytes = fs::read(dir.path().join("src/a.rs")).unwrap();
            let (decoded, text) = decode(&bytes).unwrap();
            assert_eq!(decoded, encoding);
            assert_eq!(
                text,
                format!(
                    "// TODO({}): fix the flag\r\n// TODO({}): second\r\n",
                    ids[0], ids[1]
                )
            );
            assert!(workspace.item_path(&report.items[0].id).exists());
        }
    }

    #[test]
    fn binary_files_are_not_read_errors() {
        let dir = workspace(&[
            ("src/a.rs", b"// TODO: fix\n".to_vec()),
            ("src/logo.png", vec![0x89, b'P', b'N', b'G', 0, 1, 2]),
        ]);
        let workspace = Workspace::new(dir.path());

        let dry = run_on(
            dir.path(),
            Options {
                path: None,
                area: Some("auth"),
                write: false,
                text: false,
            },
        )
        .unwrap();
        assert_eq!(dry.items.len(), 1);
        assert!(dry.warnings.is_empty());
        assert_eq!(dry.binaries, ["src/logo.png"]);

        let written = run_on(
            dir.path(),
            Options {
                path: None,
                area: Some("auth"),
                write: true,
                text: false,
            },
        )
        .unwrap();
        assert_eq!(written.items.len(), 1);
        let item = &written.items[0];
        assert_eq!(
            fs::read_to_string(dir.path().join("src/a.rs")).unwrap(),
            format!("// TODO({}): fix\n", item.id)
        );
        assert!(workspace.item_path(&item.id).exists());
        assert!(written.warnings.is_empty());
        assert_eq!(written.binaries, dry.binaries);
    }

    #[test]
    fn a_failed_source_write_restores_files_and_removes_items() {
        let dir = workspace(&[
            ("src/a.rs", b"// TODO: first\n".to_vec()),
            ("src/z.rs", b"// TODO: second\n".to_vec()),
        ]);
        let blocked = dir.path().join("src/z.rs");
        let original_permissions = fs::metadata(&blocked).unwrap().permissions();
        let mut permissions = original_permissions.clone();
        permissions.set_readonly(true);
        fs::set_permissions(&blocked, permissions).unwrap();

        let workspace = Workspace::new(dir.path());
        let err = run_on(
            dir.path(),
            Options {
                path: None,
                area: Some("auth"),
                write: true,
                text: false,
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("z.rs"), "{err}");
        assert_eq!(
            fs::read(dir.path().join("src/a.rs")).unwrap(),
            b"// TODO: first\n"
        );
        assert_eq!(fs::read(&blocked).unwrap(), b"// TODO: second\n");
        assert_eq!(fs::read_dir(workspace.items_path()).unwrap().count(), 1);

        fs::set_permissions(&blocked, original_permissions).unwrap();
    }

    /// A rollback must not undo work someone else did after adopt wrote a file.
    #[test]
    fn a_rollback_keeps_a_source_that_changed_after_the_write() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("a.rs");
        let edited = dir.path().join("z.rs");
        let first_original = b"// TODO: first\n".to_vec();
        let edited_original = b"// TODO: second\n".to_vec();
        let first_written = format!("// {}\n", marker("TODO", "auth-7f3k", ": first")).into_bytes();
        let edited_written =
            format!("// {}\n", marker("TODO", "auth-7f3m", ": second")).into_bytes();
        // The run wrote both files before it failed.
        fs::write(&first, &first_written).unwrap();
        fs::write(&edited, &edited_written).unwrap();
        // Someone edits the second one afterwards.
        let mut kept_by_hand = edited_written.clone();
        kept_by_hand.extend_from_slice(b"// kept by hand\n");
        fs::write(&edited, &kept_by_hand).unwrap();

        let files = [
            PlannedFile {
                path: "a.rs".to_owned(),
                absolute: first.clone(),
                original: first_original.clone(),
                new_bytes: first_written,
                diff: String::new(),
            },
            PlannedFile {
                path: "z.rs".to_owned(),
                absolute: edited.clone(),
                original: edited_original,
                new_bytes: edited_written,
                diff: String::new(),
            },
        ];
        let refs: Vec<&PlannedFile> = files.iter().collect();

        let (kept, problems) = restore_sources(&refs);
        assert_eq!(kept, ["z.rs"]);
        assert!(problems.is_empty(), "{problems:?}");
        // The untouched file is back, the edited one is left alone.
        assert_eq!(fs::read(&first).unwrap(), first_original);
        assert_eq!(fs::read(&edited).unwrap(), kept_by_hand);
    }

    /// The same rule for item files: only this run's own line is removed.
    #[test]
    fn a_rollback_keeps_an_item_file_that_changed() {
        let dir = workspace(&[]);
        let workspace = Workspace::new(dir.path());
        let ours = Item::new(Id::parse("auth-7f3k").unwrap(), "ours", &[], None).unwrap();
        let theirs = Item::new(Id::parse("auth-7f3m").unwrap(), "theirs", &[], None).unwrap();
        fs::write(workspace.item_path(&ours.id), ours.file_bytes()).unwrap();
        let changed = b"auth-7f3m  edited by hand\n";
        fs::write(workspace.item_path(&theirs.id), changed).unwrap();

        let problems = remove_items(&workspace, &[ours.clone(), theirs.clone()]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("auth-7f3m"), "{problems:?}");
        assert!(!workspace.item_path(&ours.id).exists());
        assert_eq!(fs::read(workspace.item_path(&theirs.id)).unwrap(), changed);
    }

    #[test]
    fn rejects_bad_areas_and_missing_paths_before_writing() {
        let dir = workspace(&[("src/a.rs", b"// TODO: fix\n".to_vec())]);
        let workspace = Workspace::new(dir.path());

        let err = run(
            &workspace,
            &FakeGit::default(),
            Options {
                path: None,
                area: Some("Bad"),
                write: true,
                text: false,
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("invalid area"), "{err}");

        let err = run(
            &workspace,
            &FakeGit::default(),
            Options {
                path: Some("missing"),
                area: None,
                write: false,
                text: false,
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("does not exist"), "{err}");

        let err = run(
            &workspace,
            &FakeGit::default(),
            Options {
                path: Some("../outside"),
                area: None,
                write: false,
                text: false,
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("outside the repository"), "{err}");

        assert_eq!(
            fs::read(dir.path().join("src/a.rs")).unwrap(),
            b"// TODO: fix\n"
        );
        assert_eq!(fs::read_dir(workspace.items_path()).unwrap().count(), 1);
    }
}
