//! Which lines changed since a base commit, for `lint --changed`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::git::{Git, diff_path};
use crate::id::Id;
use crate::items::{FILE_NAME, item_id_from_path, parse_item_file};
use crate::{Error, Result, text};

/// The ref `lint --changed` compares against: `base` if given, otherwise
/// what `origin/HEAD` points to, otherwise the first of `main`, `master`,
/// `origin/main` and `origin/master` that exists.
pub fn resolve_base(git: &dyn Git, base: Option<&str>) -> Result<String> {
    if let Some(base) = base {
        return if git.rev_exists(base)? {
            Ok(base.to_owned())
        } else {
            Err(Error::invalid(format!("unknown base {base:?}")))
        };
    }
    if let Some(head) = git.origin_head()?
        && git.rev_exists(&head)?
    {
        return Ok(head);
    }
    for candidate in ["main", "master", "origin/main", "origin/master"] {
        if git.rev_exists(candidate)? {
            return Ok(candidate.to_owned());
        }
    }
    if git.toplevel()?.is_none() {
        return Err(Error::invalid(
            "comparing with a base needs a git repository",
        ));
    }
    Err(Error::invalid(
        "cannot find the default branch, pass --base <ref>",
    ))
}

/// The lines changed between the merge base of `HEAD` and `base` and the
/// working tree, plus untracked files. Also returns the merge base, so the
/// caller can check the commits after it.
pub fn changed_since(git: &dyn Git, base: &str, root: &Path) -> Result<(String, ChangedLines)> {
    let (merge_base, _, changed) = changed_since_with_diff(git, base, root)?;
    Ok((merge_base, changed))
}

/// Like `changed_since`, but also returns the diff those lines came from.
pub fn changed_since_with_diff(
    git: &dyn Git,
    base: &str,
    root: &Path,
) -> Result<(String, String, ChangedLines)> {
    let merge_base = git
        .merge_base(base)?
        .ok_or_else(|| Error::invalid(format!("HEAD and {base} have no common ancestor")))?;
    let diff = git.diff_from(&merge_base)?;
    let mut changed = ChangedLines::from_diff(&diff, git.untracked_files()?);
    read_binary_text(git, root, &merge_base, &mut changed)?;
    Ok((merge_base, diff, changed))
}

/// Keep the scanner and the UTF-16 comparison on the same side of the
/// diff. The returned directory lives until review finishes its scan.
pub(crate) fn committed_since(
    git: &dyn Git,
    base: &str,
) -> Result<(String, tempfile::TempDir, ChangedLines)> {
    let merge_base = git
        .merge_base(base)?
        .ok_or_else(|| Error::invalid(format!("HEAD and {base} have no common ancestor")))?;
    let diff = git.diff_from(&format!("{merge_base}..HEAD"))?;
    let mut changed = ChangedLines::from_diff(&diff, []);
    let mut paths = changed.paths();
    paths.extend(changed.binary_paths().into_iter().map(str::to_owned));
    let snapshot = git.head_snapshot(&paths)?;
    read_binary_text(git, snapshot.path(), &merge_base, &mut changed)?;
    Ok((merge_base, snapshot, changed))
}

/// A file git calls binary has no hunks, so the diff says nothing about which
/// lines changed. A UTF-16 file with a BOM is one of those and the scanner
/// reads it, so compare both versions here, line by line.
fn read_binary_text(
    git: &dyn Git,
    root: &Path,
    merge_base: &str,
    changed: &mut ChangedLines,
) -> Result<()> {
    let paths: Vec<String> = changed
        .binary_paths()
        .into_iter()
        .map(str::to_owned)
        .collect();
    for path in paths {
        let removed = changed.is_removed(&path);
        // A deleted file has no working copy: every base line is gone.
        let current = if removed {
            Some(String::new())
        } else {
            match std::fs::read(root.join(&path)) {
                Ok(bytes) => text::decode(&bytes),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
                Err(err) => return Err(Error::io(root.join(&path), err)),
            }
        };
        // Skip images, fonts and archives before asking git for the old copy.
        let Some(current) = current else {
            continue;
        };
        let Some(base_bytes) = git.show_file_bytes(merge_base, &path)? else {
            // The file did not exist at the base: every line is new.
            changed.note_text_change(&path, "", &current);
            continue;
        };
        let Some(base) = text::decode(&base_bytes) else {
            continue;
        };
        changed.note_text_change(&path, &base, &current);
    }
    Ok(())
}

/// The item IDs that were open before the change: the ones open now plus the
/// ones whose `TONKA/<id>` file was deleted or touched. A touched item file
/// may have become invalid or changed its ID, so its base line or path tells
/// what was open at the merge base. This is all `lint --changed` needs, and
/// it avoids reading the whole tree at the merge base.
pub fn open_ids_with_removed(current: &HashSet<Id>, changed: &ChangedLines) -> HashSet<Id> {
    let mut open = current.clone();
    for path in changed.removed_files.iter().chain(&changed.whole_files) {
        if changed.added_files.contains(path) {
            continue;
        }
        if let Some(id) = changed.old_item_id(path) {
            open.insert(id.clone());
        } else if let Some(id) = item_id_from_path(path) {
            open.insert(id);
        }
    }
    open
}

/// A line the diff removed, with its position in the version at the base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovedLine {
    /// Path relative to the git root, as the diff's old side names it.
    pub path: String,
    /// 1-based line number in the old version of the file.
    pub line: u64,
    /// The line's content, without the leading `-`.
    pub text: String,
}

/// The lines a zero-context unified diff removed, in diff order. The old line
/// number starts at each `@@ -start[,count]` and only removed and context
/// lines advance it. A line inside a hunk that starts with `---` is removed
/// content, not a `--- a/...` file header.
pub fn removed_lines(diff: &str) -> Vec<RemovedLine> {
    let mut removed = Vec::new();
    let mut path: Option<String> = None;
    let mut line = 0;
    let mut in_hunk = false;
    for raw in diff.lines() {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if raw.starts_with("diff --git ") {
            path = None;
            in_hunk = false;
        } else if let Some(rest) = raw.strip_prefix("@@ -")
            && let Some(start) = old_hunk_start(rest)
        {
            // A hunk header always starts a line, even right after another
            // hunk. Content lines carry a ` `, `+` or `-` prefix first.
            line = start;
            in_hunk = true;
        } else if in_hunk {
            if raw.starts_with('\\') {
                // `\ No newline at end of file` describes the previous line.
                continue;
            }
            if let Some(text) = raw.strip_prefix('-') {
                if let Some(path) = &path {
                    removed.push(RemovedLine {
                        path: path.clone(),
                        line,
                        text: text.to_owned(),
                    });
                }
                line += 1;
            } else if !raw.starts_with('+') {
                // A context line advances both sides. Git writes it with a
                // leading space; an empty line is content too.
                line += 1;
            }
        } else if let Some(header) = raw.strip_prefix("--- ") {
            path = old_diff_path(header);
        }
    }
    removed
}

/// The `a/` path from a `--- a/...` line, or `None` for `/dev/null`.
fn old_diff_path(header: &str) -> Option<String> {
    // Git ends the line with a tab when the path has spaces.
    let path = header.trim_end_matches('\t');
    if path == "/dev/null" {
        return None;
    }
    let path = path.trim_matches('"');
    Some(path.strip_prefix("a/").unwrap_or(path).to_owned())
}

/// The old start line of a hunk header such as `@@ -3,2 +4,5 @@`.
fn old_hunk_start(rest: &str) -> Option<u64> {
    rest.split_whitespace()
        .next()?
        .split(',')
        .next()?
        .parse()
        .ok()
}

/// Changed lines per file, from a zero-context unified diff plus the list of
/// untracked files, which count as changed in full.
#[derive(Clone, Debug, Default)]
pub struct ChangedLines {
    /// Inclusive ranges of new-file line numbers.
    ranges: HashMap<String, Vec<(u64, u64)>>,
    whole_files: HashSet<String>,
    removed_files: HashSet<String>,
    /// Files that did not exist at the base, so they cannot prove an item was
    /// open there.
    added_files: HashSet<String>,
    /// The item ID each valid item file held before the change, from the
    /// lines the diff removed. Missing for new and invalid-at-base files.
    old_item_ids: HashMap<String, Id>,
    /// Files git reported as binary, which have no hunks to read.
    binary_files: HashSet<String>,
    /// Lines the change removed, with their base positions.
    removed: Vec<RemovedLine>,
}

impl ChangedLines {
    /// Parses the output of `git diff --unified=0` with `b/` as the
    /// destination prefix. Deleted files are recorded separately: they have
    /// no new lines, but deleting an item file or the README is a change.
    pub fn from_diff(diff: &str, untracked: impl IntoIterator<Item = String>) -> ChangedLines {
        let untracked: HashSet<String> = untracked.into_iter().map(item_entry).collect();
        let mut changed = ChangedLines {
            whole_files: untracked.clone(),
            added_files: untracked,
            ..ChangedLines::default()
        };
        let mut current: Option<String> = None;
        let mut diff_file: Option<String> = None;
        let mut removed_item_lines: HashMap<String, Vec<String>> = HashMap::new();
        for line in diff.lines() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if let Some(rest) = line.strip_prefix("diff --git ") {
                current = None;
                diff_file = diff_path(rest);
                // Item files are small and have one meaningful line: any
                // entry in the diff changes the whole file. That is what
                // catches emptied files and extra lines.
                if let Some(path) = &diff_file
                    && in_items_dir(path)
                {
                    changed.whole_files.insert(item_entry(path.clone()));
                }
            } else if (line.starts_with("Binary files ") || line.starts_with("GIT binary patch"))
                && let Some(path) = &diff_file
            {
                // Git gives no hunks for these. `read_binary_text`
                // reads both versions when they are text Tonka can decode.
                changed.binary_files.insert(path.clone());
            } else if line.starts_with("new file mode") {
                if let Some(path) = &diff_file
                    && in_items_dir(path)
                {
                    changed.added_files.insert(item_entry(path.clone()));
                }
            } else if current.is_none()
                && let Some(path) = line.strip_prefix("+++ ")
            {
                // Git ends the line with a tab when the path has spaces.
                let path = path.trim_end_matches('\t');
                if path == "/dev/null" {
                    // Keep the removed lines: the item's ID may differ from
                    // its file name, and unchanged anchors still use that ID.
                    current = diff_file.take();
                    if let Some(path) = &current {
                        changed.removed_files.insert(path.clone());
                    }
                } else {
                    current = path.strip_prefix("b/").map(str::to_owned);
                }
            } else if line.starts_with("@@ ")
                && let Some(path) = &current
                && let Some(range) = hunk_new_range(line)
            {
                changed.ranges.entry(path.clone()).or_default().push(range);
            } else if let Some(path) = &current
                && in_items_dir(path)
                && !path[FILE_NAME.len() + 1..].contains('/')
                && let Some(text) = line.strip_prefix('-')
            {
                removed_item_lines
                    .entry(path.clone())
                    .or_default()
                    .push(text.to_owned());
            }
        }
        changed.old_item_ids = removed_item_lines
            .into_iter()
            .filter_map(|(path, lines)| Some((path, old_item_id(&lines)?)))
            .collect();
        changed.removed = removed_lines(diff);
        changed
    }

    /// True if `line` of `path` was added or changed.
    pub fn contains(&self, path: &str, line: u64) -> bool {
        self.whole_files.contains(path)
            || self
                .ranges
                .get(path)
                .is_some_and(|ranges| ranges.iter().any(|&(a, b)| a <= line && line <= b))
    }

    /// True if any line of `path` was added or changed.
    pub fn touches(&self, path: &str) -> bool {
        self.whole_files.contains(path) || self.ranges.contains_key(path)
    }

    /// True if `path` was deleted.
    pub fn is_removed(&self, path: &str) -> bool {
        self.removed_files.contains(path)
    }

    /// The item ID `path` held before the change, when the diff removed
    /// exactly one valid item line. `None` for new and invalid-at-base files.
    pub fn old_item_id(&self, path: &str) -> Option<&Id> {
        self.old_item_ids.get(path)
    }

    /// The lines the change removed, with their base positions.
    pub fn removed(&self) -> &[RemovedLine] {
        &self.removed
    }

    /// The paths git reported as binary, which have no hunks in the diff.
    pub fn binary_paths(&self) -> Vec<&str> {
        self.binary_files.iter().map(String::as_str).collect()
    }

    /// Records the line changes of a file git calls binary but Tonka can
    /// decode. A line that reads the same in both versions did not change; a
    /// base line that is gone was removed. Anchor lines carry an ID, so this
    /// comparison is exact where it matters.
    pub fn note_text_change(&mut self, path: &str, base: &str, current: &str) {
        let base_lines: Vec<&str> = base.lines().collect();
        let current_lines: Vec<&str> = current.lines().collect();

        let mut spare = line_counts(&base_lines);
        let mut changed_lines = Vec::new();
        for (index, line) in current_lines.iter().enumerate() {
            match spare.get_mut(line) {
                Some(count) if *count > 0 => *count -= 1,
                _ => changed_lines.push(index as u64 + 1),
            }
        }
        let mut spare = line_counts(&current_lines);
        for (index, line) in base_lines.iter().enumerate() {
            match spare.get_mut(line) {
                Some(count) if *count > 0 => *count -= 1,
                _ => self.removed.push(RemovedLine {
                    path: path.to_owned(),
                    line: index as u64 + 1,
                    text: (*line).to_owned(),
                }),
            }
        }
        self.add_ranges(path, &changed_lines);
    }

    /// Adds inclusive ranges for the given lines, joining neighbours.
    fn add_ranges(&mut self, path: &str, lines: &[u64]) {
        if lines.is_empty() {
            return;
        }
        let ranges = self.ranges.entry(path.to_owned()).or_default();
        for &line in lines {
            match ranges.last_mut() {
                Some((_, end)) if *end + 1 == line => *end = line,
                _ => ranges.push((line, line)),
            }
        }
    }

    pub(crate) fn old_item_ids(&self) -> impl Iterator<Item = &Id> {
        self.old_item_ids.values()
    }

    /// Every file with changed lines, whole changes or removed lines that are
    /// still on disk, sorted. A deleted file has nothing left to scan.
    pub fn paths(&self) -> Vec<String> {
        self.ranges
            .keys()
            .chain(self.whole_files.iter())
            .chain(
                self.removed
                    .iter()
                    .map(|line| &line.path)
                    .filter(|path| !self.removed_files.contains(*path)),
            )
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// Top-level `TONKA/<id>` files added since the base, sorted by path.
    /// Untracked item files count as added.
    pub fn added_item_paths(&self) -> Vec<&str> {
        item_paths(&self.added_files)
    }

    /// Top-level `TONKA/<id>` files deleted since the base, sorted by path.
    pub fn removed_item_paths(&self) -> Vec<&str> {
        item_paths(&self.removed_files)
    }

    /// Top-level `TONKA/<id>` files whose content changed and that were
    /// neither added nor removed, sorted by path.
    pub fn edited_item_paths(&self) -> Vec<&str> {
        let mut paths: Vec<&str> = self
            .whole_files
            .iter()
            .map(String::as_str)
            .filter(|path| !self.added_files.contains(*path))
            .filter(|path| !self.removed_files.contains(*path))
            .filter(|path| item_id_from_path(path).is_some())
            .collect();
        paths.sort_unstable();
        paths
    }
}

/// `line_counts` builds the multiset a line comparison needs.
fn line_counts<'a>(lines: &[&'a str]) -> HashMap<&'a str, usize> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for line in lines {
        *counts.entry(*line).or_default() += 1;
    }
    counts
}

/// The top-level item paths in `paths`, sorted.
fn item_paths(paths: &HashSet<String>) -> Vec<&str> {
    let mut paths: Vec<&str> = paths
        .iter()
        .map(String::as_str)
        .filter(|path| item_id_from_path(path).is_some())
        .collect();
    paths.sort_unstable();
    paths
}

/// The workspace reports a subdirectory as a single invalid entry at its
/// top-level path. Git reports the files inside it instead.
fn item_entry(mut path: String) -> String {
    if in_items_dir(&path) {
        let start = FILE_NAME.len() + 1;
        if let Some(end) = path[start..].find('/') {
            path.truncate(start + end);
        }
    }
    path
}

fn in_items_dir(path: &str) -> bool {
    path.strip_prefix(FILE_NAME)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The ID in a base item file, or `None` when the removed lines did not form
/// exactly one valid item line (a new, empty or already-invalid file).
fn old_item_id(lines: &[String]) -> Option<Id> {
    let mut lines = lines.iter().filter(|line| !line.trim().is_empty());
    let line = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    parse_item_file(line).ok().map(|item| item.id)
}

/// The new-file range of a hunk header such as `@@ -3,2 +4,5 @@`, or `None`
/// for other lines and for hunks that only remove lines.
fn hunk_new_range(line: &str) -> Option<(u64, u64)> {
    let rest = line.strip_prefix("@@ -")?;
    let new = rest.split_whitespace().nth(1)?.strip_prefix('+')?;
    let (start, count) = match new.split_once(',') {
        Some((start, count)) => (start.parse::<u64>().ok()?, count.parse::<u64>().ok()?),
        None => (new.parse::<u64>().ok()?, 1),
    };
    (count > 0).then(|| (start, start + count - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/a.ts b/src/a.ts
index 1..2 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -3 +3 @@ fn x
-old
+new
@@ -10,0 +11,3 @@
+one
+two
+three
@@ -20,2 +22,0 @@
-gone
-gone
diff --git a/old.ts b/old.ts
deleted file mode 100644
--- a/old.ts
+++ /dev/null
@@ -1 +0,0 @@
-bye
diff --git a/TONKA b/TONKA
--- a/TONKA
+++ b/TONKA
@@ -1,0 +2 @@
+auth-7f3k  New
";

    #[test]
    fn generated_zero_context_edits_keep_old_and_new_coordinates_separate() {
        fn span(before: u64, count: u64) -> String {
            match count {
                0 => format!("{before},0"),
                1 => (before + 1).to_string(),
                _ => format!("{},{count}", before + 1),
            }
        }

        for deleted in 0..=3 {
            for inserted in 0..=3 {
                if deleted == 0 && inserted == 0 {
                    continue;
                }
                let mut diff = String::new();
                let mut removed = Vec::new();
                let mut added = HashSet::new();
                for (path, offset) in [("a.rs", 0), ("src/two words.rs", 10)] {
                    diff.push_str(&format!(
                        "diff --git a/{path} b/{path}\n--- a/{path}\t\n+++ b/{path}\t\n"
                    ));
                    let mut old = offset;
                    let mut new = offset;
                    for (minus, plus) in [(deleted, inserted), (inserted, deleted)] {
                        diff.push_str(&format!(
                            "@@ -{} +{} @@ section\n",
                            span(old, minus),
                            span(new, plus)
                        ));
                        for text in ["-- a/decoy", "", "古"].into_iter().take(minus as usize) {
                            old += 1;
                            removed.push(RemovedLine {
                                path: path.into(),
                                line: old,
                                text: text.into(),
                            });
                            diff.push_str(&format!("-{text}\n"));
                        }
                        for text in ["++ b/decoy", "", "新"].into_iter().take(plus as usize) {
                            new += 1;
                            added.insert((path, new));
                            diff.push_str(&format!("+{text}\n"));
                        }
                        old += 2;
                        new += 2;
                    }
                }
                for patch in [&diff, &diff.replace('\n', "\r\n")] {
                    let changed = ChangedLines::from_diff(patch, ["new.rs".into()]);
                    assert_eq!(removed_lines(patch), removed, "{patch}");
                    assert_eq!(changed.removed(), removed);
                    for line in 1..=20 {
                        assert!(changed.contains("new.rs", line));
                        for path in ["a.rs", "src/two words.rs", "decoy"] {
                            assert_eq!(
                                changed.contains(path, line),
                                added.contains(&(path, line)),
                                "{path}:{line}\n{patch}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn reads_changed_lines() {
        let changed = ChangedLines::from_diff(DIFF, ["new.ts".to_owned()]);
        assert!(changed.contains("src/a.ts", 3));
        assert!(!changed.contains("src/a.ts", 4));
        assert!(changed.contains("src/a.ts", 11));
        assert!(changed.contains("src/a.ts", 13));
        assert!(!changed.contains("src/a.ts", 14));
        assert!(!changed.contains("src/a.ts", 22));
        assert!(changed.contains("TONKA", 2));
        assert!(changed.touches("TONKA"));
        assert!(changed.contains("new.ts", 999));
        assert!(!changed.touches("old.ts"));
        assert!(changed.is_removed("old.ts"));
        assert!(!changed.touches("other.ts"));
        assert_eq!(changed.paths(), ["TONKA", "new.ts", "src/a.ts"]);
    }

    #[test]
    fn records_deleted_paths_with_spaces() {
        let diff = "diff --git a/docs/old plan.md b/docs/old plan.md\n\
                    deleted file mode 100644\n\
                    --- a/docs/old plan.md\n\
                    +++ /dev/null\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert!(changed.is_removed("docs/old plan.md"));
    }

    #[test]
    fn a_deletion_only_hunk_touches_a_whole_item_file() {
        let diff = "diff --git a/TONKA/auth-7f3k b/TONKA/auth-7f3k\n\
                    --- a/TONKA/auth-7f3k\n\
                    +++ b/TONKA/auth-7f3k\n\
                    @@ -1 +0,0 @@\n\
                    -auth-7f3k  Passkey login\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert!(changed.touches("TONKA/auth-7f3k"));
        assert!(changed.contains("TONKA/auth-7f3k", 1));
        assert!(changed.contains("TONKA/auth-7f3k", 99));
        assert_eq!(changed.paths(), ["TONKA/auth-7f3k"]);
    }

    #[test]
    fn an_empty_new_item_file_is_touched() {
        let diff = "diff --git a/TONKA/new-1234 b/TONKA/new-1234\n\
                    new file mode 100644\n\
                    index 0000000..e69de29\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert!(changed.touches("TONKA/new-1234"));
        assert_eq!(changed.paths(), ["TONKA/new-1234"]);
    }

    #[test]
    fn a_new_item_path_does_not_prove_it_was_open() {
        let diff = "diff --git a/TONKA/new-1234 b/TONKA/new-1234\n\
                    new file mode 100644\n\
                    --- /dev/null\n\
                    +++ b/TONKA/new-1234\n\
                    @@ -0,0 +1 @@\n\
                    +new-1234  New item\n";
        let changed = ChangedLines::from_diff(diff, ["TONKA/other-2345".to_owned()]);
        let open = open_ids_with_removed(&HashSet::new(), &changed);
        assert!(open.is_empty());
    }

    #[test]
    fn a_touched_item_path_proves_its_id_was_open() {
        let diff = "diff --git a/TONKA/auth-7f3k b/TONKA/auth-7f3k\n\
                    --- a/TONKA/auth-7f3k\n\
                    +++ b/TONKA/auth-7f3k\n\
                    @@ -1 +1 @@\n\
                    -auth-7f3k  Passkey login\n\
                    +bill-2m9q  Signed out\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert_eq!(
            changed.old_item_id("TONKA/auth-7f3k").map(Id::as_str),
            Some("auth-7f3k")
        );
        let current = HashSet::from([Id::parse("bill-2m9q").unwrap()]);
        let open = open_ids_with_removed(&current, &changed);
        assert!(open.contains(&Id::parse("auth-7f3k").unwrap()));
        assert!(open.contains(&Id::parse("bill-2m9q").unwrap()));
    }

    #[test]
    fn a_binary_diff_is_noted_without_hunks() {
        let diff = "diff --git a/src/wide.ts b/src/wide.ts\n\
                    index 52b2db1..849a832 100644\n\
                    Binary files a/src/wide.ts and b/src/wide.ts differ\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert_eq!(changed.binary_paths(), ["src/wide.ts"]);
        // Git gives no lines, so nothing counts as changed until the caller
        // decodes both versions.
        assert!(!changed.contains("src/wide.ts", 1));
        assert!(changed.removed().is_empty());
        assert!(changed.paths().is_empty());
    }

    #[test]
    fn a_decoded_file_reports_changed_and_removed_lines() {
        let mut changed = ChangedLines::default();
        changed.note_text_change("src/wide.ts", "keep\ndrop\n", "keep\nnew\n");
        assert!(!changed.contains("src/wide.ts", 1));
        assert!(changed.contains("src/wide.ts", 2));
        assert_eq!(changed.paths(), ["src/wide.ts"]);
        assert_eq!(
            changed.removed(),
            [RemovedLine {
                path: "src/wide.ts".into(),
                line: 2,
                text: "drop".into(),
            }]
        );
    }

    #[test]
    fn a_decoded_file_uses_counts_not_just_presence() {
        let mut changed = ChangedLines::default();
        changed.note_text_change("a.ts", "x\nx\n", "x\nx\nx\n");
        assert!(!changed.contains("a.ts", 1));
        assert!(!changed.contains("a.ts", 2));
        assert!(changed.contains("a.ts", 3));
        assert!(changed.removed().is_empty());

        let mut changed = ChangedLines::default();
        changed.note_text_change("a.ts", "x\nx\nx\n", "x\nx\n");
        // The file still has to be walked so its removal can be reviewed.
        assert_eq!(changed.paths(), ["a.ts"]);
        assert_eq!(changed.removed().len(), 1);
        assert_eq!(changed.removed()[0].line, 3);
    }

    #[test]
    fn a_decoded_deletion_removes_every_base_line() {
        let mut changed = ChangedLines::default();
        changed.note_text_change("src/wide.ts", "one\ntwo\n", "");
        assert_eq!(changed.paths(), ["src/wide.ts"]);
        assert_eq!(
            changed
                .removed()
                .iter()
                .map(|line| line.line)
                .collect::<Vec<_>>(),
            [1, 2]
        );
    }
}
